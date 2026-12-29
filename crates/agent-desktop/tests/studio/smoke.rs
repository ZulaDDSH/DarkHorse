use std::time::{Duration, Instant};

use agent_desktop::{DesktopApp, DesktopConfig, HarnessConnectionState, StudioSnapshot};
use agent_protocol::methods::names;
use agent_protocol::{
    ConnectorOAuthStartParams, ConnectorOAuthStartResult, ControlStatusParams, ControlStatusResult,
    HierarchySnapshotParams, JsonRpcRequest, ProjectCreateParams, ProjectCreateResult,
    ProviderKind, RequestId, SessionCreateParams, SessionCreateResult, ThreadCreateParams,
    ThreadCreateResult,
};
use serde::Serialize;
use serde_json::json;
use tempfile::TempDir;

fn request<P: Serialize>(id: &str, method: &str, params: &P) -> JsonRpcRequest {
    JsonRpcRequest::typed(RequestId::new(id), method, params).expect("typed request")
}

fn result_value(response: agent_protocol::JsonRpcResponse, method: &str) -> serde_json::Value {
    assert!(
        !response.is_error(),
        "{method} failed: {:?}",
        response.error
    );
    response.result.expect("result payload")
}

async fn wait_for_upstream(desktop: &DesktopApp) {
    let started = Instant::now();
    loop {
        let probe = desktop
            .forward_request(request(
                "smoke-probe",
                names::HIERARCHY_SNAPSHOT,
                &HierarchySnapshotParams::default(),
            ))
            .await;
        match probe {
            Ok(_) => return,
            Err(err) => assert!(
                started.elapsed() <= Duration::from_secs(10),
                "embedded harness never accepted a request: {err:?}"
            ),
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

async fn wait_for_thread(desktop: &DesktopApp, thread_id: &str) -> StudioSnapshot {
    let started = Instant::now();
    loop {
        let snapshot = desktop.snapshot().await;
        if snapshot
            .threads
            .iter()
            .any(|thread| thread.summary.thread_id.as_str() == thread_id)
        {
            return snapshot;
        }
        assert!(
            started.elapsed() <= Duration::from_secs(10),
            "thread {thread_id} never reached the studio store"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn studio_smoke_boots_the_embedded_harness_and_answers_rpc() {
    let temp = TempDir::new().expect("tempdir");
    let workspace = temp.path().join("workspace");
    std::fs::create_dir_all(&workspace).expect("workspace");

    let desktop = DesktopApp::new(DesktopConfig {
        workspace: Some(workspace.clone()),
        ..DesktopConfig::default()
    });
    assert!(
        desktop.config().is_embedded(),
        "the default desktop config must use the embedded harness"
    );

    // The studio must report `connecting` before the in-process harness answers.
    let initial = desktop.health().await;
    assert!(!initial.harness_connected, "embedded starts unconnected");
    assert_eq!(initial.harness_status, HarnessConnectionState::Connecting);

    let (shutdown_tx, shutdown_rx) = tokio::sync::watch::channel(false);
    desktop.spawn_upstream_bridge(shutdown_rx);
    wait_for_upstream(&desktop).await;

    let ready = desktop.health().await;
    assert!(ready.harness_connected);
    assert_eq!(ready.harness_status, HarnessConnectionState::Connected);
    assert!(ready.last_error.is_none(), "{:?}", ready.last_error);

    // Browser sign-in right after startup must not wait out the desktop's request limit.
    let sign_in_reply = tokio::time::timeout(
        Duration::from_secs(10),
        desktop.forward_request(request(
            "smoke-oauth",
            names::CONNECTOR_OAUTH_START,
            &ConnectorOAuthStartParams {
                provider: ProviderKind::OpenAi,
                client_id: Some("smoke-client".to_owned()),
                auth_url: Some("https://auth.example.com/authorize".to_owned()),
                token_url: Some("https://auth.example.com/token".to_owned()),
                scopes: Vec::new(),
            },
        )),
    )
    .await
    .expect("connector/oauth_start answered in time")
    .expect("connector/oauth_start");
    let sign_in: ConnectorOAuthStartResult =
        serde_json::from_value(result_value(sign_in_reply, names::CONNECTOR_OAUTH_START))
            .expect("sign-in json");
    assert!(sign_in.auth_url.contains("code_challenge_method=S256"));

    let project_response = desktop
        .forward_request(request(
            "smoke-p",
            names::PROJECT_CREATE,
            &ProjectCreateParams {
                name: "smoke".to_owned(),
                workspace_root: workspace.to_string_lossy().into_owned(),
                rules_files: Vec::new(),
            },
        ))
        .await
        .expect("project/create");
    let project: ProjectCreateResult =
        serde_json::from_value(result_value(project_response, names::PROJECT_CREATE))
            .expect("project json");
    assert_eq!(project.project.name, "smoke");

    let session_response = desktop
        .forward_request(request(
            "smoke-s",
            names::SESSION_CREATE,
            &SessionCreateParams {
                project_id: project.project.id.clone(),
                title: "smoke workstream".to_owned(),
            },
        ))
        .await
        .expect("session/create");
    let session: SessionCreateResult =
        serde_json::from_value(result_value(session_response, names::SESSION_CREATE))
            .expect("session json");

    let thread_response = desktop
        .forward_request(request(
            "smoke-t",
            names::THREAD_CREATE,
            &ThreadCreateParams {
                title: Some("smoke thread".to_owned()),
                workspace_dir: Some(workspace.to_string_lossy().into_owned()),
                model: None,
                session_id: Some(session.session.id.clone()),
            },
        ))
        .await
        .expect("thread/create");
    let thread: ThreadCreateResult =
        serde_json::from_value(result_value(thread_response, names::THREAD_CREATE))
            .expect("thread json");
    let thread_id = thread.thread.thread_id.to_string();

    let snapshot = wait_for_thread(&desktop, &thread_id).await;
    assert_eq!(snapshot.pending_approvals.len(), 0);

    let status_response = desktop
        .forward_request(request(
            "smoke-status",
            names::CONTROL_STATUS,
            &ControlStatusParams {
                session_id: session.session.id.clone(),
            },
        ))
        .await
        .expect("control/status");
    let status: ControlStatusResult =
        serde_json::from_value(result_value(status_response, names::CONTROL_STATUS))
            .expect("status json");
    assert_eq!(status.session.title, "smoke workstream");

    // A bogus method must come back as a JSON-RPC error, not a hang.
    let unknown = desktop
        .forward_request(request("smoke-x", "desktop/does-not-exist", &json!({})))
        .await
        .expect("unknown method round trip");
    assert!(unknown.is_error());

    let _ = shutdown_tx.send(true);
}
