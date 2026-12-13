use std::sync::Arc;
use std::time::{Duration, Instant};

use agent_core::{
    ContextCompactor, HierarchyStore, JsonlSessionStore, MockProvider, StreamEvent, TokenUsage,
    ToolCallRequest, ToolRegistry,
};
use agent_desktop::{DesktopApp, DesktopConfig, StudioSnapshot, ThreadItem};
use agent_harness::{
    ApprovalBroker, HarnessConfig, HarnessRuntime, PolicyEngine, SandboxPolicy, WsServer,
};
use agent_protocol::methods::names;
use agent_protocol::{
    ApprovalDecision, ApprovalRespondParams, ApprovalRespondResult, ControlStatusParams,
    ControlStatusResult, HierarchySnapshotParams, HierarchySnapshotResult, JsonRpcRequest,
    ProjectCreateParams, ProjectCreateResult, RequestId, SessionCreateParams, SessionCreateResult,
    ThreadCreateParams, ThreadCreateResult, TurnStartParams, TurnStartResult,
};
use agent_tools::register_builtin_tools;
use serde::Serialize;
use serde_json::json;
use tempfile::TempDir;

fn request<P: Serialize>(id: &str, method: &str, params: &P) -> JsonRpcRequest {
    JsonRpcRequest::typed(RequestId::new(id), method, params).expect("typed request")
}

fn scripted_turns() -> Vec<Vec<Result<StreamEvent, agent_core::CoreError>>> {
    vec![
        vec![
            Ok(StreamEvent::TextDelta("planning the run".to_owned())),
            Ok(StreamEvent::ToolCall(ToolCallRequest {
                id: "call-1".to_owned(),
                name: "shell_exec".to_owned(),
                arguments: json!({ "command": "echo darkhorse-e2e" }),
            })),
            Ok(StreamEvent::Finished {
                stop_reason: Some("tool_use".to_owned()),
            }),
        ],
        vec![
            Ok(StreamEvent::TextDelta("tool completed".to_owned())),
            Ok(StreamEvent::Usage(TokenUsage {
                input_tokens: 6,
                output_tokens: 4,
                total_tokens: 10,
            })),
            Ok(StreamEvent::Finished {
                stop_reason: Some("end_turn".to_owned()),
            }),
        ],
    ]
}

async fn wait_until<F>(desktop: &DesktopApp, timeout: Duration, predicate: F) -> StudioSnapshot
where
    F: Fn(&StudioSnapshot) -> bool,
{
    let started = Instant::now();
    loop {
        let snapshot = desktop.snapshot().await;
        if predicate(&snapshot) {
            return snapshot;
        }
        assert!(
            started.elapsed() <= timeout,
            "timed out waiting for bridge state; snapshot: {snapshot:?}"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn harness_ws_and_studio_bridge_stream_turns_approvals_and_hierarchy() {
    let temp = TempDir::new().expect("tempdir");
    let workspace = temp.path().join("workspace");
    std::fs::create_dir_all(&workspace).expect("workspace");
    std::fs::write(workspace.join("AGENTS.md"), "# rules\n").expect("rules");

    let mut registry = ToolRegistry::new();
    register_builtin_tools(&mut registry);

    let policy = Arc::new(
        PolicyEngine::new(SandboxPolicy::workspace_default(workspace.clone())).expect("policy"),
    );
    let approvals = Arc::new(ApprovalBroker::new(Duration::from_secs(30)));
    let sessions = JsonlSessionStore::new(workspace.join(".darkhorse").join("sessions"));
    let compactor = ContextCompactor::new(100_000, 12);
    let config = HarnessConfig::new(workspace.clone(), "mock-v1");

    let runtime = Arc::new(
        HarnessRuntime::new(
            Arc::new(MockProvider::new(scripted_turns())),
            Arc::new(registry),
            policy,
            approvals,
            sessions,
            compactor,
            config,
        )
        .with_hierarchy_store(HierarchyStore::new(temp.path().join("projects"))),
    );

    let (addr, server_handle) = WsServer::bind("127.0.0.1:0", Arc::clone(&runtime))
        .await
        .expect("bind harness ws");

    let desktop = DesktopApp::new(DesktopConfig {
        harness_url: format!("ws://{addr}/ws"),
        workspace: Some(workspace.clone()),
        ..DesktopConfig::default()
    });
    let (shutdown_tx, shutdown_rx) = tokio::sync::watch::channel(false);
    desktop.spawn_upstream_bridge(shutdown_rx);

    let connected = wait_until(&desktop, Duration::from_secs(10), |_| true).await;
    let started = Instant::now();
    loop {
        let health = desktop.health().await;
        if health.harness_connected {
            break;
        }
        assert!(
            started.elapsed() <= Duration::from_secs(10),
            "desktop bridge never connected: {:?}",
            health.last_error
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let _ = connected;

    let project_resp = desktop
        .forward_request(request(
            "p-1",
            names::PROJECT_CREATE,
            &ProjectCreateParams {
                name: "e2e".to_owned(),
                workspace_root: workspace.to_string_lossy().into_owned(),
                rules_files: vec!["AGENTS.md".to_owned()],
            },
        ))
        .await
        .expect("project/create");
    assert!(!project_resp.is_error(), "project/create errored");
    let project: ProjectCreateResult =
        serde_json::from_value(project_resp.result.expect("project result")).expect("project json");

    let session_resp = desktop
        .forward_request(request(
            "s-1",
            names::SESSION_CREATE,
            &SessionCreateParams {
                project_id: project.project.id.clone(),
                title: "e2e workstream".to_owned(),
            },
        ))
        .await
        .expect("session/create");
    assert!(!session_resp.is_error());
    let session: SessionCreateResult =
        serde_json::from_value(session_resp.result.expect("session result")).expect("session json");

    let hierarchy_resp = desktop
        .forward_request(request(
            "h-1",
            names::HIERARCHY_SNAPSHOT,
            &HierarchySnapshotParams::default(),
        ))
        .await
        .expect("hierarchy/snapshot");
    let hierarchy: HierarchySnapshotResult =
        serde_json::from_value(hierarchy_resp.result.expect("hierarchy result")).expect("json");
    assert_eq!(hierarchy.projects.len(), 1);
    assert_eq!(hierarchy.projects[0].sessions.len(), 1);

    let status_resp = desktop
        .forward_request(request(
            "st-1",
            names::CONTROL_STATUS,
            &ControlStatusParams {
                session_id: session.session.id.clone(),
            },
        ))
        .await
        .expect("control/status");
    let status: ControlStatusResult =
        serde_json::from_value(status_resp.result.expect("status result")).expect("status json");
    assert_eq!(status.session.title, "e2e workstream");
    assert_eq!(status.threads.len(), 0);

    let thread_resp = desktop
        .forward_request(request(
            "t-1",
            names::THREAD_CREATE,
            &ThreadCreateParams {
                title: Some("e2e thread".to_owned()),
                workspace_dir: None,
                model: None,
            },
        ))
        .await
        .expect("thread/create");
    let thread: ThreadCreateResult =
        serde_json::from_value(thread_resp.result.expect("thread result")).expect("thread json");
    let thread_id = thread.thread.thread_id;
    assert_eq!(desktop.snapshot().await.threads.len(), 1);

    let turn_resp = desktop
        .forward_request(request(
            "turn-1",
            names::TURN_START,
            &TurnStartParams {
                thread_id: thread_id.clone(),
                input: "run the verification command".to_owned(),
                model: None,
            },
        ))
        .await
        .expect("turn/start");
    assert!(!turn_resp.is_error());
    let _turn: TurnStartResult =
        serde_json::from_value(turn_resp.result.expect("turn result")).expect("turn json");

    let waiting = wait_until(&desktop, Duration::from_secs(10), |snap| {
        !snap.pending_approvals.is_empty()
    })
    .await;
    let approval_id = waiting.pending_approvals[0].request.id.clone();

    let approve_resp = desktop
        .forward_request(request(
            "a-1",
            names::APPROVAL_RESPOND,
            &ApprovalRespondParams {
                approval_id: approval_id.clone(),
                decision: ApprovalDecision::ApproveOnce,
            },
        ))
        .await
        .expect("approval/respond");
    assert!(!approve_resp.is_error());
    let approved: ApprovalRespondResult =
        serde_json::from_value(approve_resp.result.expect("approval result")).expect("json");
    assert!(approved.accepted);

    let finished = wait_until(&desktop, Duration::from_secs(15), |snap| {
        snap.threads
            .iter()
            .any(|thread| thread.summary.thread_id == thread_id && thread.status_label == "Done")
    })
    .await;
    assert_eq!(finished.pending_approvals.len(), 0);

    let thread_view = finished
        .threads
        .iter()
        .find(|thread| thread.summary.thread_id == thread_id)
        .expect("thread view");
    assert!(thread_view.items.iter().any(|item| matches!(
        item,
        ThreadItem::AssistantText { text, .. } if text.contains("tool completed")
    )));
    assert!(thread_view.items.iter().any(|item| matches!(
        item,
        ThreadItem::ToolCall { tool_name, output: Some(output), completed: true, .. }
            if tool_name == "shell_exec" && output.stdout.contains("darkhorse-e2e")
    )));

    let connectors = desktop
        .forward_request(request(
            "c-1",
            names::CONNECTOR_STATUS,
            &agent_protocol::ConnectorStatusParams::default(),
        ))
        .await
        .expect("connector/status");
    assert!(!connectors.is_error());

    let mcp = desktop
        .forward_request(request(
            "m-1",
            names::MCP_LIST,
            &agent_protocol::McpListParams {
                include_disabled: true,
            },
        ))
        .await
        .expect("mcp/list");
    assert!(!mcp.is_error());

    let toggle = desktop
        .forward_request(request(
            "m-2",
            names::MCP_TOGGLE,
            &agent_protocol::McpToggleParams {
                name: "not-registered".to_owned(),
                enabled: true,
            },
        ))
        .await
        .expect("mcp/toggle");
    assert!(
        toggle.is_error(),
        "toggling an unknown MCP server must be an explicit error"
    );

    let swarm = desktop
        .forward_request(request(
            "m-3",
            names::SWARM_RUN,
            &json!({ "thread_id": "default", "objective": "demo" }),
        ))
        .await
        .expect("swarm/run");
    let capability = swarm.error.expect("capability error");
    assert_eq!(
        capability.code,
        agent_protocol::error_codes::METHOD_NOT_FOUND
    );
    assert!(
        capability.message.contains("darkhorse swarm run"),
        "capability error must name the CLI entry point: {}",
        capability.message
    );
    assert_eq!(
        capability
            .data
            .as_ref()
            .and_then(|data| data.get("supported"))
            .and_then(serde_json::Value::as_bool),
        Some(false)
    );

    let model_resp = desktop
        .forward_request(request(
            "feat-1",
            names::THREAD_SET_MODEL,
            &agent_protocol::ThreadSetModelParams {
                thread_id: thread_id.clone(),
                model: "claude-opus-4-20250514".to_owned(),
            },
        ))
        .await
        .expect("thread/set_model");
    assert!(!model_resp.is_error(), "{model_resp:?}");

    let fork_resp = desktop
        .forward_request(request(
            "feat-2",
            names::THREAD_FORK,
            &agent_protocol::ThreadForkParams {
                thread_id: thread_id.clone(),
                fork_from_frame_id: None,
                title: Some("Forked E2E Thread".to_owned()),
            },
        ))
        .await
        .expect("thread/fork");
    assert!(!fork_resp.is_error(), "{fork_resp:?}");

    let mem_save = desktop
        .forward_request(request(
            "feat-3",
            names::MEMORY_SAVE,
            &agent_protocol::MemorySaveParams {
                id: Some("e2e-mem".to_owned()),
                scope: agent_protocol::MemoryScope::Project,
                project_id: Some(project.project.id.clone()),
                title: "E2E Note".to_owned(),
                content: "Deterministic studio memory".to_owned(),
                tags: vec!["e2e".to_owned()],
                pinned: false,
            },
        ))
        .await
        .expect("memory/save");
    assert!(!mem_save.is_error(), "{mem_save:?}");

    let mem_list = desktop
        .forward_request(request(
            "feat-4",
            names::MEMORY_LIST,
            &agent_protocol::MemoryListParams {
                scope: Some(agent_protocol::MemoryScope::Project),
                project_id: Some(project.project.id.clone()),
                tag: None,
                pinned_only: false,
                limit: Some(10),
            },
        ))
        .await
        .expect("memory/list");
    assert!(!mem_list.is_error(), "{mem_list:?}");

    let mem_pin = desktop
        .forward_request(request(
            "feat-5",
            names::MEMORY_PIN,
            &agent_protocol::MemoryPinParams {
                id: "e2e-mem".to_owned(),
                pinned: true,
                scope: Some(agent_protocol::MemoryScope::Project),
                project_id: Some(project.project.id.clone()),
            },
        ))
        .await
        .expect("memory/pin");
    assert!(!mem_pin.is_error(), "{mem_pin:?}");

    let mem_del = desktop
        .forward_request(request(
            "feat-6",
            names::MEMORY_DELETE,
            &agent_protocol::MemoryDeleteParams {
                id: "e2e-mem".to_owned(),
                scope: Some(agent_protocol::MemoryScope::Project),
                project_id: Some(project.project.id.clone()),
            },
        ))
        .await
        .expect("memory/delete");
    assert!(!mem_del.is_error(), "{mem_del:?}");

    let plugin_list = desktop
        .forward_request(request(
            "feat-7",
            names::PLUGIN_LIST_AVAILABLE,
            &agent_protocol::PluginListAvailableParams::default(),
        ))
        .await
        .expect("plugin/list_available");
    assert!(!plugin_list.is_error(), "{plugin_list:?}");

    let plugin_missing = desktop
        .forward_request(request(
            "feat-8",
            names::PLUGIN_INSTALL,
            &agent_protocol::PluginInstallParams {
                plugin_id: "nonexistent.plugin".to_owned(),
            },
        ))
        .await
        .expect("plugin/install");
    assert!(plugin_missing.is_error(), "{plugin_missing:?}");
    let plugin_err = plugin_missing.error.as_ref().expect("plugin error payload");
    assert_eq!(
        plugin_err.code,
        agent_protocol::error_codes::INVALID_PARAMS,
        "expected INVALID_PARAMS, got {plugin_err:?}"
    );
    assert!(
        plugin_err
            .message
            .to_ascii_lowercase()
            .contains("not found")
            || plugin_err.message.to_ascii_lowercase().contains("registry"),
        "expected plugin/registry rejection detail, got {plugin_err:?}"
    );

    let git_status = desktop
        .forward_request(request(
            "feat-9",
            names::WORKSPACE_GIT_STATUS,
            &agent_protocol::WorkspaceGitStatusParams { workspace: None },
        ))
        .await
        .expect("workspace/git_status");
    assert!(git_status.is_error() || git_status.result.is_some());

    let _ = shutdown_tx.send(true);
    server_handle.abort();
}
