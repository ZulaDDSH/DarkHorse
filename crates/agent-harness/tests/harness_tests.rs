#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use agent_core::{
    ChatMessage, CompletionRequest, ContextCompactor, CoreError, DEFAULT_MAX_CONTENT_BYTES,
    DEFAULT_MAX_SNIPPET_BYTES, JsonlSessionStore, LlmProvider, MemoryStore, MessageRole,
    MockProvider, PluginStore, ProviderEventStream, SaveMemoryRequest, SessionRecord, StreamEvent,
    Tool, ToolCallRequest, ToolContext, ToolRegistry,
};
use agent_harness::{
    ApprovalBroker, HarnessConfig, HarnessError, HarnessRuntime, PolicyDecision, PolicyEngine,
    SandboxPolicy, StdioServer, WsServer,
};
use agent_protocol::methods::names;
use agent_protocol::{
    ApprovalDecision, ApprovalId, ApprovalKind, ApprovalRespondParams, HarnessEvent, ItemId,
    JsonRpcRequest, McpServerConfig, McpTransport, MemoryDeleteResult, MemoryListResult,
    MemoryPinResult, MemorySaveResult, MemoryScope, MemorySearchResult, ProviderKind, RequestId,
    RpcMessage, StdioCodec, ThreadCreateParams, ThreadCreateResult, ThreadId, ThreadListParams,
    ToolOutputEnvelope, TurnId, TurnStartParams, TurnStartResult,
};
use async_trait::async_trait;
use futures_util::{SinkExt as _, StreamExt as _};
use serde_json::{Value, json};
use tempfile::tempdir;
use tokio::sync::broadcast;
use tokio_tungstenite::tungstenite::Message as WsMessage;

type TestResult = Result<(), Box<dyn std::error::Error>>;

struct WriteStubTool;

#[async_trait]
impl Tool for WriteStubTool {
    fn name(&self) -> &'static str {
        "write_file"
    }

    fn description(&self) -> &'static str {
        "Writes text to a file"
    }

    fn input_schema(&self) -> Value {
        json!({"type": "object", "properties": {"path": {"type": "string"}, "content": {"type": "string"}}})
    }

    fn approval_kind(&self) -> Option<ApprovalKind> {
        Some(ApprovalKind::FileWrite)
    }

    async fn execute(
        &self,
        input: Value,
        ctx: &ToolContext,
    ) -> Result<ToolOutputEnvelope, CoreError> {
        let rel = input
            .get("path")
            .and_then(Value::as_str)
            .unwrap_or("out.txt");
        let content = input
            .get("content")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let target = ctx.workspace_dir.join(rel);
        fs::write(&target, content)?;
        Ok(ToolOutputEnvelope::from_output(
            Some(0),
            2,
            format!("wrote {}", target.display()),
            String::new(),
        ))
    }
}

#[test]
fn policy_blocks_path_traversal_and_enforces_read_only() -> TestResult {
    let outer = tempdir()?;
    let workspace = outer.path().join("workspace");
    fs::create_dir_all(&workspace)?;
    let outside_file = outer.path().join("secret.txt");
    fs::write(&outside_file, "top-secret")?;

    let engine = PolicyEngine::new(SandboxPolicy::workspace_default(workspace.clone()))?;

    assert!(matches!(
        engine.evaluate_file_read(Path::new("nested/file.rs")),
        PolicyDecision::Allow
    ));
    assert!(matches!(
        engine.evaluate_file_read(&outside_file),
        PolicyDecision::Deny { .. }
    ));
    assert!(matches!(
        engine.evaluate_file_write(Path::new("../escape.txt")),
        PolicyDecision::Deny { .. }
    ));
    assert!(matches!(
        engine.evaluate_file_write(Path::new("subdir/new_file.rs")),
        PolicyDecision::RequireApproval {
            kind: ApprovalKind::FileWrite,
            ..
        }
    ));
    assert!(matches!(
        engine.evaluate_network("https://example.com"),
        PolicyDecision::Deny { .. }
    ));
    assert!(matches!(
        engine.evaluate_shell("rm -rf /"),
        PolicyDecision::Deny { .. }
    ));

    let mut ro_policy = SandboxPolicy::workspace_default(workspace);
    ro_policy.read_only = true;
    ro_policy.allowed_commands = vec!["git status".to_owned()];
    let ro_engine = PolicyEngine::new(ro_policy)?;

    assert!(matches!(
        ro_engine.evaluate_file_write(Path::new("inside.txt")),
        PolicyDecision::Deny { .. }
    ));
    assert!(matches!(
        ro_engine.evaluate_shell("cargo build"),
        PolicyDecision::Deny { .. }
    ));
    assert!(matches!(
        ro_engine.evaluate_shell("git status"),
        PolicyDecision::Allow
    ));

    Ok(())
}

#[tokio::test]
async fn approval_broker_pause_resume_session_cache_deny_and_timeout() -> TestResult {
    let broker = Arc::new(ApprovalBroker::new(Duration::from_secs(5)));
    let (tx, mut rx) = broadcast::channel(32);
    let thread_id = ThreadId::new_v4();
    let turn_id = TurnId::new_v4();

    let b1 = Arc::clone(&broker);
    let tx1 = tx.clone();
    let tid1 = thread_id.clone();
    let turn1 = turn_id.clone();
    let waiter = tokio::spawn(async move {
        b1.request_approval(
            &tid1,
            &turn1,
            ApprovalKind::ShellCommand,
            "Run cargo test".to_owned(),
            json!({"command": "cargo test"}),
            &tx1,
        )
        .await
    });

    let requested = rx.recv().await?;
    let approval_id = match requested {
        HarnessEvent::ApprovalRequested { request, .. } => request.id,
        other => return Err(format!("expected ApprovalRequested, got {other:?}").into()),
    };
    assert!(broker.resolve(&approval_id, ApprovalDecision::ApproveForSession));

    let decision = waiter.await??;
    assert_eq!(decision, ApprovalDecision::ApproveForSession);

    let resolved = rx.recv().await?;
    assert!(matches!(resolved, HarnessEvent::ApprovalResolved { .. }));

    let cached = broker
        .request_approval(
            &thread_id,
            &turn_id,
            ApprovalKind::ShellCommand,
            "Second shell cmd".to_owned(),
            json!({"command": "cargo test"}),
            &tx,
        )
        .await?;
    assert_eq!(cached, ApprovalDecision::ApproveForSession);

    let b2 = Arc::clone(&broker);
    let tx2 = tx.clone();
    let tid2 = thread_id.clone();
    let turn2 = turn_id.clone();
    let deny_waiter = tokio::spawn(async move {
        b2.request_approval(
            &tid2,
            &turn2,
            ApprovalKind::FileWrite,
            "Write file".to_owned(),
            json!({}),
            &tx2,
        )
        .await
    });
    let deny_req = rx.recv().await?;
    let deny_id = match deny_req {
        HarnessEvent::ApprovalRequested { request, .. } => request.id,
        other => return Err(format!("expected ApprovalRequested, got {other:?}").into()),
    };
    assert!(broker.resolve(
        &deny_id,
        ApprovalDecision::Deny {
            reason: Some("nope".to_owned())
        }
    ));
    let deny_dec = deny_waiter.await??;
    assert_eq!(
        deny_dec,
        ApprovalDecision::Deny {
            reason: Some("nope".to_owned())
        }
    );

    let fast_broker = ApprovalBroker::new(Duration::from_millis(30));
    let timed_out = fast_broker
        .request_approval(
            &thread_id,
            &turn_id,
            ApprovalKind::NetworkAccess,
            "Fetch URL".to_owned(),
            json!({}),
            &tx,
        )
        .await;
    assert!(matches!(
        timed_out,
        Err(HarnessError::ApprovalTimedOut { .. })
    ));

    Ok(())
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn runtime_turn_tool_loop_approval_and_jsonl_persistence() -> TestResult {
    let dir = tempdir()?;
    let workspace = dir.path().join("ws");
    let sessions_dir = dir.path().join("sessions");
    fs::create_dir_all(&workspace)?;
    fs::write(
        workspace.join("AGENTS.md"),
        "Follow strict workspace rules.",
    )?;

    let provider = Arc::new(MockProvider::new(vec![
        vec![
            Ok(StreamEvent::TextDelta("Creating file...".to_owned())),
            Ok(StreamEvent::ToolCall(ToolCallRequest {
                id: "tc_1".to_owned(),
                name: "write_file".to_owned(),
                arguments: json!({"path": "hello.txt", "content": "darkhorse"}),
            })),
            Ok(StreamEvent::Finished {
                stop_reason: Some("tool_use".to_owned()),
            }),
        ],
        vec![
            Ok(StreamEvent::TextDelta("All done!".to_owned())),
            Ok(StreamEvent::Finished {
                stop_reason: Some("stop".to_owned()),
            }),
        ],
    ]));

    let mut registry = ToolRegistry::new();
    registry.register(Arc::new(WriteStubTool));

    let policy = Arc::new(PolicyEngine::new(SandboxPolicy::workspace_default(
        workspace.clone(),
    ))?);
    let approvals = Arc::new(ApprovalBroker::new(Duration::from_secs(5)));
    let sessions = JsonlSessionStore::new(sessions_dir);
    let compactor = ContextCompactor::new(100_000, 4);
    let config = HarnessConfig::new(workspace.clone(), "mock-model");

    let runtime = Arc::new(HarnessRuntime::new(
        provider.clone(),
        Arc::new(registry),
        policy,
        approvals,
        sessions,
        compactor,
        config,
    ));

    let thread = runtime.create_thread(ThreadCreateParams {
        title: Some("Integration".to_owned()),
        workspace_dir: None,
        model: None,
        session_id: None,
    })?;
    assert_eq!(runtime.list_threads(&ThreadListParams::default())?.len(), 1);

    let mut events = runtime.subscribe();
    let rt_approver = Arc::clone(&runtime);
    let approver = tokio::spawn(async move {
        let mut saw_delta = false;
        let mut saw_completed = false;
        while let Ok(ev) = events.recv().await {
            match ev {
                HarnessEvent::ApprovalRequested { request, .. } => {
                    rt_approver.resolve_approval(&request.id, ApprovalDecision::ApproveOnce);
                }
                HarnessEvent::TextDelta { .. } => saw_delta = true,
                HarnessEvent::TurnCompleted { .. } => {
                    saw_completed = true;
                    break;
                }
                _ => {}
            }
        }
        (saw_delta, saw_completed)
    });

    let turn_id = TurnId::new_v4();
    let output = runtime
        .run_turn(
            &thread.thread_id,
            &turn_id,
            "Write hello.txt".to_owned(),
            None,
        )
        .await?;
    assert_eq!(output, "All done!");
    assert_eq!(
        fs::read_to_string(workspace.join("hello.txt"))?,
        "darkhorse"
    );

    let (saw_delta, saw_completed) = approver.await?;
    assert!(saw_delta);
    assert!(saw_completed);

    let recorded = provider.recorded_requests().await;
    assert_eq!(recorded.len(), 2);
    assert!(
        recorded[0]
            .system
            .as_deref()
            .is_some_and(|s| s.contains("Follow strict workspace rules."))
    );

    let (resumed, history) = runtime.resume_thread(&thread.thread_id)?;
    assert_eq!(resumed.thread_id, thread.thread_id);
    assert!(history.len() >= 5);

    Ok(())
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn websocket_and_stdio_servers_round_trip_jsonrpc() -> TestResult {
    let dir = tempdir()?;
    let workspace = dir.path().join("ws");
    fs::create_dir_all(&workspace)?;

    let provider = Arc::new(MockProvider::new(vec![vec![
        Ok(StreamEvent::TextDelta("Hello over WS".to_owned())),
        Ok(StreamEvent::Finished {
            stop_reason: Some("stop".to_owned()),
        }),
    ]]));

    let policy = Arc::new(PolicyEngine::new(SandboxPolicy::workspace_default(
        workspace.clone(),
    ))?);
    let runtime = Arc::new(
        HarnessRuntime::new(
            provider,
            Arc::new(ToolRegistry::new()),
            policy,
            Arc::new(ApprovalBroker::default()),
            JsonlSessionStore::new(dir.path().join("sessions")),
            ContextCompactor::new(64_000, 4),
            HarnessConfig::new(workspace, "mock-model"),
        )
        .with_mcp_servers(vec![McpServerConfig {
            name: "docs".to_owned(),
            enabled: false,
            transport: McpTransport::StreamableHttp {
                url: "https://mcp.example.com".to_owned(),
                headers: BTreeMap::new(),
            },
        }]),
    );

    let (addr, token, _server_handle) = WsServer::bind("127.0.0.1:0", Arc::clone(&runtime)).await?;

    let health = reqwest::get(format!("http://{addr}/health")).await?;
    assert!(health.status().is_success());

    let (mut ws, _) =
        tokio_tungstenite::connect_async(format!("ws://{addr}/ws?token={token}")).await?;

    let create_req = JsonRpcRequest::typed(
        RequestId::new("1"),
        names::THREAD_CREATE,
        &ThreadCreateParams {
            title: Some("WS Thread".to_owned()),
            workspace_dir: None,
            model: None,
            session_id: None,
        },
    )?;
    ws.send(WsMessage::Text(
        serde_json::to_string(&RpcMessage::Request(create_req))?.into(),
    ))
    .await?;

    let mut created_thread_id = None;
    for _ in 0..4 {
        let Some(Ok(WsMessage::Text(txt))) = ws.next().await else {
            break;
        };
        let msg: RpcMessage = serde_json::from_str(txt.as_str())?;
        if let RpcMessage::Response(resp) = msg
            && resp.id == Some(RequestId::new("1"))
            && let Some(val) = resp.result
        {
            let parsed: ThreadCreateResult = serde_json::from_value(val)?;
            created_thread_id = Some(parsed.thread.thread_id);
            break;
        }
    }
    let thread_id = created_thread_id.ok_or("did not receive thread/create response")?;

    let start_req = JsonRpcRequest::typed(
        RequestId::new("2"),
        names::TURN_START,
        &TurnStartParams {
            thread_id: thread_id.clone(),
            input: "Say hi".to_owned(),
            model: None,
            compact_at_tokens: None,
            access_mode: None,
            reasoning_effort: None,
            team_mode: None,
            available_models: None,
            context_window: None,
        },
    )?;
    ws.send(WsMessage::Text(
        serde_json::to_string(&RpcMessage::Request(start_req))?.into(),
    ))
    .await?;

    let mut saw_start_resp = false;
    let mut saw_ws_delta = false;
    let mut saw_ws_completed = false;
    for _ in 0..16 {
        let next_frame = tokio::time::timeout(Duration::from_secs(3), ws.next()).await?;
        let Some(Ok(WsMessage::Text(txt))) = next_frame else {
            break;
        };
        let msg: RpcMessage = serde_json::from_str(txt.as_str())?;
        match msg {
            RpcMessage::Response(resp) if resp.id == Some(RequestId::new("2")) => {
                let val = resp.result.ok_or("missing turn/start result")?;
                let parsed: TurnStartResult = serde_json::from_value(val)?;
                assert_eq!(parsed.thread_id, thread_id);
                saw_start_resp = true;
            }
            RpcMessage::Notification(notif) if notif.method == names::HARNESS_EVENT => {
                if let Some(params) = notif.params {
                    let ev: HarnessEvent = serde_json::from_value(params)?;
                    match ev {
                        HarnessEvent::TextDelta { delta, .. } if delta == "Hello over WS" => {
                            saw_ws_delta = true;
                        }
                        HarnessEvent::TurnCompleted { .. } => {
                            saw_ws_completed = true;
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        if saw_start_resp && saw_ws_delta && saw_ws_completed {
            break;
        }
    }
    assert!(saw_start_resp);
    assert!(saw_ws_delta);
    assert!(saw_ws_completed);

    let stdio_req = JsonRpcRequest::new(
        RequestId::new("s1"),
        names::MCP_TOGGLE,
        Some(json!({"name": "docs", "enabled": true})),
    );
    let codec = StdioCodec::default();
    let input_line = codec.encode_line(&RpcMessage::Request(stdio_req))?;
    let mut output_buf = Vec::new();
    let stdio_server = StdioServer::new(codec);
    stdio_server
        .run(
            Arc::clone(&runtime),
            tokio::io::BufReader::new(input_line.as_bytes()),
            &mut output_buf,
        )
        .await?;
    let output_str = String::from_utf8(output_buf)?;
    let first_line = output_str.lines().next().ok_or("empty stdio output")?;
    let decoded: RpcMessage = codec.decode_line(first_line)?;
    assert!(matches!(decoded, RpcMessage::Response(r) if !r.is_error()));

    Ok(())
}

#[tokio::test]
async fn ws_server_guards_token_origin_and_header_auth() -> TestResult {
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
    use tokio_tungstenite::tungstenite::http::HeaderValue;

    let dir = tempdir()?;
    let workspace = dir.path().join("ws-guard");
    fs::create_dir_all(&workspace)?;

    let policy = Arc::new(PolicyEngine::new(SandboxPolicy::workspace_default(
        workspace.clone(),
    ))?);
    let runtime = Arc::new(HarnessRuntime::new(
        Arc::new(MockProvider::new(Vec::new())),
        Arc::new(ToolRegistry::new()),
        policy,
        Arc::new(ApprovalBroker::default()),
        JsonlSessionStore::new(dir.path().join("sessions")),
        ContextCompactor::new(64_000, 4),
        HarnessConfig::new(workspace, "mock-model"),
    ));

    let empty =
        WsServer::bind_with_token("127.0.0.1:0", Arc::clone(&runtime), "   ".to_owned()).await;
    assert!(
        matches!(empty, Err(HarnessError::InvalidState(_))),
        "an empty shared token must be rejected"
    );

    let remote = WsServer::bind("0.0.0.0:0", Arc::clone(&runtime)).await;
    assert!(
        matches!(remote, Err(HarnessError::InvalidState(_))),
        "a non-loopback bind must be refused without the remote opt-in"
    );

    let (addr, token, handle) = WsServer::bind_with_token(
        "127.0.0.1:0",
        Arc::clone(&runtime),
        "shared-secret".to_owned(),
    )
    .await?;
    assert_eq!(token, "shared-secret");

    let unauthenticated = tokio_tungstenite::connect_async(format!("ws://{addr}/ws")).await;
    match unauthenticated {
        Err(tokio_tungstenite::tungstenite::Error::Http(response)) => {
            assert_eq!(response.status().as_u16(), 401);
        }
        Err(err) => return Err(format!("unexpected handshake error: {err}").into()),
        Ok(_) => return Err("the app-server must reject connections without a token".into()),
    }

    let wrong = tokio_tungstenite::connect_async(format!("ws://{addr}/ws?token=wrong")).await;
    match wrong {
        Err(tokio_tungstenite::tungstenite::Error::Http(response)) => {
            assert_eq!(response.status().as_u16(), 401);
        }
        Err(err) => return Err(format!("unexpected handshake error: {err}").into()),
        Ok(_) => return Err("the app-server must reject a wrong token".into()),
    }

    let mut cross_origin = format!("ws://{addr}/ws?token={token}").into_client_request()?;
    cross_origin
        .headers_mut()
        .insert("origin", HeaderValue::from_static("https://evil.example"));
    match tokio_tungstenite::connect_async(cross_origin).await {
        Err(tokio_tungstenite::tungstenite::Error::Http(response)) => {
            assert_eq!(response.status().as_u16(), 403);
        }
        Err(err) => return Err(format!("unexpected handshake error: {err}").into()),
        Ok(_) => return Err("cross-origin WebSocket upgrades must be rejected".into()),
    }

    let mut header_auth = format!("ws://{addr}/ws").into_client_request()?;
    header_auth
        .headers_mut()
        .insert("x-darkhorse-token", HeaderValue::from_str(&token)?);
    let (mut ws, _) = tokio_tungstenite::connect_async(header_auth).await?;

    let create_req = JsonRpcRequest::typed(
        RequestId::new("hdr-1"),
        names::THREAD_CREATE,
        &ThreadCreateParams::default(),
    )?;
    ws.send(WsMessage::Text(
        serde_json::to_string(&RpcMessage::Request(create_req))?.into(),
    ))
    .await?;

    let mut authorized = false;
    for _ in 0..4 {
        let next_frame = tokio::time::timeout(Duration::from_secs(3), ws.next()).await?;
        let Some(Ok(WsMessage::Text(txt))) = next_frame else {
            break;
        };
        let msg: RpcMessage = serde_json::from_str(txt.as_str())?;
        if let RpcMessage::Response(resp) = msg
            && resp.id == Some(RequestId::new("hdr-1"))
        {
            authorized = !resp.is_error();
            break;
        }
    }
    assert!(authorized, "the x-darkhorse-token header must authenticate");

    handle.abort();
    Ok(())
}

#[tokio::test]
async fn async_stdio_framing_round_trips_and_enforces_bounds() -> TestResult {
    let codec = StdioCodec::new(256);
    let msg = RpcMessage::Response(agent_protocol::JsonRpcResponse::ok(
        RequestId::new("async-1"),
        json!({ "status": "ok" }),
    ));

    let mut wire = Vec::new();
    agent_core::codec::write_message_async(&codec, &mut wire, &msg).await?;

    let mut reader = tokio::io::BufReader::new(wire.as_slice());
    let decoded: Option<RpcMessage> =
        agent_core::codec::read_message_async(&codec, &mut reader).await?;
    let eof: Option<RpcMessage> =
        agent_core::codec::read_message_async(&codec, &mut reader).await?;
    assert_eq!(decoded, Some(msg));
    assert_eq!(eof, None);

    let tiny = StdioCodec::new(10);
    let oversized = b"0123456789abcdef\n";
    let mut oversized_reader = tokio::io::BufReader::new(oversized.as_slice());
    let err =
        agent_core::codec::read_message_async::<_, RpcMessage>(&tiny, &mut oversized_reader).await;
    assert!(matches!(
        err,
        Err(agent_protocol::ProtocolError::LineTooLong { max_bytes: 10, .. })
    ));

    Ok(())
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn connector_and_mcp_management_rpcs_persist_and_validate() -> TestResult {
    let dir = tempdir()?;
    let workspace = dir.path().join("ws");
    fs::create_dir_all(&workspace)?;

    let cred_store = agent_core::CredentialStore::new(dir.path().join("credentials.json"));
    let resolver = Arc::new(
        agent_core::AuthResolver::new(cred_store.clone(), agent_core::AuthOverrides::default())
            .with_env_override(BTreeMap::new()),
    );
    let policy = Arc::new(PolicyEngine::new(SandboxPolicy::workspace_default(
        workspace.clone(),
    ))?);
    let runtime = Arc::new(
        HarnessRuntime::new(
            Arc::new(MockProvider::new(Vec::new())),
            Arc::new(ToolRegistry::new()),
            policy,
            Arc::new(ApprovalBroker::default()),
            JsonlSessionStore::new(dir.path().join("sessions")),
            ContextCompactor::new(64_000, 4),
            HarnessConfig::new(workspace, "mock-model"),
        )
        .with_auth_resolver(resolver),
    );

    let fixture_val = format!("fixture-key-{}", 77);
    let cfg_req = JsonRpcRequest::new(
        RequestId::new("c1"),
        names::CONNECTOR_CONFIGURE,
        Some(json!({
            "provider": { "kind": "anthropic" },
            "auth_mode": "api_key",
            "api_key": fixture_val
        })),
    );
    let cfg_resp = agent_harness::dispatch_request(&runtime, cfg_req);
    assert!(!cfg_resp.is_error());
    assert!(
        cred_store
            .get(&agent_protocol::ProviderKind::Anthropic)?
            .is_some()
    );

    let logout_req = JsonRpcRequest::new(
        RequestId::new("c2"),
        names::CONNECTOR_LOGOUT,
        Some(json!({ "provider": { "kind": "anthropic" } })),
    );
    let logout_resp = agent_harness::dispatch_request(&runtime, logout_req);
    assert!(!logout_resp.is_error());
    assert!(
        cred_store
            .get(&agent_protocol::ProviderKind::Anthropic)?
            .is_none()
    );

    let oauth_missing = JsonRpcRequest::new(
        RequestId::new("c3"),
        names::CONNECTOR_OAUTH_START,
        Some(json!({ "provider": { "kind": "open_ai_compatible", "name": "custom-gw" } })),
    );
    let oauth_err = agent_harness::dispatch_request_async(&runtime, oauth_missing).await;
    assert!(oauth_err.is_error());

    let oauth_default = JsonRpcRequest::new(
        RequestId::new("c3b"),
        names::CONNECTOR_OAUTH_START,
        Some(json!({ "provider": { "kind": "open_ai" } })),
    );
    let oauth_default_resp = agent_harness::dispatch_request_async(&runtime, oauth_default).await;
    assert!(!oauth_default_resp.is_error());
    let oauth_default_res: agent_protocol::ConnectorOAuthStartResult = serde_json::from_value(
        oauth_default_resp
            .result
            .ok_or("missing default oauth result")?,
    )?;
    assert!(
        oauth_default_res
            .auth_url
            .contains("code_challenge_method=S256")
    );
    assert_ne!(oauth_default_res.state, "");

    let oauth_ok = JsonRpcRequest::new(
        RequestId::new("c4"),
        names::CONNECTOR_OAUTH_START,
        Some(json!({
            "provider": { "kind": "open_ai" },
            "client_id": "dh-desktop",
            "auth_url": "https://auth.example.com/authorize",
            "token_url": "https://auth.example.com/token",
            "scopes": ["openid"]
        })),
    );
    let oauth_resp = agent_harness::dispatch_request_async(&runtime, oauth_ok).await;
    assert!(!oauth_resp.is_error());
    let oauth_res: agent_protocol::ConnectorOAuthStartResult =
        serde_json::from_value(oauth_resp.result.ok_or("missing oauth result")?)?;
    assert!(oauth_res.auth_url.contains("code_challenge_method=S256"));
    assert_ne!(oauth_res.state, "");

    let add_req = JsonRpcRequest::new(
        RequestId::new("m1"),
        names::MCP_ADD,
        Some(json!({
            "config": {
                "name": "github",
                "enabled": true,
                "transport": {
                    "transport": "streamable_http",
                    "url": "https://mcp.example.com/gh",
                    "headers": {}
                }
            }
        })),
    );
    let add_resp = agent_harness::dispatch_request(&runtime, add_req);
    assert!(!add_resp.is_error());
    assert_eq!(runtime.list_mcp_servers(true).len(), 1);
    assert!(dir.path().join("mcp_servers.json").is_file());

    let rem_req = JsonRpcRequest::new(
        RequestId::new("m2"),
        names::MCP_REMOVE,
        Some(json!({ "name": "github" })),
    );
    let rem_resp = agent_harness::dispatch_request(&runtime, rem_req);
    assert!(!rem_resp.is_error());
    assert_eq!(runtime.list_mcp_servers(true).len(), 0);

    Ok(())
}

struct NamedStubTool {
    tool_name: &'static str,
}

#[async_trait]
impl Tool for NamedStubTool {
    fn name(&self) -> &'static str {
        self.tool_name
    }

    fn description(&self) -> &'static str {
        "Stub tool for policy routing tests"
    }

    fn input_schema(&self) -> Value {
        json!({ "type": "object" })
    }

    fn approval_kind(&self) -> Option<ApprovalKind> {
        None
    }

    async fn execute(
        &self,
        _input: Value,
        _ctx: &ToolContext,
    ) -> Result<ToolOutputEnvelope, CoreError> {
        Ok(ToolOutputEnvelope::from_output(
            Some(0),
            1,
            format!("ok:{}", self.tool_name),
            String::new(),
        ))
    }
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn memory_rpcs_round_trip_and_typed_errors() -> TestResult {
    let dir = tempdir()?;
    let workspace = dir.path().join("ws");
    let global_mem = dir.path().join("global-memory");
    let project_mem = workspace.join(".darkhorse").join("memory");
    fs::create_dir_all(&workspace)?;

    let policy = Arc::new(PolicyEngine::new(SandboxPolicy::workspace_default(
        workspace.clone(),
    ))?);
    let runtime = Arc::new(
        HarnessRuntime::new(
            Arc::new(MockProvider::new(Vec::new())),
            Arc::new(ToolRegistry::new()),
            policy,
            Arc::new(ApprovalBroker::default()),
            JsonlSessionStore::new(dir.path().join("sessions")),
            ContextCompactor::new(64_000, 4),
            HarnessConfig::new(workspace, "mock-model"),
        )
        .with_memory_store(MemoryStore::new(global_mem, Some(project_mem))),
    );

    let save_global = agent_harness::dispatch_request(
        &runtime,
        JsonRpcRequest::new(
            RequestId::new("mem-1"),
            names::MEMORY_SAVE,
            Some(json!({
                "id": "global-style",
                "scope": "global",
                "title": "Coding Preferences",
                "content": "Prefer concise Rust functions with typed errors.",
                "tags": ["style", "rust"],
                "pinned": true
            })),
        ),
    );
    assert!(!save_global.is_error());
    let global_res: MemorySaveResult =
        serde_json::from_value(save_global.result.ok_or("missing save_global result")?)?;
    assert_eq!(global_res.entry.id, "global-style");
    assert_eq!(global_res.entry.scope, MemoryScope::Global);
    assert!(global_res.entry.pinned);

    let save_proj = agent_harness::dispatch_request(
        &runtime,
        JsonRpcRequest::new(
            RequestId::new("mem-2"),
            names::MEMORY_SAVE,
            Some(json!({
                "id": "deploy-checklist",
                "scope": "project",
                "title": "Release Runbook",
                "content": "Run canary smoke tests before production rollout.",
                "tags": ["ops"],
                "pinned": false
            })),
        ),
    );
    assert!(!save_proj.is_error());

    let list_pinned = agent_harness::dispatch_request(
        &runtime,
        JsonRpcRequest::new(
            RequestId::new("mem-3"),
            names::MEMORY_LIST,
            Some(json!({ "pinned_only": true })),
        ),
    );
    assert!(!list_pinned.is_error());
    let listed_pinned: MemoryListResult =
        serde_json::from_value(list_pinned.result.ok_or("missing list_pinned result")?)?;
    assert_eq!(listed_pinned.entries.len(), 1);
    assert_eq!(listed_pinned.entries[0].id, "global-style");

    let search_resp = agent_harness::dispatch_request(
        &runtime,
        JsonRpcRequest::new(
            RequestId::new("mem-4"),
            names::MEMORY_SEARCH,
            Some(json!({ "query": "canary rollout", "scope": "project", "limit": 5 })),
        ),
    );
    assert!(!search_resp.is_error());
    let search_res: MemorySearchResult =
        serde_json::from_value(search_resp.result.ok_or("missing search result")?)?;
    assert_eq!(search_res.hits.len(), 1);
    assert_eq!(search_res.hits[0].entry.id, "deploy-checklist");

    let pin_resp = agent_harness::dispatch_request(
        &runtime,
        JsonRpcRequest::new(
            RequestId::new("mem-5"),
            names::MEMORY_PIN,
            Some(json!({ "id": "deploy-checklist", "scope": "project", "pinned": true })),
        ),
    );
    assert!(!pin_resp.is_error());
    let pin_res: MemoryPinResult =
        serde_json::from_value(pin_resp.result.ok_or("missing pin result")?)?;
    assert!(pin_res.entry.pinned);

    let missing_pin = agent_harness::dispatch_request(
        &runtime,
        JsonRpcRequest::new(
            RequestId::new("mem-6"),
            names::MEMORY_PIN,
            Some(json!({ "id": "nonexistent-id", "scope": "project", "pinned": true })),
        ),
    );
    assert!(missing_pin.is_error());

    let del_resp = agent_harness::dispatch_request(
        &runtime,
        JsonRpcRequest::new(
            RequestId::new("mem-7"),
            names::MEMORY_DELETE,
            Some(json!({ "id": "deploy-checklist", "scope": "project" })),
        ),
    );
    assert!(!del_resp.is_error());
    let del_res: MemoryDeleteResult =
        serde_json::from_value(del_resp.result.ok_or("missing delete result")?)?;
    assert!(del_res.deleted);

    let invalid_id_save = agent_harness::dispatch_request(
        &runtime,
        JsonRpcRequest::new(
            RequestId::new("mem-8"),
            names::MEMORY_SAVE,
            Some(json!({
                "id": "../escape",
                "scope": "project",
                "title": "Bad",
                "content": "Should fail"
            })),
        ),
    );
    assert!(invalid_id_save.is_error());

    Ok(())
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn pinned_only_static_prefix_injection_is_deterministic_and_budget_capped() -> TestResult {
    let dir = tempdir()?;
    let workspace = dir.path().join("ws");
    let global_mem = dir.path().join("global-memory");
    let project_mem = workspace.join(".darkhorse").join("memory");
    fs::create_dir_all(&workspace)?;

    let budget_bytes = 220;
    let store = MemoryStore::new(global_mem, Some(project_mem)).with_limits(
        DEFAULT_MAX_CONTENT_BYTES,
        DEFAULT_MAX_SNIPPET_BYTES,
        budget_bytes,
    );

    store.save(
        SaveMemoryRequest::new(
            MemoryScope::Global,
            "Global Rule",
            "Always keep prompts cache-safe.",
        )
        .with_id("a-global")
        .with_pinned(true),
    )?;
    store.save(
        SaveMemoryRequest::new(
            MemoryScope::Project,
            "Project Convention",
            "Run cargo fmt and clippy before merge. ".repeat(10),
        )
        .with_id("b-project")
        .with_pinned(true),
    )?;
    store.save(
        SaveMemoryRequest::new(
            MemoryScope::Project,
            "Situational Note",
            "UNPINNED_SECRET_TOKEN_NEVER_IN_SYSTEM_PROMPT",
        )
        .with_id("c-situational")
        .with_pinned(false),
    )?;

    let provider = Arc::new(MockProvider::new(vec![
        vec![
            Ok(StreamEvent::TextDelta("Turn 1".to_owned())),
            Ok(StreamEvent::Finished {
                stop_reason: Some("stop".to_owned()),
            }),
        ],
        vec![
            Ok(StreamEvent::TextDelta("Turn 2".to_owned())),
            Ok(StreamEvent::Finished {
                stop_reason: Some("stop".to_owned()),
            }),
        ],
    ]));

    let policy = Arc::new(PolicyEngine::new(SandboxPolicy::workspace_default(
        workspace.clone(),
    ))?);
    let runtime = HarnessRuntime::new(
        provider.clone(),
        Arc::new(ToolRegistry::new()),
        policy,
        Arc::new(ApprovalBroker::default()),
        JsonlSessionStore::new(dir.path().join("sessions")),
        ContextCompactor::new(64_000, 4),
        HarnessConfig::new(workspace, "mock-model"),
    )
    .with_memory_store(store)
    .with_plugin_store(PluginStore::new(dir.path().join("plugins")));

    let thread = runtime.create_thread(ThreadCreateParams {
        title: Some("Pinned Prefix".to_owned()),
        workspace_dir: None,
        model: None,
        session_id: None,
    })?;

    runtime
        .run_turn(
            &thread.thread_id,
            &TurnId::new_v4(),
            "First question".to_owned(),
            None,
        )
        .await?;
    runtime
        .run_turn(
            &thread.thread_id,
            &TurnId::new_v4(),
            "Second question".to_owned(),
            None,
        )
        .await?;

    let recorded = provider.recorded_requests().await;
    assert_eq!(recorded.len(), 2);
    let sys_1 = recorded[0]
        .system
        .as_deref()
        .ok_or("expected pinned memory system prefix on turn 1")?;
    let sys_2 = recorded[1]
        .system
        .as_deref()
        .ok_or("expected pinned memory system prefix on turn 2")?;

    assert_eq!(sys_1, sys_2);
    assert!(sys_1.contains("## Pinned Memory"));
    assert!(sys_1.contains("Global Rule"));
    assert!(!sys_1.contains("UNPINNED_SECRET_TOKEN_NEVER_IN_SYSTEM_PROMPT"));
    assert!(
        sys_1.len() <= budget_bytes,
        "system prefix is {} bytes but budget is {budget_bytes}: {:?}",
        sys_1.len(),
        sys_1.chars().take(600).collect::<String>()
    );

    Ok(())
}

#[tokio::test]
async fn memory_tools_route_through_policy_engine() -> TestResult {
    let dir = tempdir()?;
    let workspace = dir.path().join("ws");
    fs::create_dir_all(&workspace)?;

    let mut registry = ToolRegistry::new();
    for tool_name in [
        "memory_search",
        "memory_save",
        "memory_delete",
        "memory_pin",
    ] {
        registry.register(Arc::new(NamedStubTool { tool_name }));
    }
    let tools = Arc::new(registry);

    let writable_policy = Arc::new(PolicyEngine::new(SandboxPolicy::workspace_default(
        workspace.clone(),
    ))?);
    let writable_rt = HarnessRuntime::new(
        Arc::new(MockProvider::new(Vec::new())),
        Arc::clone(&tools),
        writable_policy,
        Arc::new(ApprovalBroker::default()),
        JsonlSessionStore::new(dir.path().join("sessions-rw")),
        ContextCompactor::new(64_000, 4),
        HarnessConfig::new(workspace.clone(), "mock-model"),
    );

    let tid = ThreadId::new_v4();
    let turn_id = TurnId::new_v4();
    for tool_name in [
        "memory_search",
        "memory_save",
        "memory_delete",
        "memory_pin",
    ] {
        let out = writable_rt
            .execute_tool_with_policy(&tid, &turn_id, &ItemId::new_v4(), tool_name, json!({}))
            .await?;
        assert_eq!(out.stdout, format!("ok:{tool_name}"));
    }

    let mut ro_sandbox = SandboxPolicy::workspace_default(workspace.clone());
    ro_sandbox.read_only = true;
    let ro_policy = Arc::new(PolicyEngine::new(ro_sandbox)?);
    let ro_rt = HarnessRuntime::new(
        Arc::new(MockProvider::new(Vec::new())),
        tools,
        ro_policy,
        Arc::new(ApprovalBroker::default()),
        JsonlSessionStore::new(dir.path().join("sessions-ro")),
        ContextCompactor::new(64_000, 4),
        HarnessConfig::new(workspace, "mock-model"),
    );

    let search_out = ro_rt
        .execute_tool_with_policy(
            &tid,
            &turn_id,
            &ItemId::new_v4(),
            "memory_search",
            json!({}),
        )
        .await?;
    assert_eq!(search_out.stdout, "ok:memory_search");

    for mutating in ["memory_save", "memory_delete", "memory_pin"] {
        let err = ro_rt
            .execute_tool_with_policy(&tid, &turn_id, &ItemId::new_v4(), mutating, json!({}))
            .await;
        assert!(matches!(err, Err(HarnessError::PolicyDenied { .. })));
    }

    Ok(())
}

#[tokio::test]
async fn stdio_server_keeps_long_requests_intact_while_events_stream() -> TestResult {
    use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _};

    let dir = tempdir()?;
    let workspace = dir.path().join("stdio-long");
    fs::create_dir_all(&workspace)?;
    let runtime = Arc::new(HarnessRuntime::new(
        Arc::new(MockProvider::new(Vec::new())),
        Arc::new(ToolRegistry::new()),
        Arc::new(PolicyEngine::new(SandboxPolicy::workspace_default(
            workspace.clone(),
        ))?),
        Arc::new(ApprovalBroker::default()),
        JsonlSessionStore::new(dir.path().join("sessions")),
        ContextCompactor::new(64_000, 4),
        HarnessConfig::new(workspace, "mock-model"),
    ));

    let (mut client_in, server_in) = tokio::io::duplex(64 * 1024);
    let (server_out, client_out) = tokio::io::duplex(64 * 1024);
    let server_rt = Arc::clone(&runtime);
    let server = tokio::spawn(async move {
        StdioServer::new(StdioCodec::default())
            .run(server_rt, tokio::io::BufReader::new(server_in), server_out)
            .await
    });

    let event_tx = runtime.event_sender().clone();
    let pump = tokio::spawn(async move {
        let thread_id = ThreadId::new_v4();
        loop {
            let _ = event_tx.send(HarnessEvent::TurnCompleted {
                thread_id: thread_id.clone(),
                turn_id: TurnId::new_v4(),
                completed_at: chrono::Utc::now(),
            });
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    });

    let reader = tokio::spawn(async move {
        let mut lines = tokio::io::BufReader::new(client_out).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            if let Ok(RpcMessage::Response(resp)) = serde_json::from_str::<RpcMessage>(&line) {
                return Some(resp);
            }
        }
        None
    });

    let title = "t".repeat(40 * 1024);
    let req = JsonRpcRequest::new(
        RequestId::new("big"),
        names::THREAD_CREATE,
        Some(json!({ "title": title })),
    );
    let line = StdioCodec::default().encode_line(&RpcMessage::Request(req))?;
    for chunk in line.as_bytes().chunks(1500) {
        client_in.write_all(chunk).await?;
        client_in.flush().await?;
        tokio::time::sleep(Duration::from_millis(2)).await;
    }

    let resp = tokio::time::timeout(Duration::from_secs(10), reader)
        .await??
        .ok_or("no response from stdio server")?;
    pump.abort();
    drop(client_in);
    assert_eq!(resp.id, Some(RequestId::new("big")));
    assert!(!resp.is_error(), "long request was garbled: {resp:?}");
    let _ = tokio::time::timeout(Duration::from_secs(5), server).await;
    Ok(())
}

struct BigOutputTool;

#[async_trait]
impl Tool for BigOutputTool {
    fn name(&self) -> &'static str {
        "big_output"
    }

    fn description(&self) -> &'static str {
        "Returns a large result"
    }

    fn input_schema(&self) -> Value {
        json!({"type": "object"})
    }

    fn approval_kind(&self) -> Option<ApprovalKind> {
        None
    }

    async fn execute(
        &self,
        _input: Value,
        _ctx: &ToolContext,
    ) -> Result<ToolOutputEnvelope, CoreError> {
        Ok(ToolOutputEnvelope::from_output(
            Some(0),
            1,
            "x".repeat(30_000),
            String::new(),
        ))
    }
}

#[tokio::test]
async fn tool_output_that_overflows_the_window_is_compacted_inside_the_loop() -> TestResult {
    let dir = tempdir()?;
    let workspace = dir.path().join("ws");
    let sessions_dir = dir.path().join("sessions");
    fs::create_dir_all(&workspace)?;

    let provider = Arc::new(MockProvider::new(vec![
        vec![
            Ok(StreamEvent::ToolCall(ToolCallRequest {
                id: "big_1".to_owned(),
                name: "big_output".to_owned(),
                arguments: json!({}),
            })),
            Ok(StreamEvent::Finished {
                stop_reason: Some("tool_use".to_owned()),
            }),
        ],
        vec![
            Ok(StreamEvent::TextDelta("summarised".to_owned())),
            Ok(StreamEvent::Finished {
                stop_reason: Some("stop".to_owned()),
            }),
        ],
    ]));
    let mut registry = ToolRegistry::new();
    registry.register(Arc::new(BigOutputTool));
    let runtime = HarnessRuntime::new(
        provider.clone(),
        Arc::new(registry),
        Arc::new(PolicyEngine::new(SandboxPolicy::workspace_default(
            workspace.clone(),
        ))?),
        Arc::new(ApprovalBroker::new(Duration::from_secs(5))),
        JsonlSessionStore::new(sessions_dir.clone()),
        ContextCompactor::new(100_000, 1),
        HarnessConfig::new(workspace, "mock-model"),
    )
    .with_global_dir(dir.path().join("global"));

    let thread = runtime.create_thread(ThreadCreateParams {
        title: Some("Compaction".to_owned()),
        workspace_dir: None,
        model: None,
        session_id: None,
    })?;
    let seed = JsonlSessionStore::new(sessions_dir);
    for message in [
        ChatMessage::user("a".repeat(4_000)),
        ChatMessage::assistant("b".repeat(4_000)),
    ] {
        seed.append(&thread.thread_id, &SessionRecord::Message(message))?;
    }

    let mut events = runtime.subscribe();
    let output = runtime
        .run_turn_with_options(
            &thread.thread_id,
            &TurnId::new_v4(),
            "go".to_owned(),
            None,
            Some(8_000),
        )
        .await?;
    assert_eq!(output, "summarised");

    let recorded = provider.recorded_requests().await;
    assert_eq!(recorded.len(), 2);
    assert_eq!(recorded[0].messages.len(), 3);
    let compacted: Vec<MessageRole> = recorded[1].messages.iter().map(|m| m.role).collect();
    assert_eq!(
        compacted,
        vec![
            MessageRole::System,
            MessageRole::User,
            MessageRole::Assistant,
            MessageRole::Tool
        ]
    );

    let mut compactions = 0usize;
    while let Ok(event) = events.try_recv() {
        if matches!(event, HarnessEvent::ContextCompacted { .. }) {
            compactions += 1;
        }
    }
    assert_eq!(compactions, 1);
    Ok(())
}

struct StalledProvider;

#[async_trait]
impl LlmProvider for StalledProvider {
    fn provider_kind(&self) -> ProviderKind {
        ProviderKind::Custom("stalled".to_owned())
    }

    async fn stream_completion(
        &self,
        _request: CompletionRequest,
    ) -> Result<ProviderEventStream, CoreError> {
        std::future::pending().await
    }
}

fn server_runtime(
    dir: &Path,
    provider: Arc<dyn LlmProvider>,
) -> Result<HarnessRuntime, Box<dyn std::error::Error>> {
    let workspace = dir.join("workspace");
    fs::create_dir_all(&workspace)?;
    Ok(HarnessRuntime::new(
        provider,
        Arc::new(ToolRegistry::new()),
        Arc::new(PolicyEngine::new(SandboxPolicy::workspace_default(
            workspace.clone(),
        ))?),
        Arc::new(ApprovalBroker::default()),
        JsonlSessionStore::new(dir.join("sessions")),
        ContextCompactor::new(64_000, 4),
        HarnessConfig::new(workspace, "mock-model"),
    ))
}

#[tokio::test]
async fn oversized_stdio_response_is_reported_and_the_server_keeps_serving() -> TestResult {
    use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _};

    let dir = tempdir()?;
    let runtime = Arc::new(
        server_runtime(dir.path(), Arc::new(MockProvider::new(Vec::new())))?.with_mcp_servers(
            vec![McpServerConfig {
                name: "docs".to_owned(),
                enabled: true,
                transport: McpTransport::StreamableHttp {
                    url: format!("https://mcp.example.com/{}", "a".repeat(4096)),
                    headers: BTreeMap::new(),
                },
            }],
        ),
    );

    let (mut client_in, server_in) = tokio::io::duplex(64 * 1024);
    let (server_out, client_out) = tokio::io::duplex(64 * 1024);
    let server = tokio::spawn(async move {
        StdioServer::new(StdioCodec::new(1024))
            .run(runtime, tokio::io::BufReader::new(server_in), server_out)
            .await
    });
    let mut lines = tokio::io::BufReader::new(client_out).lines();

    for (id, method, params, too_large) in [
        ("list", names::MCP_LIST, json!({}), true),
        ("threads", names::THREAD_LIST, json!({}), false),
    ] {
        let req = JsonRpcRequest::new(RequestId::new(id), method, Some(params));
        let line = StdioCodec::default().encode_line(&RpcMessage::Request(req))?;
        client_in.write_all(line.as_bytes()).await?;
        // Startup recovery publishes an event, which can arrive ahead of a reply.
        let resp = loop {
            let reply = tokio::time::timeout(Duration::from_secs(10), lines.next_line())
                .await??
                .ok_or("stdio server closed the stream")?;
            if let RpcMessage::Response(resp) = serde_json::from_str(&reply)? {
                break resp;
            }
        };
        assert_eq!(resp.id, Some(RequestId::new(id)));
        assert_eq!(resp.is_error(), too_large, "{resp:?}");
    }

    drop(client_in);
    tokio::time::timeout(Duration::from_secs(5), server).await???;
    Ok(())
}

#[tokio::test]
async fn websocket_closes_on_an_oversized_fragmented_message() -> TestResult {
    use tokio_tungstenite::tungstenite::protocol::frame::Frame;
    use tokio_tungstenite::tungstenite::protocol::frame::coding::{Data, OpCode};

    let dir = tempdir()?;
    let runtime = Arc::new(server_runtime(
        dir.path(),
        Arc::new(MockProvider::new(Vec::new())),
    )?);
    let (addr, token, server) = WsServer::bind("127.0.0.1:0", runtime).await?;
    let (mut ws, _) =
        tokio_tungstenite::connect_async(format!("ws://{addr}/ws?token={token}")).await?;

    // Each frame is within the frame limit; only the assembled message is too large.
    let half = vec![b'x'; 9 * 1024 * 1024];
    for (opcode, is_final) in [(Data::Text, false), (Data::Continue, true)] {
        let frame = Frame::message(half.clone(), OpCode::Data(opcode), is_final);
        // The server may hang up before the client has finished writing.
        let _ = ws.send(WsMessage::Frame(frame)).await;
    }

    let reply = tokio::time::timeout(Duration::from_secs(30), ws.next()).await?;
    assert!(
        !matches!(reply, Some(Ok(WsMessage::Text(_)))),
        "oversized message was accepted: {reply:?}"
    );
    server.abort();
    Ok(())
}

#[tokio::test]
async fn websocket_refuses_requests_beyond_the_in_flight_limit() -> TestResult {
    let dir = tempdir()?;
    let runtime = Arc::new(server_runtime(dir.path(), Arc::new(StalledProvider))?);
    let (addr, token, server) = WsServer::bind("127.0.0.1:0", runtime).await?;
    let (mut ws, _) =
        tokio_tungstenite::connect_async(format!("ws://{addr}/ws?token={token}")).await?;

    let mut requests = Vec::new();
    for index in 0..=64 {
        requests.push(JsonRpcRequest::new(
            RequestId::new(index.to_string()),
            names::PROMPT_ENHANCE,
            Some(json!({ "prompt": "tidy this up" })),
        ));
    }
    requests.push(JsonRpcRequest::typed(
        RequestId::new("approve"),
        names::APPROVAL_RESPOND,
        &ApprovalRespondParams {
            approval_id: ApprovalId::new_v4(),
            decision: ApprovalDecision::ApproveOnce,
        },
    )?);
    for req in requests {
        ws.send(WsMessage::Text(
            serde_json::to_string(&RpcMessage::Request(req))?.into(),
        ))
        .await?;
    }

    for (id, refused) in [("64", true), ("approve", false)] {
        let reply = tokio::time::timeout(Duration::from_secs(10), ws.next()).await?;
        let Some(Ok(WsMessage::Text(text))) = reply else {
            return Err(format!("expected a text reply, got {reply:?}").into());
        };
        let RpcMessage::Response(resp) = serde_json::from_str(text.as_str())? else {
            return Err("expected a response".into());
        };
        assert_eq!(resp.id, Some(RequestId::new(id)));
        assert_eq!(resp.is_error(), refused, "{resp:?}");
    }
    server.abort();
    Ok(())
}
