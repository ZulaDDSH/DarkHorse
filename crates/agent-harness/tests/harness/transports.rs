use std::collections::BTreeMap;
use std::fs;
use std::sync::Arc;
use std::time::Duration;

use agent_core::{ContextCompactor, JsonlSessionStore, MockProvider, StreamEvent, ToolRegistry};
use agent_harness::{
    ApprovalBroker, HarnessConfig, HarnessRuntime, PolicyEngine, SandboxPolicy, StdioServer,
    WsServer,
};
use agent_protocol::methods::names;
use agent_protocol::{
    HarnessEvent, JsonRpcRequest, McpServerConfig, McpTransport, RequestId, RpcMessage, StdioCodec,
    ThreadCreateParams, ThreadCreateResult, TurnStartParams, TurnStartResult,
};
use futures_util::{SinkExt as _, StreamExt as _};
use serde_json::json;
use tempfile::tempdir;
use tokio_tungstenite::tungstenite::Message as WsMessage;

use crate::common::TestResult;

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

    let (addr, _server_handle) = WsServer::bind("127.0.0.1:0", Arc::clone(&runtime)).await?;

    let health = reqwest::get(format!("http://{addr}/health")).await?;
    assert!(health.status().is_success());

    let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/ws")).await?;

    let create_req = JsonRpcRequest::typed(
        RequestId::new("1"),
        names::THREAD_CREATE,
        &ThreadCreateParams {
            title: Some("WS Thread".to_owned()),
            workspace_dir: None,
            model: None,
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
