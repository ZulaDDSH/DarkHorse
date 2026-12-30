#![forbid(unsafe_code)]

use std::collections::{BTreeMap, HashSet};
use std::io::Cursor;
use std::str::FromStr;

use agent_protocol::methods::names;
use agent_protocol::{
    ApprovalDecision, ApprovalId, ApprovalKind, ApprovalRequest, ApprovalRespondParams,
    ApprovalRespondResult, AuthMode, CommitmentAction, CommitmentStatus, ConnectorStatus,
    ConnectorStatusParams, ConnectorStatusResult, FrameStatus, GraphSnapshot, HarnessEvent,
    InterruptedToolInfo, ItemId, JSONRPC_VERSION, JsonRpcError, JsonRpcNotification,
    JsonRpcRequest, JsonRpcResponse, McpListParams, McpListResult, McpServerConfig,
    McpToggleParams, McpToggleResult, McpTransport, MemoryAskParams, MemoryAskResult,
    MemoryCitation, MemoryCommitmentsListParams, MemoryCommitmentsListResult,
    MemoryCommitmentsUpdateParams, MemoryDeleteParams, MemoryDeleteResult, MemoryEntry,
    MemoryGraphParams, MemoryGraphResult, MemoryKind, MemoryListParams, MemoryListResult,
    MemoryOrganizeParams, MemoryOrganizeResult, MemoryPinParams, MemoryPinResult, MemorySaveParams,
    MemorySaveResult, MemoryScope, MemorySearchHit, MemorySearchParams, MemorySearchResult,
    MemoryVoiceIngestParams, ProjectId, ProtocolError, ProviderKind, RequestId, RpcMessage,
    SessionId, SessionRecoverySummary, StdioCodec, SubAgentId, SwarmRunParams, SwarmRunResult,
    ThreadCreateParams, ThreadCreateResult, ThreadForkParams, ThreadForkResult, ThreadId,
    ThreadInfo, ThreadListParams, ThreadListResult, ThreadRecoveryState, ThreadRecoverySummary,
    ThreadResumeParams, ThreadResumeResult, ThreadRole, ThreadSetModelParams, ThreadSetModelResult,
    ThreadSummary, ToolOutputEnvelope, TurnCancelParams, TurnCancelResult, TurnId, TurnStartParams,
    TurnStartResult, error_codes,
};
use chrono::Utc;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::json;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn round_trip<T>(value: &T) -> Result<T, Box<dyn std::error::Error>>
where
    T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug,
{
    let json = serde_json::to_string(value)?;
    let decoded: T = serde_json::from_str(&json)?;
    assert_eq!(&decoded, value);
    Ok(decoded)
}

#[test]
fn newtype_ids_round_trip_and_validate() -> TestResult {
    let thread_id = ThreadId::new_v4();
    let turn_id = TurnId::new_v4();
    let item_id = ItemId::new_v4();
    let request_id = RequestId::new_v4();
    let approval_id = ApprovalId::new_v4();
    let sub_agent_id = SubAgentId::new_v4();

    assert_eq!(ThreadId::from_str(thread_id.as_str())?, thread_id);
    assert_eq!(TurnId::from_str(turn_id.as_str())?, turn_id);
    assert_eq!(ItemId::from_str(item_id.as_str())?, item_id);
    assert_eq!(RequestId::from_str(request_id.as_str())?, request_id);
    assert_eq!(ApprovalId::from_str(approval_id.as_str())?, approval_id);
    assert_eq!(SubAgentId::from_str(sub_agent_id.as_str())?, sub_agent_id);

    round_trip(&thread_id)?;
    round_trip(&turn_id)?;
    round_trip(&item_id)?;
    round_trip(&request_id)?;
    round_trip(&approval_id)?;
    round_trip(&sub_agent_id)?;

    let mut set = HashSet::new();
    set.insert(thread_id.clone());
    assert!(set.contains(&thread_id));
    assert_eq!(format!("{thread_id}"), thread_id.as_str());

    assert!(matches!(
        ThreadId::from_str(""),
        Err(ProtocolError::EmptyId { kind: "ThreadId" })
    ));
    assert!(matches!(
        RequestId::from_str("   "),
        Err(ProtocolError::EmptyId { kind: "RequestId" })
    ));

    Ok(())
}

#[test]
fn jsonrpc_messages_round_trip() -> TestResult {
    let req_id = RequestId::new("req-1");
    let request = JsonRpcRequest::new(
        req_id.clone(),
        names::THREAD_CREATE,
        Some(json!({ "title": "Bootstrap" })),
    );
    request.validate()?;
    round_trip(&RpcMessage::Request(request))?;

    let ok_resp = JsonRpcResponse::ok(req_id.clone(), json!({ "ok": true }));
    assert!(!ok_resp.is_error());
    round_trip(&RpcMessage::Response(ok_resp))?;

    let null_resp = JsonRpcResponse::ok(req_id.clone(), serde_json::Value::Null);
    let encoded = serde_json::to_string(&null_resp)?;
    assert!(encoded.contains("\"result\":null"));
    let decoded: JsonRpcResponse = serde_json::from_str(&encoded)?;
    assert_eq!(decoded, null_resp);

    let err_resp = JsonRpcResponse::err(
        Some(req_id),
        JsonRpcError::with_data(
            error_codes::INVALID_PARAMS,
            "bad params",
            json!({ "field": "title" }),
        ),
    );
    assert!(err_resp.is_error());
    round_trip(&RpcMessage::Response(err_resp))?;

    let notif = JsonRpcNotification::new(names::HARNESS_EVENT, Some(json!({ "type": "ping" })));
    round_trip(&RpcMessage::Notification(notif))?;

    Ok(())
}

#[test]
fn jsonrpc_rejects_malformed_messages() {
    let bad_cases = [
        "42",
        r#"{"id":"1","method":"thread/list"}"#,
        r#"{"jsonrpc":"1.0","id":"1","method":"thread/list"}"#,
        r#"{"jsonrpc":"2.0"}"#,
        r#"{"jsonrpc":"2.0","id":"1","result":{},"error":{"code":-1,"message":"both"}}"#,
        r#"{"jsonrpc":"2.0","id":"1","method":"x","result":{}}"#,
    ];

    for raw in bad_cases {
        let parsed: Result<RpcMessage, _> = serde_json::from_str(raw);
        assert!(parsed.is_err(), "expected failure for payload: {raw}");
    }

    let bad_version = JsonRpcRequest {
        jsonrpc: "1.0".to_owned(),
        id: RequestId::new("1"),
        method: "test".to_owned(),
        params: None,
    };
    assert!(matches!(
        bad_version.validate(),
        Err(ProtocolError::InvalidJsonRpcVersion { .. })
    ));
    assert_eq!(JSONRPC_VERSION, "2.0");
}

#[test]
fn jsonrpc_accepts_numeric_ids_and_echoes_them_as_numbers() -> TestResult {
    let raw = r#"{"jsonrpc":"2.0","id":7,"method":"roots/list"}"#;
    let parsed: RpcMessage = serde_json::from_str(raw)?;
    let RpcMessage::Request(request) = parsed else {
        return Err("expected a request".into());
    };
    assert_eq!(request.id.as_str(), "7");
    assert_eq!(request.id, RequestId::new("7"));

    let reply = JsonRpcResponse::ok(request.id, json!({}));
    let encoded = serde_json::to_value(&reply)?;
    assert_eq!(encoded["id"], json!(7));

    let response: RpcMessage = serde_json::from_str(r#"{"jsonrpc":"2.0","id":-3,"result":null}"#)?;
    assert!(matches!(
        response,
        RpcMessage::Response(JsonRpcResponse { id: Some(ref id), .. }) if id.as_str() == "-3"
    ));

    let string_id = serde_json::to_value(RequestId::new("7"))?;
    assert_eq!(string_id, json!("7"));
    assert!(serde_json::from_str::<RequestId>("true").is_err());
    Ok(())
}

#[test]
fn harness_events_all_variants_round_trip() -> TestResult {
    let now = Utc::now();
    let thread_id = ThreadId::new_v4();
    let turn_id = TurnId::new_v4();
    let item_id = ItemId::new_v4();
    let approval_id = ApprovalId::new_v4();
    let sub_agent_id = SubAgentId::new_v4();

    let envelope =
        ToolOutputEnvelope::from_output(Some(0), 42, "line 1\nline 2\n".to_owned(), String::new());
    assert_eq!(envelope.total_lines, 2);
    assert_eq!(envelope.total_bytes, "line 1\nline 2\n".len());
    assert!(!envelope.truncated);

    let events = vec![
        HarnessEvent::ThreadCreated {
            thread_id: thread_id.clone(),
            title: Some("First thread".to_owned()),
            created_at: now,
        },
        HarnessEvent::TurnStarted {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            started_at: now,
        },
        HarnessEvent::TextDelta {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            item_id: item_id.clone(),
            delta: "Hello, world!".to_owned(),
        },
        HarnessEvent::ToolCallStarted {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            item_id: item_id.clone(),
            tool_name: "shell".to_owned(),
            arguments: json!({ "cmd": "cargo test" }),
        },
        HarnessEvent::ToolCallCompleted {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            item_id,
            tool_name: "shell".to_owned(),
            output: envelope,
            is_error: false,
        },
        HarnessEvent::ApprovalRequested {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            request: ApprovalRequest {
                id: approval_id.clone(),
                kind: ApprovalKind::ShellCommand,
                summary: "Run cargo test".to_owned(),
                details: json!({ "command": "cargo test" }),
                created_at: now,
            },
        },
        HarnessEvent::ApprovalResolved {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            approval_id,
            decision: ApprovalDecision::Deny {
                reason: Some("not now".to_owned()),
            },
        },
        HarnessEvent::ContextCompacted {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            before_tokens: 120_000,
            after_tokens: 35_000,
            summary: Some("Summarized earlier tool outputs".to_owned()),
        },
        HarnessEvent::SwarmProgress {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            sub_agent_id,
            role: "verifier".to_owned(),
            status: "running".to_owned(),
            message: Some("Running clippy".to_owned()),
        },
        HarnessEvent::TurnCompleted {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            completed_at: now,
        },
        HarnessEvent::TurnFailed {
            thread_id,
            turn_id,
            error: "provider timeout".to_owned(),
            failed_at: now,
        },
    ];

    for event in &events {
        round_trip(event)?;
    }

    Ok(())
}

#[test]
#[allow(clippy::too_many_lines)]
fn approval_and_connector_types_round_trip() -> TestResult {
    for kind in [
        ApprovalKind::FileWrite,
        ApprovalKind::ShellCommand,
        ApprovalKind::NetworkAccess,
        ApprovalKind::McpTool,
    ] {
        round_trip(&kind)?;
    }

    for decision in [
        ApprovalDecision::ApproveOnce,
        ApprovalDecision::ApproveForSession,
        ApprovalDecision::Deny { reason: None },
        ApprovalDecision::Deny {
            reason: Some("policy violation".to_owned()),
        },
    ] {
        round_trip(&decision)?;
    }

    let connectors = vec![
        ConnectorStatus {
            provider: ProviderKind::Anthropic,
            auth_mode: AuthMode::OAuth,
            connected: true,
            account_label: Some("personal".to_owned()),
            model: Some("claude-sonnet-4-6".to_owned()),
            error: None,
            accounts: Vec::new(),
            active_account_id: None,
            usage: None,
            available_models: vec!["claude-sonnet-4-6".to_owned()],
            cli_package: None,
        },
        ConnectorStatus {
            provider: ProviderKind::OpenAi,
            auth_mode: AuthMode::ApiKey,
            connected: true,
            account_label: None,
            model: Some("gpt-5".to_owned()),
            error: None,
            accounts: Vec::new(),
            active_account_id: None,
            usage: None,
            available_models: vec!["claude-sonnet-4-6".to_owned()],
            cli_package: None,
        },
        ConnectorStatus {
            provider: ProviderKind::OpenAiCompatible,
            auth_mode: AuthMode::ApiKey,
            connected: false,
            account_label: None,
            model: None,
            error: Some("missing base url".to_owned()),
            accounts: Vec::new(),
            active_account_id: None,
            usage: None,
            available_models: vec!["claude-sonnet-4-6".to_owned()],
            cli_package: None,
        },
        ConnectorStatus {
            provider: ProviderKind::Custom("local-ollama".to_owned()),
            auth_mode: AuthMode::Cli,
            connected: true,
            account_label: None,
            model: Some("qwen2.5-coder".to_owned()),
            error: None,
            accounts: Vec::new(),
            active_account_id: None,
            usage: None,
            available_models: vec!["claude-sonnet-4-6".to_owned()],
            cli_package: None,
        },
    ];
    for status in &connectors {
        round_trip(status)?;
    }

    let mut env = BTreeMap::new();
    env.insert("RUST_LOG".to_owned(), "info".to_owned());
    let stdio_mcp = McpServerConfig {
        name: "filesystem".to_owned(),
        enabled: true,
        transport: McpTransport::Stdio {
            command: "npx".to_owned(),
            args: vec![
                "-y".to_owned(),
                "@modelcontextprotocol/server-fs".to_owned(),
            ],
            env,
        },
    };
    round_trip(&stdio_mcp)?;

    let mut headers = BTreeMap::new();
    headers.insert("Authorization".to_owned(), "Bearer redacted".to_owned());
    let http_mcp = McpServerConfig {
        name: "linear".to_owned(),
        enabled: false,
        transport: McpTransport::StreamableHttp {
            url: "https://mcp.example.com/stream".to_owned(),
            headers,
        },
    };
    round_trip(&http_mcp)?;

    Ok(())
}

#[test]
#[allow(clippy::too_many_lines)]
fn rpc_method_payloads_round_trip() -> TestResult {
    let now = Utc::now();
    let thread_id = ThreadId::new_v4();
    let turn_id = TurnId::new_v4();
    let summary = ThreadSummary {
        thread_id: thread_id.clone(),
        title: Some("DarkHorse".to_owned()),
        workspace_dir: Some("/workspace/demo-app".to_owned()),
        created_at: now,
        updated_at: now,
        turn_count: 1,
    };

    let req = JsonRpcRequest::typed(
        RequestId::new("1"),
        names::THREAD_CREATE,
        &ThreadCreateParams {
            title: Some("DarkHorse".to_owned()),
            workspace_dir: Some("/workspace/demo-app".to_owned()),
            model: None,
            session_id: None,
        },
    )?;
    assert_eq!(req.method, "thread/create");
    round_trip(&req)?;

    let resp = JsonRpcResponse::ok_typed(
        RequestId::new("1"),
        &ThreadCreateResult {
            thread: summary.clone(),
        },
    )?;
    round_trip(&resp)?;

    round_trip(&ThreadListParams {
        limit: Some(25),
        cursor: None,
    })?;
    round_trip(&ThreadListResult {
        threads: vec![summary.clone()],
        next_cursor: None,
    })?;
    round_trip(&ThreadResumeParams {
        thread_id: thread_id.clone(),
    })?;
    round_trip(&ThreadResumeResult { thread: summary })?;
    round_trip(&TurnStartParams {
        thread_id: thread_id.clone(),
        input: "Implement workspace".to_owned(),
        model: None,
        compact_at_tokens: Some(120_000),
        access_mode: Some(agent_protocol::AccessMode::FullAccess),
        reasoning_effort: Some("ultracode".to_owned()),
        team_mode: Some(true),
        available_models: Some(vec![
            "claude-opus-4-6".to_owned(),
            "claude-haiku-4-5".to_owned(),
        ]),
        context_window: Some(32_768),
    })?;
    round_trip(&agent_protocol::PolicySetAccessModeParams {
        mode: agent_protocol::AccessMode::ReadOnly,
    })?;
    round_trip(&agent_protocol::PolicySetAccessModeResult {
        mode: agent_protocol::AccessMode::FullAccess,
    })?;
    round_trip(&TurnStartResult {
        thread_id: thread_id.clone(),
        turn_id: turn_id.clone(),
    })?;
    round_trip(&TurnCancelParams {
        thread_id: thread_id.clone(),
        turn_id: turn_id.clone(),
    })?;
    round_trip(&TurnCancelResult { cancelled: true })?;
    round_trip(&ApprovalRespondParams {
        approval_id: ApprovalId::new_v4(),
        decision: ApprovalDecision::ApproveOnce,
    })?;
    round_trip(&ApprovalRespondResult { accepted: true })?;
    round_trip(&ConnectorStatusParams {
        provider: Some(ProviderKind::OpenAi),
    })?;
    round_trip(&ConnectorStatusResult {
        connectors: Vec::new(),
    })?;
    round_trip(&McpListParams {
        include_disabled: true,
    })?;
    round_trip(&McpListResult {
        servers: Vec::new(),
    })?;
    round_trip(&McpToggleParams {
        name: "github".to_owned(),
        enabled: true,
    })?;
    round_trip(&McpToggleResult {
        server: McpServerConfig {
            name: "github".to_owned(),
            enabled: true,
            transport: McpTransport::StreamableHttp {
                url: "https://mcp.github.example/v1".to_owned(),
                headers: BTreeMap::new(),
            },
        },
    })?;
    round_trip(&SwarmRunParams {
        thread_id: thread_id.clone(),
        objective: "Audit crate".to_owned(),
        max_agents: Some(3),
        model: Some("claude-sonnet-4-6".to_owned()),
    })?;
    round_trip(&SwarmRunResult {
        thread_id,
        turn_id,
        sub_agents: vec![SubAgentId::new_v4()],
    })?;

    Ok(())
}

#[test]
fn stdio_codec_sync_framing_and_bounds() -> TestResult {
    let codec = StdioCodec::new(256);
    let msg1 = RpcMessage::Request(JsonRpcRequest::new(
        RequestId::new("r1"),
        names::THREAD_LIST,
        Some(json!({})),
    ));
    let msg2 = RpcMessage::Notification(JsonRpcNotification::new(
        names::HARNESS_EVENT,
        Some(json!({ "ok": true })),
    ));

    let mut wire = Vec::new();
    codec.write_message(&mut wire, &msg1)?;
    codec.write_message(&mut wire, &msg2)?;

    let mut cursor = Cursor::new(wire);
    let decoded1: Option<RpcMessage> = codec.read_message(&mut cursor)?;
    let decoded2: Option<RpcMessage> = codec.read_message(&mut cursor)?;
    let eof: Option<RpcMessage> = codec.read_message(&mut cursor)?;

    assert_eq!(decoded1, Some(msg1));
    assert_eq!(decoded2, Some(msg2));
    assert_eq!(eof, None);

    let crlf = "{\"jsonrpc\":\"2.0\",\"method\":\"ping\"}\r\n";
    let decoded_crlf: RpcMessage = codec.decode_line(crlf)?;
    assert!(matches!(decoded_crlf, RpcMessage::Notification(_)));

    let empty_err: Result<RpcMessage, ProtocolError> = codec.decode_line("   \n");
    assert!(matches!(empty_err, Err(ProtocolError::EmptyFrame)));

    let tiny = StdioCodec::new(16);
    let big_msg = RpcMessage::Notification(JsonRpcNotification::new("very/long/method/name", None));
    assert!(matches!(
        tiny.encode_line(&big_msg),
        Err(ProtocolError::LineTooLong { max_bytes: 16, .. })
    ));

    let oversized_terminated = format!("{}\n", "x".repeat(32));
    let mut oversized_cursor = Cursor::new(oversized_terminated.as_bytes());
    let read_err: Result<Option<RpcMessage>, ProtocolError> =
        tiny.read_message(&mut oversized_cursor);
    assert!(matches!(
        read_err,
        Err(ProtocolError::LineTooLong { max_bytes: 16, .. })
    ));

    let oversized_unterminated = "y".repeat(64);
    let mut unterminated_cursor = Cursor::new(oversized_unterminated.as_bytes());
    let read_err2: Result<Option<RpcMessage>, ProtocolError> =
        tiny.read_message(&mut unterminated_cursor);
    assert!(matches!(
        read_err2,
        Err(ProtocolError::LineTooLong { max_bytes: 16, .. })
    ));

    let mut bad_utf8 = Cursor::new(vec![0xff, 0xfe, b'\n']);
    let utf8_err: Result<Option<RpcMessage>, ProtocolError> = codec.read_message(&mut bad_utf8);
    assert!(matches!(utf8_err, Err(ProtocolError::InvalidUtf8(_))));

    Ok(())
}

#[test]
fn thread_fork_and_model_switch_contracts_and_backcompat() -> TestResult {
    assert_eq!(names::THREAD_FORK, "thread/fork");
    assert_eq!(names::THREAD_SET_MODEL, "thread/set_model");

    let now = Utc::now();
    let project_id = ProjectId::new_v4();
    let session_id = SessionId::new_v4();
    let parent_id = ThreadId::new_v4();

    // Legacy ThreadInfo JSON without fork/model fields must deserialize cleanly.
    let legacy_json = json!({
        "id": parent_id.as_str(),
        "project_id": project_id.as_str(),
        "session_id": session_id.as_str(),
        "role": "master",
        "title": "Legacy thread",
        "created_at": now,
        "updated_at": now,
        "turn_count": 3,
    });
    let legacy_decoded: ThreadInfo = serde_json::from_value(legacy_json)?;
    assert_eq!(legacy_decoded.parent_thread_id, None);
    assert_eq!(legacy_decoded.fork_from_frame_id, None);
    assert_eq!(legacy_decoded.active_model, None);
    assert_eq!(legacy_decoded.pending_model, None);

    let forked = ThreadInfo::new(project_id, session_id, ThreadRole::Master, "Forked thread")
        .with_fork(parent_id.clone(), Some("frame-42".to_owned()))
        .with_models(
            Some("claude-sonnet-4".to_owned()),
            Some("gpt-5.2".to_owned()),
        );
    round_trip(&forked)?;

    round_trip(&ThreadForkParams {
        thread_id: parent_id.clone(),
        fork_from_frame_id: Some("frame-42".to_owned()),
        title: Some("Forked thread".to_owned()),
    })?;
    round_trip(&ThreadForkResult {
        thread: forked.clone(),
        copied_frames: 12,
    })?;

    round_trip(&ThreadSetModelParams {
        thread_id: forked.id.clone(),
        model: "gpt-5.2".to_owned(),
    })?;
    round_trip(&ThreadSetModelResult {
        thread_id: forked.id.clone(),
        active_model: Some("claude-sonnet-4".to_owned()),
        pending_model: Some("gpt-5.2".to_owned()),
        applied_immediately: false,
    })?;

    let updated_event = HarnessEvent::ThreadUpdated {
        thread_id: forked.id,
        title: Some(forked.title),
        active_model: forked.active_model,
        pending_model: forked.pending_model,
        parent_thread_id: Some(parent_id),
        fork_from_frame_id: Some("frame-42".to_owned()),
        team_mode: Some(true),
        updated_at: now,
    };
    round_trip(&updated_event)?;

    Ok(())
}

#[test]
fn recovery_events_and_statuses_round_trip() -> TestResult {
    let now = Utc::now();
    let thread_id = ThreadId::new_v4();
    let turn_id = TurnId::new_v4();
    let item_id = ItemId::new_v4();
    let approval_id = ApprovalId::new_v4();

    let events = vec![
        HarnessEvent::TurnInterrupted {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            status: FrameStatus::Interrupted,
            reason: Some("daemon restart during stream".to_owned()),
            interrupted_at: now,
        },
        HarnessEvent::ToolInterruptedByRestart {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            item_id: item_id.clone(),
            tool_name: "shell".to_owned(),
            status: FrameStatus::InterruptedByRestart,
            reason: Some("in-flight mutating tool not re-executed".to_owned()),
            interrupted_at: now,
        },
        HarnessEvent::SessionRecovered {
            summary: SessionRecoverySummary {
                threads: vec![ThreadRecoverySummary {
                    thread_id,
                    state: ThreadRecoveryState::AwaitingApproval,
                    interrupted_turn_id: Some(turn_id),
                    auto_resumed: false,
                    rehydrated_approval_ids: vec![approval_id],
                    interrupted_tools: vec![InterruptedToolInfo {
                        item_id,
                        tool_name: "shell".to_owned(),
                        status: FrameStatus::InterruptedByRestart,
                        reason: Some("verify workspace before retry".to_owned()),
                    }],
                }],
                rehydrated_approvals: 1,
                auto_resumed_turns: 0,
                interrupted_tools: 1,
                recovered_at: now,
            },
        },
    ];

    for event in events {
        let encoded = serde_json::to_value(&event)?;
        assert!(encoded.get("type").is_some());
        let decoded: HarnessEvent = serde_json::from_value(encoded)?;
        assert_eq!(decoded, event);
    }

    Ok(())
}

#[test]
#[allow(clippy::too_many_lines)]
fn memory_types_and_rpc_contracts_round_trip() -> TestResult {
    assert_eq!(names::MEMORY_LIST, "memory/list");
    assert_eq!(names::MEMORY_SEARCH, "memory/search");
    assert_eq!(names::MEMORY_SAVE, "memory/save");
    assert_eq!(names::MEMORY_DELETE, "memory/delete");
    assert_eq!(names::MEMORY_PIN, "memory/pin");

    let project_id = ProjectId::new_v4();
    let entry = MemoryEntry::new(
        MemoryScope::Project,
        "Architecture note",
        "Keep agent-protocol zero-async.",
    )
    .with_tags(["protocol".to_owned()])
    .with_pinned(true);

    round_trip(&MemoryListParams {
        scope: Some(MemoryScope::Project),
        project_id: Some(project_id.clone()),
        tag: Some("protocol".to_owned()),
        pinned_only: true,
        limit: Some(25),
    })?;
    round_trip(&MemoryListResult {
        entries: vec![entry.clone()],
    })?;
    round_trip(&MemorySearchParams {
        query: "zero-async".to_owned(),
        scope: Some(MemoryScope::Global),
        project_id: None,
        limit: Some(10),
    })?;
    round_trip(&MemorySearchResult {
        hits: vec![MemorySearchHit {
            entry: entry.clone(),
            score: 0.95,
            snippet: "Keep agent-protocol zero-async.".to_owned(),
        }],
    })?;
    round_trip(&MemorySaveParams {
        id: Some(entry.id.clone()),
        scope: MemoryScope::Project,
        project_id: Some(project_id.clone()),
        title: entry.title.clone(),
        content: entry.content.clone(),
        tags: entry.tags.clone(),
        pinned: true,
        kind: MemoryKind::Decision,
        topic: Some("architecture".to_owned()),
        links: vec!["other-note".to_owned()],
        supersedes: None,
        source_thread_id: None,
    })?;
    round_trip(&MemorySaveResult {
        entry: entry.clone(),
    })?;
    round_trip(&MemoryDeleteParams {
        id: entry.id.clone(),
        scope: Some(MemoryScope::Project),
        project_id: Some(project_id.clone()),
    })?;
    round_trip(&MemoryDeleteResult { deleted: true })?;
    round_trip(&MemoryPinParams {
        id: entry.id.clone(),
        pinned: false,
        scope: Some(MemoryScope::Project),
        project_id: Some(project_id.clone()),
    })?;
    round_trip(&MemoryPinResult {
        entry: entry.clone(),
    })?;
    round_trip(&MemoryGraphParams {
        project_id: Some(project_id.clone()),
    })?;
    round_trip(&MemoryGraphResult {
        snapshot: GraphSnapshot::default(),
    })?;
    round_trip(&MemoryAskParams {
        question: "What did we decide?".to_owned(),
        project_id: Some(project_id.clone()),
        limit: Some(5),
    })?;
    round_trip(&MemoryAskResult {
        answer: "Keep protocol sync.".to_owned(),
        citations: vec![MemoryCitation {
            note_id: entry.id.clone(),
            title: entry.title.clone(),
            project_name: Some("DarkHorse".to_owned()),
            created_at: entry.created_at,
            excerpt: "Keep agent-protocol zero-async.".to_owned(),
        }],
    })?;
    round_trip(&MemoryOrganizeParams {
        apply: false,
        use_llm: false,
        undo_snapshot_id: None,
        project_id: None,
    })?;
    round_trip(&MemoryOrganizeResult::default())?;
    round_trip(&MemoryCommitmentsListParams {
        project_id: Some(project_id.clone()),
        status: Some(CommitmentStatus::Open),
        include_snoozed: false,
    })?;
    round_trip(&MemoryCommitmentsListResult::default())?;
    round_trip(&MemoryCommitmentsUpdateParams {
        id: "cmt-1".to_owned(),
        action: CommitmentAction::Snooze,
        snooze_days: Some(3),
        project_id: Some(project_id.clone()),
    })?;
    round_trip(&MemoryVoiceIngestParams {
        audio_path: Some("/tmp/note.wav".to_owned()),
        audio_base64: None,
        mime_type: Some("audio/wav".to_owned()),
        project_id: Some(project_id),
        title: None,
        source_thread_id: None,
    })?;

    Ok(())
}
