use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use agent_desktop::{
    DesktopApp, DesktopConfig, HARNESS_DISCONNECTED_CODE, HarnessConnectionState, HealthResponse,
    MAX_BOARD_MESSAGES, STUDIO_HTML, StudioSnapshot, StudioStore, TaskStatus, build_router,
};
use agent_protocol::methods::names;
use agent_protocol::{
    ApprovalDecision, ApprovalId, ApprovalKind, ApprovalRequest, ApprovalRespondParams,
    ApprovalRespondResult, HarnessEvent, ItemId, JsonRpcNotification, JsonRpcRequest,
    JsonRpcResponse, RequestId, RpcMessage, SubAgentId, ThreadCreateParams, ThreadCreateResult,
    ThreadId, ThreadSummary, ToolOutputEnvelope, TurnId, error_codes,
};
use axum::Router;
use axum::extract::ws::{Message as AxumWsMessage, WebSocket, WebSocketUpgrade};
use axum::response::IntoResponse;
use axum::routing::get;
use chrono::Utc;
use futures_util::{SinkExt, StreamExt};
use serde_json::json;
use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio_tungstenite::tungstenite::Message as ClientWsMessage;

async fn spawn_desktop(config: DesktopConfig) -> (SocketAddr, DesktopApp, watch::Sender<bool>) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind ephemeral port");
    let addr = listener.local_addr().expect("local addr");
    let app = DesktopApp::new(config);
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let router = build_router(app.clone());

    tokio::spawn(async move {
        let mut rx = shutdown_rx;
        let _ = axum::serve(listener, router)
            .with_graceful_shutdown(async move {
                let _ = rx.wait_for(|v| *v).await;
            })
            .await;
    });

    (addr, app, shutdown_tx)
}

#[tokio::test]
async fn http_endpoints_and_ui_integrity() {
    let config = DesktopConfig {
        host: "127.0.0.1".to_owned(),
        port: 0,
        harness_url: "ws://127.0.0.1:19999/ws".to_owned(),
        workspace: Some(PathBuf::from("e:/AI APP")),
        open_browser: false,
    };
    let (addr, _app, shutdown_tx) = spawn_desktop(config).await;
    let client = reqwest::Client::new();

    let html_resp = client
        .get(format!("http://{addr}/"))
        .send()
        .await
        .expect("GET /");
    assert_eq!(html_resp.status(), reqwest::StatusCode::OK);
    let body = html_resp.text().await.expect("html body");
    assert_eq!(body, STUDIO_HTML);
    assert!(body.contains("<!DOCTYPE html>"));
    assert!(body.contains("#0b0c10"));
    assert!(body.contains("data-tab=\"overview\""));
    assert!(body.contains("data-tab=\"board\""));
    assert!(body.contains("data-tab=\"members\""));
    assert!(body.contains("data-tab=\"graph\""));
    assert!(body.contains("data-tab=\"hierarchy\""));
    assert!(body.contains("id=\"hierarchyTree\""));
    assert!(body.contains("data-tab=\"chat\""));
    assert!(body.contains("data-tab=\"diffs\""));
    assert!(body.contains("data-tab=\"approvals\""));
    assert!(body.contains("data-tab=\"connectors\""));
    assert!(body.contains("approval/respond"));
    assert!(body.contains("mcp/toggle"));
    assert!(body.contains("swarm/run"));
    assert!(body.contains("<script>") && body.contains("</script>"));

    let health: HealthResponse = client
        .get(format!("http://{addr}/api/health"))
        .send()
        .await
        .expect("GET /api/health")
        .json()
        .await
        .expect("parse health json");
    assert_eq!(health.status, "ok");
    assert!(!health.harness_connected);
    assert_eq!(health.harness_status, HarnessConnectionState::Disconnected);
    assert_eq!(health.harness_url, "ws://127.0.0.1:19999/ws");
    assert_eq!(health.workspace.as_deref(), Some("e:/AI APP"));

    let snap: StudioSnapshot = client
        .get(format!("http://{addr}/api/snapshot"))
        .send()
        .await
        .expect("GET /api/snapshot")
        .json()
        .await
        .expect("parse snapshot json");
    assert!(!snap.harness_connected);
    assert_eq!(snap.connectors.len(), 4);
    assert_eq!(snap.threads.len(), 0);
    assert_eq!(snap.pending_approvals.len(), 0);

    let _ = shutdown_tx.send(true);
}

#[tokio::test]
async fn ws_disconnected_harness_returns_explicit_rpc_error() {
    let config = DesktopConfig {
        harness_url: "ws://127.0.0.1:19998/ws".to_owned(),
        ..DesktopConfig::default()
    };
    let (addr, _app, shutdown_tx) = spawn_desktop(config).await;

    let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/ws"))
        .await
        .expect("connect desktop ws");

    let first = ws
        .next()
        .await
        .expect("initial frame")
        .expect("ws ok")
        .into_text()
        .expect("text frame");
    let first_msg: RpcMessage = serde_json::from_str(&first).expect("valid json-rpc");
    match first_msg {
        RpcMessage::Notification(notif) => assert_eq!(notif.method, "desktop/snapshot"),
        other => panic!("expected desktop/snapshot notification, got {other:?}"),
    }

    let req = JsonRpcRequest::typed(
        RequestId::new("req-1"),
        names::THREAD_CREATE,
        &ThreadCreateParams {
            title: Some("Test".to_owned()),
            workspace_dir: None,
            model: None,
        },
    )
    .expect("build request");
    ws.send(ClientWsMessage::Text(
        serde_json::to_string(&req).expect("serialize").into(),
    ))
    .await
    .expect("send req");

    let reply_text = ws
        .next()
        .await
        .expect("reply frame")
        .expect("ws ok")
        .into_text()
        .expect("text");
    let reply: JsonRpcResponse = serde_json::from_str(&reply_text).expect("parse response");
    assert_eq!(reply.id, Some(RequestId::new("req-1")));
    let err = reply.error.expect("expected error when disconnected");
    assert_eq!(err.code, HARNESS_DISCONNECTED_CODE);
    assert!(err.message.contains("disconnected"));

    ws.send(ClientWsMessage::Text("{not-json".into()))
        .await
        .expect("send invalid");
    let parse_err_text = ws
        .next()
        .await
        .expect("parse err frame")
        .expect("ws ok")
        .into_text()
        .expect("text");
    let parse_err: JsonRpcResponse =
        serde_json::from_str(&parse_err_text).expect("parse err response");
    assert_eq!(
        parse_err.error.expect("parse error").code,
        error_codes::PARSE_ERROR
    );

    let health_req = JsonRpcRequest::new(RequestId::new("req-h"), "desktop/health", None);
    ws.send(ClientWsMessage::Text(
        serde_json::to_string(&health_req)
            .expect("serialize")
            .into(),
    ))
    .await
    .expect("send health req");
    let health_reply_text = ws
        .next()
        .await
        .expect("health reply")
        .expect("ws ok")
        .into_text()
        .expect("text");
    let health_reply: JsonRpcResponse =
        serde_json::from_str(&health_reply_text).expect("parse health reply");
    assert!(!health_reply.is_error());
    assert_eq!(health_reply.id, Some(RequestId::new("req-h")));

    let _ = shutdown_tx.send(true);
}

async fn mock_harness_ws(ws: WebSocketUpgrade) -> impl IntoResponse {
    ws.on_upgrade(handle_mock_harness)
}

async fn handle_mock_harness(mut socket: WebSocket) {
    let swarm_event = HarnessEvent::SwarmProgress {
        thread_id: ThreadId::new("th-live"),
        turn_id: TurnId::new("turn-1"),
        sub_agent_id: SubAgentId::new("explorer-1"),
        role: "explorer".to_owned(),
        status: "running".to_owned(),
        message: Some("Scanning repository layout".to_owned()),
    };
    let notif = JsonRpcNotification::typed(names::HARNESS_EVENT, &swarm_event).expect("notif");
    let _ = socket
        .send(AxumWsMessage::Text(
            serde_json::to_string(&notif).expect("ser").into(),
        ))
        .await;

    while let Some(Ok(AxumWsMessage::Text(text))) = socket.next().await {
        let Ok(RpcMessage::Request(req)) = serde_json::from_str::<RpcMessage>(&text) else {
            continue;
        };
        let resp = match req.method.as_str() {
            names::THREAD_CREATE => {
                let now = Utc::now();
                let result = ThreadCreateResult {
                    thread: ThreadSummary {
                        thread_id: ThreadId::new("th-created"),
                        title: Some("Bridge Thread".to_owned()),
                        workspace_dir: None,
                        created_at: now,
                        updated_at: now,
                        turn_count: 0,
                    },
                };
                JsonRpcResponse::ok_typed(req.id, &result).expect("ok")
            }
            names::APPROVAL_RESPOND => {
                let result = ApprovalRespondResult { accepted: true };
                JsonRpcResponse::ok_typed(req.id, &result).expect("ok")
            }
            names::THREAD_LIST => JsonRpcResponse::ok(req.id, json!({ "threads": [] })),
            names::CONNECTOR_STATUS => JsonRpcResponse::ok(req.id, json!({ "connectors": [] })),
            names::MCP_LIST => JsonRpcResponse::ok(req.id, json!({ "servers": [] })),
            _ => JsonRpcResponse::ok(req.id, json!({ "ok": true })),
        };
        let _ = socket
            .send(AxumWsMessage::Text(
                serde_json::to_string(&resp).expect("ser").into(),
            ))
            .await;
    }
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn upstream_harness_bridge_relays_events_and_rpcs() {
    let harness_listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind mock harness");
    let harness_addr = harness_listener.local_addr().expect("harness addr");
    let harness_router = Router::new().route("/ws", get(mock_harness_ws));
    let (harness_shutdown_tx, mut harness_shutdown_rx) = watch::channel(false);
    tokio::spawn(async move {
        let _ = axum::serve(harness_listener, harness_router)
            .with_graceful_shutdown(async move {
                let _ = harness_shutdown_rx.wait_for(|v| *v).await;
            })
            .await;
    });

    let config = DesktopConfig {
        harness_url: format!("ws://{harness_addr}/ws"),
        ..DesktopConfig::default()
    };
    let (desktop_addr, app, desktop_shutdown_tx) = spawn_desktop(config).await;
    app.spawn_upstream_bridge(desktop_shutdown_tx.subscribe());

    let client = reqwest::Client::new();
    let mut connected = false;
    for _ in 0..30 {
        let health: HealthResponse = client
            .get(format!("http://{desktop_addr}/api/health"))
            .send()
            .await
            .expect("health")
            .json()
            .await
            .expect("json");
        if health.harness_connected {
            connected = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(connected, "desktop bridge should connect to mock harness");

    let snap: StudioSnapshot = client
        .get(format!("http://{desktop_addr}/api/snapshot"))
        .send()
        .await
        .expect("snapshot")
        .json()
        .await
        .expect("json");
    assert!(
        snap.tasks
            .iter()
            .any(|t| t.agent == "explorer-1" && t.status == TaskStatus::Running),
        "expected explorer-1 running task in snapshot"
    );

    let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://{desktop_addr}/ws"))
        .await
        .expect("connect desktop ws");
    let _ = ws.next().await; // consume initial desktop/snapshot

    let create_req = JsonRpcRequest::typed(
        RequestId::new("c-1"),
        names::THREAD_CREATE,
        &ThreadCreateParams::default(),
    )
    .expect("req");
    ws.send(ClientWsMessage::Text(
        serde_json::to_string(&create_req).expect("ser").into(),
    ))
    .await
    .expect("send");

    let mut got_create = false;
    for _ in 0..5 {
        let txt = ws
            .next()
            .await
            .expect("frame")
            .expect("ok")
            .into_text()
            .expect("txt");
        if let Ok(RpcMessage::Response(resp)) = serde_json::from_str::<RpcMessage>(&txt)
            && resp.id == Some(RequestId::new("c-1"))
        {
            assert!(!resp.is_error());
            let parsed: ThreadCreateResult =
                serde_json::from_value(resp.result.expect("result")).expect("parse");
            assert_eq!(parsed.thread.thread_id, ThreadId::new("th-created"));
            got_create = true;
            break;
        }
    }
    assert!(got_create, "expected thread/create response via bridge");

    let approve_req = JsonRpcRequest::typed(
        RequestId::new("a-1"),
        names::APPROVAL_RESPOND,
        &ApprovalRespondParams {
            approval_id: ApprovalId::new("appr-1"),
            decision: ApprovalDecision::ApproveOnce,
        },
    )
    .expect("req");
    ws.send(ClientWsMessage::Text(
        serde_json::to_string(&approve_req).expect("ser").into(),
    ))
    .await
    .expect("send");

    let mut got_approve = false;
    for _ in 0..5 {
        let txt = ws
            .next()
            .await
            .expect("frame")
            .expect("ok")
            .into_text()
            .expect("txt");
        if let Ok(RpcMessage::Response(resp)) = serde_json::from_str::<RpcMessage>(&txt)
            && resp.id == Some(RequestId::new("a-1"))
        {
            assert!(!resp.is_error());
            let parsed: ApprovalRespondResult =
                serde_json::from_value(resp.result.expect("result")).expect("parse");
            assert!(parsed.accepted);
            got_approve = true;
            break;
        }
    }
    assert!(got_approve, "expected approval/respond response via bridge");

    let _ = desktop_shutdown_tx.send(true);
    let _ = harness_shutdown_tx.send(true);
}

#[test]
fn studio_store_projects_lifecycle_events_and_bounds_board() {
    let mut store = StudioStore::new(&DesktopConfig::default());
    let tid = ThreadId::new("t-1");
    let turn = TurnId::new("turn-1");
    let item = ItemId::new("item-1");
    let tool_item = ItemId::new("tool-1");
    let appr_id = ApprovalId::new("appr-42");

    store.apply_harness_event(&HarnessEvent::ThreadCreated {
        thread_id: tid.clone(),
        title: Some("Build Studio".to_owned()),
        created_at: Utc::now(),
    });
    store.apply_harness_event(&HarnessEvent::TurnStarted {
        thread_id: tid.clone(),
        turn_id: turn.clone(),
        started_at: Utc::now(),
    });
    store.apply_harness_event(&HarnessEvent::TextDelta {
        thread_id: tid.clone(),
        turn_id: turn.clone(),
        item_id: item.clone(),
        delta: "Hello ".to_owned(),
    });
    store.apply_harness_event(&HarnessEvent::TextDelta {
        thread_id: tid.clone(),
        turn_id: turn.clone(),
        item_id: item,
        delta: "world!".to_owned(),
    });
    store.apply_harness_event(&HarnessEvent::ToolCallStarted {
        thread_id: tid.clone(),
        turn_id: turn.clone(),
        item_id: tool_item.clone(),
        tool_name: "apply_patch".to_owned(),
        arguments: json!({"file": "src/lib.rs"}),
    });
    store.apply_harness_event(&HarnessEvent::ToolCallCompleted {
        thread_id: tid.clone(),
        turn_id: turn.clone(),
        item_id: tool_item,
        tool_name: "apply_patch".to_owned(),
        output: ToolOutputEnvelope::from_output(
            Some(0),
            42,
            "+pub fn ok() {}".to_owned(),
            String::new(),
        ),
        is_error: false,
    });
    store.apply_harness_event(&HarnessEvent::ApprovalRequested {
        thread_id: tid.clone(),
        turn_id: turn.clone(),
        request: ApprovalRequest {
            id: appr_id.clone(),
            kind: ApprovalKind::ShellCommand,
            summary: "Run cargo test".to_owned(),
            details: json!({"cmd": "cargo test"}),
            created_at: Utc::now(),
        },
    });
    assert_eq!(store.pending_approvals.len(), 1);

    store.apply_harness_event(&HarnessEvent::ApprovalResolved {
        thread_id: tid.clone(),
        turn_id: turn.clone(),
        approval_id: appr_id,
        decision: ApprovalDecision::ApproveOnce,
    });
    assert_eq!(store.pending_approvals.len(), 0);

    store.apply_harness_event(&HarnessEvent::TurnCompleted {
        thread_id: tid,
        turn_id: turn,
        completed_at: Utc::now(),
    });

    let snap = store.snapshot();
    assert_eq!(snap.goal.title, "Build Studio");
    assert_eq!(snap.threads.len(), 1);
    assert_eq!(snap.diffs.len(), 1);
    assert_eq!(snap.threads[0].status_label, "Done");

    for i in 0..(MAX_BOARD_MESSAGES + 25) {
        store.push_board_message("verifier", "verifier", format!("msg {i}"));
    }
    assert_eq!(store.board_messages.len(), MAX_BOARD_MESSAGES);
}
