#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::sync::Arc;
use std::time::Duration;

use agent_core::provider::{AnthropicSseParser, OpenAiSseParser};
use agent_core::{
    AuthOverrides, AuthResolver, ChatMessage, CompletionRequest, ContextCompactor, CoreError,
    CredentialStore, JsonlSessionStore, LlmProvider, MockProvider, OAuthConfig, OAuthFlow,
    OpenAiCompatibleProvider, SessionRecord, SkillLoader, StoredToken, StreamEvent, TokenUsage,
    Tool, ToolCallRequest, ToolContext, ToolRegistry, truncate_head_tail,
};
use agent_protocol::{
    ApprovalKind, AuthMode, HarnessEvent, ProviderKind, ThreadId, ThreadSummary,
    ToolOutputEnvelope, TurnId,
};
use async_trait::async_trait;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::{Duration as ChronoDuration, Utc};
use futures_util::StreamExt as _;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tempfile::tempdir;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn dummy_val(label: &str) -> String {
    format!("fixture-{label}")
}

async fn spawn_one_shot_http_server(
    response_body: String,
    content_type: &'static str,
) -> Result<(u16, tokio::task::JoinHandle<String>), Box<dyn std::error::Error>> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    let handle = tokio::spawn(async move {
        let Ok((mut stream, _)) = listener.accept().await else {
            return String::new();
        };
        let mut buf = vec![0u8; 8192];
        let n = stream.read(&mut buf).await.unwrap_or(0);
        let captured = String::from_utf8_lossy(&buf[..n]).into_owned();
        let reply = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response_body}",
            response_body.len()
        );
        let _ = stream.write_all(reply.as_bytes()).await;
        let _ = stream.flush().await;
        captured
    });
    Ok((port, handle))
}

#[tokio::test]
async fn oauth_loopback_drops_an_oversized_request_line() -> TestResult {
    let state = OAuthFlow::generate_state();
    let (cb_port, cb_handle) =
        OAuthFlow::listen_loopback_callback(state.clone(), Duration::from_secs(30)).await?;

    let mut flood = tokio::net::TcpStream::connect(("127.0.0.1", cb_port)).await?;
    let payload = vec![b'a'; 64 * 1024];
    let _ = flood.write_all(&payload).await;
    let mut reply = Vec::new();
    let closed = tokio::time::timeout(Duration::from_secs(3), flood.read_to_end(&mut reply)).await;
    assert!(
        closed.is_ok(),
        "listener kept buffering an endless request line"
    );

    let resp = reqwest::get(format!(
        "http://127.0.0.1:{cb_port}/callback?code=real_code&state={state}"
    ))
    .await?;
    assert!(resp.status().is_success());
    assert_eq!(cb_handle.await??, "real_code");
    Ok(())
}

#[tokio::test]
async fn oauth_loopback_ignores_stray_connections() -> TestResult {
    let state = OAuthFlow::generate_state();
    let (cb_port, cb_handle) =
        OAuthFlow::listen_loopback_callback(state.clone(), Duration::from_secs(5)).await?;

    let _idle = tokio::net::TcpStream::connect(("127.0.0.1", cb_port)).await?;
    let favicon = reqwest::get(format!("http://127.0.0.1:{cb_port}/favicon.ico")).await?;
    assert_eq!(favicon.status().as_u16(), 404);
    let wrong_state = reqwest::get(format!(
        "http://127.0.0.1:{cb_port}/callback?code=x&state=other"
    ))
    .await?;
    assert_eq!(wrong_state.status().as_u16(), 400);

    let resp = reqwest::get(format!(
        "http://127.0.0.1:{cb_port}/callback?code=real_code&state={state}"
    ))
    .await?;
    assert!(resp.status().is_success());
    assert_eq!(cb_handle.await??, "real_code");
    Ok(())
}

#[tokio::test]
async fn oauth_pkce_loopback_and_token_exchange() -> TestResult {
    let pkce = OAuthFlow::generate_pkce();
    assert_eq!(pkce.method, "S256");
    let expected_challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(pkce.verifier.as_bytes()));
    assert_eq!(pkce.challenge, expected_challenge);

    let state = OAuthFlow::generate_state();
    let (cb_port, cb_handle) =
        OAuthFlow::listen_loopback_callback(state.clone(), Duration::from_secs(5)).await?;

    let expected_access = dummy_val("access");
    let expected_refresh = dummy_val("refresh");
    let token_body = json!({
        "access_token": expected_access,
        "refresh_token": expected_refresh,
        "expires_in": 3600,
        "token_type": "Bearer",
        "scope": "read write"
    })
    .to_string();
    let (token_port, token_server) =
        spawn_one_shot_http_server(token_body, "application/json").await?;

    let config = OAuthConfig {
        client_id: "darkhorse-cli".to_owned(),
        auth_url: "https://auth.example.com/authorize".to_owned(),
        token_url: format!("http://127.0.0.1:{token_port}/token"),
        device_auth_url: None,
        redirect_uri: format!("http://127.0.0.1:{cb_port}/callback"),
        scopes: vec!["openid".to_owned(), "offline_access".to_owned()],
        extra_params: BTreeMap::new(),
    };
    let flow = OAuthFlow::with_client(config, reqwest::Client::new());
    let auth_url = flow.build_authorize_url(&state, &pkce)?;
    let query: BTreeMap<String, String> = auth_url.query_pairs().into_owned().collect();
    assert_eq!(
        query.get("code_challenge_method").map(String::as_str),
        Some("S256")
    );
    assert_eq!(
        query.get("code_challenge").map(String::as_str),
        Some(pkce.challenge.as_str())
    );
    assert_eq!(query.get("state").map(String::as_str), Some(state.as_str()));

    let callback_url =
        format!("http://127.0.0.1:{cb_port}/callback?code=auth_code_999&state={state}");
    let resp = reqwest::get(&callback_url).await?;
    assert!(resp.status().is_success());

    let received_code = cb_handle.await??;
    assert_eq!(received_code, "auth_code_999");

    let exchanged = flow.exchange_code(&received_code, &pkce.verifier).await?;
    assert_eq!(exchanged.access_token, expected_access);
    assert_eq!(
        exchanged.refresh_token.as_deref(),
        Some(expected_refresh.as_str())
    );
    assert!(!exchanged.is_expired());

    let captured_req = token_server.await?;
    assert!(captured_req.contains("grant_type=authorization_code"));
    assert!(captured_req.contains("code=auth_code_999"));

    Ok(())
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn credential_store_and_auth_precedence() -> TestResult {
    let dir = tempdir()?;
    let store = CredentialStore::new(dir.path().join("creds.json"));

    let empty_resolver = AuthResolver::new(store.clone(), AuthOverrides::default())
        .with_env_override(BTreeMap::new());
    let unauth = empty_resolver.resolve(&ProviderKind::Anthropic).await;
    assert!(matches!(unauth, Err(CoreError::Unauthenticated { .. })));

    let mut env = BTreeMap::new();
    env.insert("DARKHORSE_CLI_BINARY".to_owned(), "claude".to_owned());
    let cli_resolver =
        AuthResolver::new(store.clone(), AuthOverrides::default()).with_env_override(env.clone());
    let cli_cred = cli_resolver.resolve(&ProviderKind::Anthropic).await?;
    assert_eq!(cli_cred.auth_mode, AuthMode::Cli);
    assert_eq!(cli_cred.secret, "claude");

    let env_val = dummy_val("env-credential");
    env.insert("ANTHROPIC_API_KEY".to_owned(), env_val.clone());
    let env_resolver =
        AuthResolver::new(store.clone(), AuthOverrides::default()).with_env_override(env.clone());
    let env_cred = env_resolver.resolve(&ProviderKind::Anthropic).await?;
    assert_eq!(env_cred.auth_mode, AuthMode::ApiKey);
    assert_eq!(env_cred.secret, env_val);

    let stored_val = dummy_val("stored-oauth");
    let stored_refresh = dummy_val("stored-refresh");
    store.set(
        &ProviderKind::Anthropic,
        StoredToken {
            access_token: stored_val.clone(),
            refresh_token: Some(stored_refresh),
            expires_at: Some(Utc::now() + ChronoDuration::hours(1)),
            token_type: "Bearer".to_owned(),
            scope: None,
            account_label: Some("personal".to_owned()),
            model: Some("claude-sonnet-4-6".to_owned()),
        },
    )?;
    let oauth_cred = env_resolver.resolve(&ProviderKind::Anthropic).await?;
    assert_eq!(oauth_cred.auth_mode, AuthMode::OAuth);
    assert_eq!(oauth_cred.secret, stored_val);

    let override_val = dummy_val("cli-override");
    let override_resolver = AuthResolver::new(
        store.clone(),
        AuthOverrides {
            api_key: Some(override_val.clone()),
            ..AuthOverrides::default()
        },
    )
    .with_env_override(env.clone());
    let override_cred = override_resolver.resolve(&ProviderKind::Anthropic).await?;
    assert_eq!(override_cred.auth_mode, AuthMode::ApiKey);
    assert_eq!(override_cred.secret, override_val);

    let statuses = env_resolver.connector_statuses();
    assert_eq!(statuses.len(), 6);
    assert!(
        statuses
            .iter()
            .any(|s| s.provider == ProviderKind::Custom("freebuff".to_owned()))
    );
    assert!(
        statuses
            .iter()
            .any(|s| s.provider == ProviderKind::Anthropic && s.connected)
    );

    let refreshed_val = dummy_val("refreshed-oauth");
    let refresh_body = json!({
        "access_token": refreshed_val,
        "expires_in": 3600
    })
    .to_string();
    let (refresh_port, _refresh_srv) =
        spawn_one_shot_http_server(refresh_body, "application/json").await?;
    store.set(
        &ProviderKind::OpenAi,
        StoredToken {
            access_token: dummy_val("expired"),
            refresh_token: Some(dummy_val("refresh-me")),
            expires_at: Some(Utc::now() - ChronoDuration::minutes(5)),
            token_type: "Bearer".to_owned(),
            scope: None,
            account_label: Some("work".to_owned()),
            model: None,
        },
    )?;
    let refresh_resolver = AuthResolver::new(store.clone(), AuthOverrides::default())
        .with_http_client(reqwest::Client::new())
        .with_env_override(BTreeMap::new())
        .with_oauth_config(
            &ProviderKind::OpenAi,
            OAuthConfig {
                client_id: "dh".to_owned(),
                auth_url: "https://example.com/auth".to_owned(),
                token_url: format!("http://127.0.0.1:{refresh_port}/token"),
                device_auth_url: None,
                redirect_uri: "http://127.0.0.1/callback".to_owned(),
                scopes: Vec::new(),
                extra_params: BTreeMap::new(),
            },
        );
    let refreshed_cred = refresh_resolver.resolve(&ProviderKind::OpenAi).await?;
    assert_eq!(refreshed_cred.auth_mode, AuthMode::OAuth);
    assert_eq!(refreshed_cred.secret, refreshed_val);
    assert!(store.remove(&ProviderKind::OpenAi)?);

    Ok(())
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn sse_parsers_and_providers_stream_events() -> TestResult {
    let mut anth = AnthropicSseParser::new();
    let anth_sse = concat!(
        "event: message_start\n",
        "data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":12}}}\n\n",
        "event: content_block_delta\n",
        "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"Hi \"}}\n\n",
        "event: content_block_start\n",
        "data: {\"type\":\"content_block_start\",\"content_block\":{\"type\":\"tool_use\",\"id\":\"tu_1\",\"name\":\"read_file\"}}\n\n",
        "event: content_block_delta\n",
        "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"path\\\":\\\"a.rs\\\"}\"}}\n\n",
        "event: content_block_stop\n",
        "data: {\"type\":\"content_block_stop\"}\n\n",
        "event: message_delta\n",
        "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\"},\"usage\":{\"output_tokens\":8}}\n\n"
    );
    let anth_events = anth.push_chunk(anth_sse)?;
    assert!(anth_events.contains(&StreamEvent::TextDelta("Hi ".to_owned())));
    assert!(
        anth_events.contains(&StreamEvent::ToolCall(ToolCallRequest {
            id: "tu_1".to_owned(),
            name: "read_file".to_owned(),
            arguments: json!({"path": "a.rs"}),
        }))
    );
    assert!(anth_events.contains(&StreamEvent::Usage(TokenUsage {
        input_tokens: 12,
        output_tokens: 8,
        total_tokens: 20,
        ..TokenUsage::default()
    })));
    assert!(anth_events.contains(&StreamEvent::Finished {
        stop_reason: Some("tool_use".to_owned()),
    }));

    let mut oai = OpenAiSseParser::new();
    let oai_sse = concat!(
        "data: {\"choices\":[{\"delta\":{\"content\":\"Hello\"}}]}\n\n",
        "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"function\":{\"name\":\"ls\",\"arguments\":\"{\\\"dir\\\":\"}}]}}]}\n\n",
        "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"\\\".\\\"}\"}}]},\"finish_reason\":\"tool_calls\"}]}\n\n",
        "data: {\"usage\":{\"prompt_tokens\":10,\"completion_tokens\":5,\"total_tokens\":15}}\n\n",
        "data: [DONE]\n\n"
    );
    let oai_events = oai.push_chunk(oai_sse)?;
    assert!(oai_events.contains(&StreamEvent::TextDelta("Hello".to_owned())));
    assert!(oai_events.contains(&StreamEvent::ToolCall(ToolCallRequest {
        id: "call_1".to_owned(),
        name: "ls".to_owned(),
        arguments: json!({"dir": "."}),
    })));
    assert!(oai_events.contains(&StreamEvent::Usage(TokenUsage {
        input_tokens: 10,
        output_tokens: 5,
        total_tokens: 15,
        ..TokenUsage::default()
    })));

    let (sse_port, _sse_srv) = spawn_one_shot_http_server(
        "data: {\"choices\":[{\"delta\":{\"content\":\"streamed\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n".to_owned(),
        "text/event-stream",
    )
    .await?;
    let compat = OpenAiCompatibleProvider::new(format!("http://127.0.0.1:{sse_port}"), "test-key");
    let mut stream = compat
        .stream_completion(CompletionRequest {
            model: "local-model".to_owned(),
            system: Some("sys".to_owned()),
            messages: vec![ChatMessage::user("hi")],
            tools: Vec::new(),
            max_tokens: Some(64),
            temperature: None,
            reasoning_effort: None,
            session_id: None,
            access_mode: None,
        })
        .await?;
    let mut collected = Vec::new();
    while let Some(item) = stream.next().await {
        collected.push(item?);
    }
    assert!(collected.contains(&StreamEvent::TextDelta("streamed".to_owned())));

    let mock = MockProvider::new(vec![vec![
        Ok(StreamEvent::TextDelta("deterministic".to_owned())),
        Ok(StreamEvent::Finished {
            stop_reason: Some("stop".to_owned()),
        }),
    ]]);
    let mut mock_stream = mock
        .stream_completion(CompletionRequest {
            model: "mock".to_owned(),
            system: None,
            messages: vec![ChatMessage::user("ping")],
            tools: Vec::new(),
            max_tokens: None,
            temperature: None,
            reasoning_effort: None,
            session_id: None,
            access_mode: None,
        })
        .await?;
    let first = mock_stream.next().await.transpose()?;
    assert_eq!(
        first,
        Some(StreamEvent::TextDelta("deterministic".to_owned()))
    );
    assert_eq!(mock.recorded_requests().await.len(), 1);

    Ok(())
}

struct EchoTool;

#[async_trait]
impl Tool for EchoTool {
    fn name(&self) -> &'static str {
        "echo"
    }

    fn description(&self) -> &'static str {
        "Echoes input text"
    }

    fn input_schema(&self) -> Value {
        json!({"type": "object", "properties": {"text": {"type": "string"}}})
    }

    fn approval_kind(&self) -> Option<ApprovalKind> {
        None
    }

    async fn execute(
        &self,
        input: Value,
        _ctx: &ToolContext,
    ) -> Result<ToolOutputEnvelope, CoreError> {
        let text = input
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        Ok(ToolOutputEnvelope::from_output(
            Some(0),
            1,
            text,
            String::new(),
        ))
    }
}

#[tokio::test]
async fn tool_registry_and_skill_loader() -> TestResult {
    let dir = tempdir()?;
    let mut registry = ToolRegistry::new();
    registry.register(Arc::new(EchoTool));
    assert_eq!(registry.len(), 1);
    assert_eq!(registry.list_specs()[0].name, "echo");

    let ctx = ToolContext::new(
        dir.path().to_path_buf(),
        ThreadId::new_v4(),
        TurnId::new_v4(),
    );
    let out = registry
        .execute("echo", json!({"text": "hello"}), &ctx)
        .await?;
    assert_eq!(out.stdout, "hello");
    assert!(matches!(
        registry.execute("missing", json!({}), &ctx).await,
        Err(CoreError::ToolNotFound(_))
    ));

    let skill_dir = dir.path().join("skills").join("rust-review");
    fs::create_dir_all(&skill_dir)?;
    fs::write(
        skill_dir.join("SKILL.md"),
        "---\nname: rust-review\ndescription: Review Rust crates\n---\n\nAlways run clippy.\n",
    )?;
    let skills = SkillLoader::load_skills_from_dir(&dir.path().join("skills"))?;
    assert_eq!(skills.len(), 1);
    assert_eq!(skills[0].name, "rust-review");
    assert_eq!(skills[0].description, "Review Rust crates");
    assert_eq!(skills[0].body, "Always run clippy.");

    fs::write(dir.path().join("AGENTS.md"), "No unsafe code.")?;
    fs::write(dir.path().join("CLAUDE.md"), "Keep PRs small.")?;
    let rules = SkillLoader::load_workspace_rules(dir.path())?;
    assert_eq!(rules.files.len(), 2);
    assert!(rules.combined().contains("No unsafe code."));
    assert!(rules.combined().contains("Keep PRs small."));

    Ok(())
}

#[test]
fn jsonl_session_store_recovers_partial_tail_and_errors_mid_file() -> TestResult {
    let dir = tempdir()?;
    let store = JsonlSessionStore::new(dir.path().to_path_buf());
    let now = Utc::now();
    let thread_id = ThreadId::new_v4();
    let summary = ThreadSummary {
        thread_id: thread_id.clone(),
        title: Some("Crash test".to_owned()),
        workspace_dir: None,
        created_at: now,
        updated_at: now,
        turn_count: 1,
    };

    store.create_thread(summary.clone())?;
    store.append(
        &thread_id,
        &SessionRecord::Message(ChatMessage::user("hello")),
    )?;
    store.append(
        &thread_id,
        &SessionRecord::Event(HarnessEvent::TurnCompleted {
            thread_id: thread_id.clone(),
            turn_id: TurnId::new_v4(),
            completed_at: now,
        }),
    )?;

    let path = store.thread_path(&thread_id);
    let mut file = OpenOptions::new().append(true).open(&path)?;
    file.write_all(b"{\"record\":\"message\",\"role\":\"user\",\"content\":\"trun")?;
    file.flush()?;

    let (resumed_header, records) = store.resume_thread(&thread_id)?;
    assert_eq!(resumed_header, summary);
    assert_eq!(records.len(), 3);
    assert_eq!(store.list_threads()?.len(), 1);

    let corrupt_id = ThreadId::new_v4();
    let corrupt_path = store.thread_path(&corrupt_id);
    let header_line = serde_json::to_string(&SessionRecord::Header(summary))?;
    let msg_line = serde_json::to_string(&SessionRecord::Message(ChatMessage::user("after")))?;
    fs::write(
        &corrupt_path,
        format!("{header_line}\n{{broken mid-file json\n{msg_line}\n"),
    )?;
    assert!(matches!(
        store.load(&corrupt_id),
        Err(CoreError::SessionCorrupted { line: 2, .. })
    ));

    Ok(())
}

#[test]
fn jsonl_session_store_appends_cleanly_after_torn_tail() -> TestResult {
    let dir = tempdir()?;
    let store = JsonlSessionStore::new(dir.path().to_path_buf());
    let now = Utc::now();
    let thread_id = ThreadId::new_v4();
    let summary = ThreadSummary {
        thread_id: thread_id.clone(),
        title: Some("Torn tail".to_owned()),
        workspace_dir: None,
        created_at: now,
        updated_at: now,
        turn_count: 1,
    };
    store.create_thread(summary.clone())?;

    let path = store.thread_path(&thread_id);
    let mut file = OpenOptions::new().append(true).open(&path)?;
    let torn = "{\"record\":\"message\",\"role\":\"user\",\"content\":\"caf\u{e9} \u{1F600}";
    let torn_bytes = torn.as_bytes();
    file.write_all(&torn_bytes[..torn_bytes.len() - 2])?;
    file.flush()?;
    drop(file);

    let records = store.load(&thread_id)?;
    assert_eq!(records.len(), 1);

    store.append(
        &thread_id,
        &SessionRecord::Message(ChatMessage::user("first after crash")),
    )?;
    store.append(
        &thread_id,
        &SessionRecord::Message(ChatMessage::user("second after crash")),
    )?;

    let (header, records) = store.resume_thread(&thread_id)?;
    assert_eq!(header, summary);
    assert_eq!(
        records,
        vec![
            SessionRecord::Header(summary.clone()),
            SessionRecord::Message(ChatMessage::user("first after crash")),
            SessionRecord::Message(ChatMessage::user("second after crash")),
        ]
    );
    assert_eq!(store.frame_count(&thread_id)?, 3);

    let complete_id = ThreadId::new_v4();
    let complete_path = store.thread_path(&complete_id);
    let header_line = serde_json::to_string(&SessionRecord::Header(summary))?;
    fs::write(&complete_path, header_line)?;
    store.append(
        &complete_id,
        &SessionRecord::Message(ChatMessage::user("kept")),
    )?;
    assert_eq!(store.load(&complete_id)?.len(), 2);

    Ok(())
}

#[test]
fn head_tail_truncation_and_context_compaction() {
    let small = "line 1\nline 2";
    let unchanged = truncate_head_tail(small, 1024, 10);
    assert!(!unchanged.truncated);
    assert_eq!(unchanged.content, small);
    assert_eq!(unchanged.total_lines, 2);
    assert_eq!(unchanged.total_bytes, small.len());

    let many_lines: String = (0..100)
        .map(|i| format!("line-{i:03}-payload"))
        .collect::<Vec<_>>()
        .join("\n");
    let truncated = truncate_head_tail(&many_lines, 240, 8);
    assert!(truncated.truncated);
    assert_eq!(truncated.total_lines, 100);
    assert_eq!(truncated.total_bytes, many_lines.len());
    assert!(truncated.content.len() <= 240);
    assert!(truncated.content.contains("omitted"));
    assert!(truncated.content.contains("line-000-payload"));
    assert!(truncated.content.contains("line-099-payload"));

    let compactor = ContextCompactor::new(60, 2);
    let mut messages = vec![ChatMessage::system("Always be concise.")];
    for i in 0..10 {
        messages.push(ChatMessage::user(format!("Turn {i}: {}", "x".repeat(80))));
    }
    let result = compactor.compact(Some("Root system prompt"), &messages);
    assert!(result.compacted);
    assert!(result.after_tokens < result.before_tokens);
    assert!(result.summary.is_some());
    assert_eq!(result.messages[0].content, "Always be concise.");
    assert_eq!(result.messages.len(), 4);
    assert!(result.messages[2].content.starts_with("Turn 8:"));
    assert!(result.messages[3].content.starts_with("Turn 9:"));
}

fn expired_token(refresh: &str) -> StoredToken {
    StoredToken {
        access_token: dummy_val("stale"),
        refresh_token: Some(refresh.to_owned()),
        expires_at: Some(Utc::now() - ChronoDuration::minutes(5)),
        token_type: "Bearer".to_owned(),
        scope: None,
        account_label: None,
        model: None,
    }
}

fn oauth_client_config(token_url: String) -> OAuthConfig {
    OAuthConfig {
        client_id: "dh-generic".to_owned(),
        auth_url: "https://example.com/auth".to_owned(),
        token_url,
        device_auth_url: None,
        redirect_uri: "http://127.0.0.1/callback".to_owned(),
        scopes: Vec::new(),
        extra_params: BTreeMap::new(),
    }
}

#[tokio::test]
async fn expired_oauth_login_refreshes_with_its_recorded_client() -> TestResult {
    let dir = tempdir()?;
    let store = CredentialStore::new(dir.path().join("credentials.json"));
    let renewed = dummy_val("renewed");
    let rotated = dummy_val("rotated");
    let body = json!({
        "access_token": renewed,
        "refresh_token": rotated,
        "expires_in": 3600
    })
    .to_string();
    let (port, server) = spawn_one_shot_http_server(body, "application/json").await?;
    let provider = ProviderKind::Custom("generic".to_owned());
    let config = oauth_client_config(format!("http://127.0.0.1:{port}/token"));
    let first = dummy_val("first");
    store.set_oauth_login(&provider, expired_token(&first), &config)?;
    let resolver = AuthResolver::new(store.clone(), AuthOverrides::default())
        .with_http_client(reqwest::Client::new())
        .with_env_override(BTreeMap::new());

    assert!(resolver.status_for_provider(&provider).connected);
    let credential = resolver.resolve(&provider).await?;
    assert_eq!(credential.secret, renewed);
    assert!(server.await?.contains("client_id=dh-generic"));
    let client = store
        .oauth_client(&rotated)?
        .ok_or("client follows rotation")?;
    assert_eq!(client.token_url, config.token_url);
    assert_eq!(store.oauth_client(&first)?, None);

    // A token from a different login never reaches this client's server.
    let other = ProviderKind::Custom("other".to_owned());
    store.set(&other, expired_token(&dummy_val("unbound")))?;
    assert_eq!(resolver.usable_token(&other).await?, None);
    assert!(!resolver.status_for_provider(&other).connected);
    Ok(())
}

#[tokio::test]
async fn failed_oauth_refresh_keeps_the_env_key_fallback() -> TestResult {
    let dir = tempdir()?;
    let store = CredentialStore::new(dir.path().join("credentials.json"));
    let provider = ProviderKind::Custom("generic".to_owned());
    let config = oauth_client_config("http://127.0.0.1:1/token".to_owned());
    store.set_oauth_login(&provider, expired_token(&dummy_val("dead")), &config)?;
    let resolver = |env: BTreeMap<String, String>| {
        AuthResolver::new(store.clone(), AuthOverrides::default())
            .with_http_client(reqwest::Client::new())
            .with_env_override(env)
    };

    let env = BTreeMap::from([("DARKHORSE_API_KEY".to_owned(), dummy_val("env-key"))]);
    let credential = resolver(env).resolve(&provider).await?;
    assert_eq!(credential.secret, dummy_val("env-key"));
    assert!(resolver(BTreeMap::new()).resolve(&provider).await.is_err());
    Ok(())
}
