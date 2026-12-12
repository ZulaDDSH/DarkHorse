#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agent_desktop::{
    DesktopApp, DesktopConfig, DesktopError, HarnessConnectionState, MAX_BOARD_MESSAGES,
    StudioSnapshot, StudioStore, TaskStatus, spawn_event_forwarder,
};
use agent_protocol::methods::names;
use agent_protocol::{
    ApprovalDecision, ApprovalId, ApprovalKind, ApprovalRequest, ApprovalRespondParams,
    ApprovalRespondResult, HarnessEvent, JsonRpcNotification, JsonRpcRequest, JsonRpcResponse,
    RequestId, RpcMessage, SubAgentId, ThreadCreateParams, ThreadCreateResult, ThreadId,
    ThreadSummary, ToolOutputEnvelope, TurnId,
};
use chrono::Utc;
use futures_util::{SinkExt, StreamExt};
use serde::Serialize;
use serde_json::json;
use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio_tungstenite::tungstenite::Message as WsMessage;

fn request<P: Serialize>(id: &str, method: &str, params: &P) -> JsonRpcRequest {
    JsonRpcRequest::typed(RequestId::new(id), method, params).expect("typed request")
}

async fn spawn_mock_harness() -> (String, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind mock harness");
    let addr = listener.local_addr().expect("mock harness addr");
    let handle = tokio::spawn(async move {
        let Ok((stream, _)) = listener.accept().await else {
            return;
        };
        let Ok(mut socket) = tokio_tungstenite::accept_async(stream).await else {
            return;
        };

        let event = HarnessEvent::SwarmProgress {
            thread_id: ThreadId::new("th-live"),
            turn_id: TurnId::new("turn-1"),
            sub_agent_id: SubAgentId::new("explorer-1"),
            role: "explorer".to_owned(),
            status: "running".to_owned(),
            message: Some("Scanning repository layout".to_owned()),
        };
        let notif = JsonRpcNotification::typed(names::HARNESS_EVENT, &event).expect("notif");
        let _ = socket
            .send(WsMessage::Text(
                serde_json::to_string(&notif).expect("event json").into(),
            ))
            .await;

        while let Some(Ok(WsMessage::Text(text))) = socket.next().await {
            let Ok(RpcMessage::Request(req)) = serde_json::from_str::<RpcMessage>(&text) else {
                continue;
            };
            let response = match req.method.as_str() {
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
                    JsonRpcResponse::ok_typed(req.id, &result).expect("thread json")
                }
                names::APPROVAL_RESPOND => {
                    JsonRpcResponse::ok_typed(req.id, &ApprovalRespondResult { accepted: true })
                        .expect("approval json")
                }
                names::THREAD_LIST => JsonRpcResponse::ok(req.id, json!({ "threads": [] })),
                names::CONNECTOR_STATUS => JsonRpcResponse::ok(req.id, json!({ "connectors": [] })),
                names::MCP_LIST => JsonRpcResponse::ok(req.id, json!({ "servers": [] })),
                names::HIERARCHY_SNAPSHOT => JsonRpcResponse::ok(req.id, json!({ "projects": [] })),
                _ => JsonRpcResponse::ok(req.id, json!({ "ok": true })),
            };
            let payload = serde_json::to_string(&response).expect("response json");
            if socket.send(WsMessage::Text(payload.into())).await.is_err() {
                return;
            }
        }
    });
    (format!("ws://{addr}/ws"), handle)
}

async fn wait_for_connection(desktop: &DesktopApp) {
    let started = Instant::now();
    loop {
        if desktop.health().await.harness_connected {
            return;
        }
        assert!(
            started.elapsed() <= Duration::from_secs(10),
            "desktop bridge never connected: {:?}",
            desktop.health().await.last_error
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

#[tokio::test]
async fn disconnected_harness_surfaces_an_explicit_error() {
    let desktop = DesktopApp::new(DesktopConfig {
        harness_url: "ws://127.0.0.1:19998/ws".to_owned(),
        ..DesktopConfig::default()
    });

    let err = desktop
        .forward_request(request(
            "req-1",
            names::THREAD_CREATE,
            &ThreadCreateParams::default(),
        ))
        .await
        .expect_err("disconnected harness must be an explicit error");
    assert!(matches!(err, DesktopError::HarnessDisconnected { .. }));
    assert!(err.to_string().contains("disconnected"));

    let health = desktop.health().await;
    assert_eq!(health.status, "ok");
    assert!(!health.harness_connected);
    assert_eq!(health.harness_status, HarnessConnectionState::Disconnected);
    assert_eq!(health.harness_url, "ws://127.0.0.1:19998/ws");

    let snapshot = desktop.snapshot().await;
    assert_eq!(snapshot.connectors.len(), 4);
}

#[tokio::test]
async fn bridge_relays_harness_events_and_typed_rpcs() {
    let (harness_url, harness_handle) = spawn_mock_harness().await;
    let desktop = DesktopApp::new(DesktopConfig {
        harness_url,
        workspace: Some(PathBuf::from("e:/AI APP")),
        ..DesktopConfig::default()
    });
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    desktop.spawn_upstream_bridge(shutdown_rx);
    wait_for_connection(&desktop).await;

    let snapshot = desktop.snapshot().await;
    assert_eq!(snapshot.workspace.as_deref(), Some("e:/AI APP"));
    assert!(
        snapshot
            .tasks
            .iter()
            .any(|task| task.agent == "explorer-1" && task.status == TaskStatus::Running),
        "expected explorer-1 running task in snapshot: {snapshot:?}"
    );

    let created = desktop
        .forward_request(request(
            "c-1",
            names::THREAD_CREATE,
            &ThreadCreateParams::default(),
        ))
        .await
        .expect("thread/create");
    assert!(!created.is_error());
    let created: ThreadCreateResult =
        serde_json::from_value(created.result.expect("thread result")).expect("thread json");
    assert_eq!(created.thread.thread_id, ThreadId::new("th-created"));
    assert!(
        desktop
            .snapshot()
            .await
            .threads
            .iter()
            .any(|view| view.summary.thread_id == ThreadId::new("th-created")),
        "bridge store must merge harness thread/create results"
    );

    let approved = desktop
        .forward_request(request(
            "a-1",
            names::APPROVAL_RESPOND,
            &ApprovalRespondParams {
                approval_id: ApprovalId::new("appr-1"),
                decision: ApprovalDecision::ApproveOnce,
            },
        ))
        .await
        .expect("approval/respond");
    let approved: ApprovalRespondResult =
        serde_json::from_value(approved.result.expect("approval result")).expect("approval json");
    assert!(approved.accepted);

    let _ = shutdown_tx.send(true);
    harness_handle.abort();
}

#[tokio::test]
async fn event_forwarder_pushes_snapshots_without_a_display_server() {
    let (harness_url, harness_handle) = spawn_mock_harness().await;
    let desktop = DesktopApp::new(DesktopConfig {
        harness_url,
        ..DesktopConfig::default()
    });
    let latest = Arc::new(tokio::sync::RwLock::new(desktop.snapshot().await));
    let latest_writer = Arc::clone(&latest);
    let forwarder = spawn_event_forwarder(desktop.clone(), move |snapshot| {
        if let Ok(mut guard) = latest_writer.try_write() {
            *guard = snapshot;
        }
    });

    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    desktop.spawn_upstream_bridge(shutdown_rx);

    let started = Instant::now();
    loop {
        let snapshot = latest.read().await.clone();
        if snapshot.tasks.iter().any(|task| task.agent == "explorer-1") {
            break;
        }
        assert!(
            started.elapsed() <= Duration::from_secs(10),
            "event forwarder never received harness events: {snapshot:?}"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    forwarder.abort();
    let _ = shutdown_tx.send(true);
    harness_handle.abort();
}

#[test]
fn studio_store_projects_lifecycle_events_and_bounds_board() {
    let mut store = StudioStore::new(&DesktopConfig::default());
    let tid = ThreadId::new("t-1");
    let turn = TurnId::new("turn-1");
    let item = agent_protocol::ItemId::new("item-1");
    let tool_item = agent_protocol::ItemId::new("tool-1");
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
    assert_eq!(store.snapshot().pending_approvals.len(), 1);

    store.apply_harness_event(&HarnessEvent::ApprovalResolved {
        thread_id: tid.clone(),
        turn_id: turn.clone(),
        approval_id: appr_id,
        decision: ApprovalDecision::ApproveOnce,
    });
    assert_eq!(store.snapshot().pending_approvals.len(), 0);

    store.apply_harness_event(&HarnessEvent::TurnCompleted {
        thread_id: tid.clone(),
        turn_id: turn,
        completed_at: Utc::now(),
    });

    let snapshot: StudioSnapshot = store.snapshot();
    assert_eq!(snapshot.goal.title, "Build Studio");
    assert_eq!(snapshot.threads.len(), 1);
    assert_eq!(snapshot.diffs.len(), 1);
    assert_eq!(snapshot.threads[0].status_label, "Done");
    assert!(snapshot.threads[0].items.iter().any(|item| matches!(
        item,
        agent_desktop::ThreadItem::AssistantText { text, .. } if text == "Hello world!"
    )));

    for i in 0..(MAX_BOARD_MESSAGES + 25) {
        store.push_board_message("verifier", "verifier", format!("msg {i}"));
    }
    assert_eq!(store.snapshot().board_messages.len(), MAX_BOARD_MESSAGES);
}
