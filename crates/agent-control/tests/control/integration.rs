use std::fs;
use std::sync::Arc;

use agent_control::{ControlConfig, GateCommand, MasterController, VerificationGate};
use agent_core::{
    HierarchyStore, LlmProvider, MockProvider, StreamEvent, TokenUsage, ToolCallRequest,
    ToolRegistry,
};
use agent_harness::{ApprovalBroker, PolicyEngine, SandboxPolicy};
use agent_protocol::{SessionStatus, TaskStatus, ThreadRole};
use agent_swarm::SwarmCoordinator;
use tempfile::TempDir;
use tokio::sync::broadcast;

fn scripted_provider(turns: usize) -> Arc<dyn LlmProvider> {
    let script = (0..turns)
        .map(|idx| {
            vec![
                Ok(StreamEvent::TextDelta(format!("worker summary {idx}"))),
                Ok(StreamEvent::Usage(TokenUsage {
                    input_tokens: 8,
                    output_tokens: 4,
                    total_tokens: 12,
                    ..TokenUsage::default()
                })),
                Ok(StreamEvent::Finished {
                    stop_reason: Some("end_turn".to_owned()),
                }),
            ]
        })
        .collect();
    Arc::new(MockProvider::new(script))
}

fn build(temp: &TempDir, workspace: &std::path::Path, config: ControlConfig) -> MasterController {
    let store = HierarchyStore::new(temp.path().join("data").join("projects"));
    let policy = Arc::new(
        PolicyEngine::new(SandboxPolicy::workspace_default(workspace.to_path_buf()))
            .expect("policy"),
    );
    let approvals = Arc::new(ApprovalBroker::default());
    let (event_tx, _events) = broadcast::channel(256);
    let coordinator = SwarmCoordinator::new(
        scripted_provider(24),
        Arc::new(ToolRegistry::new()),
        policy,
        approvals,
        event_tx.clone(),
        "mock-v1".to_owned(),
    );
    MasterController::new(
        store,
        coordinator,
        event_tx,
        workspace.to_path_buf(),
        config,
    )
}

fn workspace_dir(temp: &TempDir, with_rules: bool) -> std::path::PathBuf {
    let workspace = temp.path().join("workspace");
    fs::create_dir_all(&workspace).expect("workspace dir");
    if with_rules {
        fs::write(workspace.join("AGENTS.md"), "# rules\n").expect("rules file");
    }
    workspace
}

#[tokio::test]
async fn controller_plans_dispatches_and_completes_session() {
    let temp = TempDir::new().expect("tempdir");
    let workspace = workspace_dir(&temp, true);
    let controller = build(
        &temp,
        &workspace,
        ControlConfig::new("mock-v1", &workspace).without_gate(),
    );

    let project = controller
        .ensure_project("demo", &workspace)
        .expect("project");
    assert_eq!(project.rules_files, vec!["AGENTS.md".to_owned()]);

    let session = controller
        .create_session(&project.id, "workstream")
        .expect("session");

    let outcome = controller
        .run(session.clone(), Some("summarize crates/agent-core"), None)
        .await
        .expect("run session");

    assert!(outcome.succeeded(), "status was {:?}", outcome.status);
    assert_eq!(outcome.task_dag.nodes.len(), 3);
    assert!(
        outcome
            .task_dag
            .nodes
            .iter()
            .all(|node| node.status == TaskStatus::Succeeded)
    );
    assert!(outcome.tokens_used > 0);
    assert!(outcome.gate.is_none());

    let masters = outcome
        .threads
        .iter()
        .filter(|thread| matches!(thread.role, ThreadRole::Master))
        .count();
    let workers = outcome
        .threads
        .iter()
        .filter(|thread| matches!(thread.role, ThreadRole::Worker))
        .count();
    assert_eq!(masters, 1);
    assert_eq!(workers, 3);

    let reloaded = controller
        .find_session(&session.id)
        .expect("reload session");
    assert_eq!(reloaded.status, SessionStatus::Completed);

    let threads = controller.list_threads(&reloaded).expect("list threads");
    assert_eq!(threads.len(), 4);
    let master = threads
        .iter()
        .find(|thread| matches!(thread.role, ThreadRole::Master))
        .expect("master thread");
    let messages = controller
        .store()
        .replay_messages(master)
        .expect("replay master");
    assert_ne!(messages.len(), 0);
}

#[tokio::test]
async fn failing_verification_gate_blocks_completion() {
    let temp = TempDir::new().expect("tempdir");
    let workspace = workspace_dir(&temp, false);

    let mut config = ControlConfig::new("mock-v1", &workspace);
    config.gate = VerificationGate::new(vec![GateCommand::new(
        "missing gate binary",
        "darkhorse-not-a-real-gate-binary",
        &[],
    )]);

    let controller = build(&temp, &workspace, config);
    let project = controller
        .ensure_project("demo", &workspace)
        .expect("project");
    let session = controller
        .create_session(&project.id, "gated")
        .expect("session");

    let outcome = controller
        .run(session, Some("apply the change"), None)
        .await
        .expect("run");

    assert_eq!(outcome.status, SessionStatus::Failed);
    assert!(!outcome.succeeded());
    let gate = outcome.gate.expect("gate report");
    assert!(!gate.passed);
    assert_eq!(gate.failed_count(), 1);
}

#[tokio::test]
async fn exhausted_budget_skips_remaining_nodes() {
    let temp = TempDir::new().expect("tempdir");
    let workspace = workspace_dir(&temp, false);
    let controller = build(
        &temp,
        &workspace,
        ControlConfig::new("mock-v1", &workspace).without_gate(),
    );

    let project = controller
        .ensure_project("demo", &workspace)
        .expect("project");
    let mut session = controller
        .create_session(&project.id, "budgeted")
        .expect("session");
    session.budget.max_total_tokens = 1;

    let outcome = controller
        .run(session, Some("apply the change"), None)
        .await
        .expect("run");

    assert_eq!(outcome.status, SessionStatus::Failed);
    assert!(
        outcome
            .task_dag
            .nodes
            .iter()
            .any(|node| node.status == TaskStatus::Skipped)
    );
}

#[tokio::test]
async fn planning_is_persisted_before_dispatch() {
    let temp = TempDir::new().expect("tempdir");
    let workspace = workspace_dir(&temp, false);
    let controller = build(
        &temp,
        &workspace,
        ControlConfig::new("mock-v1", &workspace).without_gate(),
    );

    let project = controller
        .ensure_project("demo", &workspace)
        .expect("project");
    let mut session = controller
        .create_session(&project.id, "planned")
        .expect("session");

    let dag = controller
        .plan_session(&mut session, "refactor crates/agent-protocol")
        .expect("plan");
    assert_eq!(dag.nodes.len(), 3);
    dag.validate().expect("valid plan");

    let reloaded = controller.find_session(&session.id).expect("reload");
    assert_eq!(reloaded.task_dag.nodes.len(), 3);
    assert_eq!(reloaded.status, SessionStatus::Running);
    assert_eq!(
        reloaded.task_dag.nodes[0].target.as_deref(),
        Some("crates/agent-protocol")
    );
}

#[tokio::test]
async fn controller_reuses_project_for_same_workspace() {
    let temp = TempDir::new().expect("tempdir");
    let workspace = workspace_dir(&temp, false);
    let controller = build(
        &temp,
        &workspace,
        ControlConfig::new("mock-v1", &workspace).without_gate(),
    );

    let first = controller
        .ensure_project("demo", &workspace)
        .expect("first");
    let second = controller
        .ensure_project("renamed", &workspace)
        .expect("second");
    assert_eq!(first.id, second.id);
    assert_eq!(
        controller.store().list_projects(None).expect("list").len(),
        1
    );
}

#[tokio::test]
async fn failed_and_retried_workers_are_charged_to_the_session() {
    let temp = TempDir::new().expect("tempdir");
    let workspace = workspace_dir(&temp, false);
    let looping_turn = || {
        vec![
            Ok(StreamEvent::ToolCall(ToolCallRequest {
                id: "t1".to_owned(),
                name: "missing_tool".to_owned(),
                arguments: serde_json::json!({}),
            })),
            Ok(StreamEvent::Usage(TokenUsage {
                input_tokens: 8,
                output_tokens: 4,
                total_tokens: 12,
                ..TokenUsage::default()
            })),
            Ok(StreamEvent::Finished {
                stop_reason: Some("tool_use".to_owned()),
            }),
        ]
    };
    let provider: Arc<dyn LlmProvider> =
        Arc::new(MockProvider::new(vec![looping_turn(), looping_turn()]));
    let store = HierarchyStore::new(temp.path().join("data").join("projects"));
    let policy = Arc::new(
        PolicyEngine::new(SandboxPolicy::workspace_default(workspace.clone())).expect("policy"),
    );
    let (event_tx, _events) = broadcast::channel(256);
    let coordinator = SwarmCoordinator::new(
        provider,
        Arc::new(ToolRegistry::new()),
        policy,
        Arc::new(ApprovalBroker::default()),
        event_tx.clone(),
        "mock-v1".to_owned(),
    );
    let mut config = ControlConfig::new("mock-v1", &workspace).without_gate();
    config.max_tasks = 1;
    config.max_steps_per_task = 1;
    config.max_retries = 1;
    let controller = MasterController::new(store, coordinator, event_tx, workspace.clone(), config);
    let project = controller
        .ensure_project("demo", &workspace)
        .expect("project");
    let session = controller
        .create_session(&project.id, "retries")
        .expect("session");

    let outcome = controller
        .run(session, Some("look around"), None)
        .await
        .expect("run");

    assert_eq!(outcome.status, SessionStatus::Failed);
    assert_eq!(outcome.tokens_used, 24, "both failed attempts are charged");
}
