use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use agent_control::{
    ControlConfig, ControlError, GateCommand, MasterController, VerificationGate,
    cancel_stored_session,
};
use agent_core::{
    CompletionRequest, CoreError, HierarchyStore, LlmProvider, MockProvider, ProviderEventStream,
    StreamEvent, TokenUsage, ToolCallRequest, ToolRegistry,
};
use agent_harness::{ApprovalBroker, PolicyEngine, SandboxPolicy};
use agent_protocol::{
    ProjectId, ProviderKind, Session, SessionId, SessionStatus, TaskDag, TaskNode, TaskStatus,
    ThreadRole, WorkerRole,
};
use agent_swarm::SwarmCoordinator;
use async_trait::async_trait;
use tempfile::TempDir;
use tokio::sync::broadcast;

fn scripted_turns(turns: usize) -> Vec<Vec<Result<StreamEvent, CoreError>>> {
    (0..turns)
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
        .collect()
}

fn build(temp: &TempDir, workspace: &std::path::Path, config: ControlConfig) -> MasterController {
    let provider = Arc::new(MockProvider::new(scripted_turns(24)));
    build_with(temp, workspace, config, provider)
}

fn build_with(
    temp: &TempDir,
    workspace: &std::path::Path,
    config: ControlConfig,
    provider: Arc<dyn LlmProvider>,
) -> MasterController {
    let store = HierarchyStore::new(temp.path().join("data").join("projects"));
    let policy = Arc::new(
        PolicyEngine::new(SandboxPolicy::workspace_default(workspace.to_path_buf()))
            .expect("policy"),
    );
    let approvals = Arc::new(ApprovalBroker::default());
    let (event_tx, _events) = broadcast::channel(256);
    let coordinator = SwarmCoordinator::new(
        provider,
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

fn scout(title: &str) -> TaskNode {
    TaskNode::new(title, title, WorkerRole::Scout)
}

fn planned_session(controller: &MasterController, temp: &TempDir, nodes: Vec<TaskNode>) -> Session {
    let project = controller
        .ensure_project("demo", &temp.path().join("workspace"))
        .expect("project");
    let mut session = controller
        .create_session(&project.id, "planned nodes")
        .expect("session");
    session.apply_plan(TaskDag::new(nodes)).expect("plan");
    session
}

fn statuses(dag: &TaskDag) -> Vec<TaskStatus> {
    dag.nodes.iter().map(|node| node.status).collect()
}

fn worker_count(outcome: &agent_control::ControlOutcome) -> usize {
    outcome
        .threads
        .iter()
        .filter(|thread| matches!(thread.role, ThreadRole::Worker))
        .count()
}

#[tokio::test]
async fn interrupted_session_redispatches_running_nodes_only() {
    let temp = TempDir::new().expect("tempdir");
    let workspace = workspace_dir(&temp, false);
    let config = ControlConfig::new("mock-v1", &workspace).without_gate();
    let controller = build(&temp, &workspace, config);

    let done = scout("done");
    let interrupted = scout("interrupted").depends_on([done.id.clone()]);
    let (done_id, interrupted_id) = (done.id.clone(), interrupted.id.clone());
    let mut session = planned_session(&controller, &temp, vec![done, interrupted]);
    session.task_dag.set_status(&done_id, TaskStatus::Succeeded);
    session
        .task_dag
        .set_status(&interrupted_id, TaskStatus::Running);
    controller
        .store()
        .create_session(&session)
        .expect("persist");

    let outcome = controller.run(session, None, None).await.expect("resume");

    assert_eq!(outcome.status, SessionStatus::Completed);
    assert!(outcome.task_dag.all_succeeded());
    assert_eq!(worker_count(&outcome), 1);
    assert_eq!(outcome.tokens_used, 12, "the succeeded node is not re-run");
}

#[tokio::test]
async fn stale_session_copy_does_not_redispatch_finished_work() {
    let temp = TempDir::new().expect("tempdir");
    let workspace = workspace_dir(&temp, false);
    let config = ControlConfig::new("mock-v1", &workspace).without_gate();
    let controller = build(&temp, &workspace, config);
    let session = planned_session(&controller, &temp, vec![scout("a")]);

    controller
        .run(session.clone(), None, None)
        .await
        .expect("first run");
    let outcome = controller
        .run(session, None, None)
        .await
        .expect("second run");

    assert_eq!(outcome.status, SessionStatus::Completed);
    assert_eq!(worker_count(&outcome), 0);
    assert_eq!(outcome.tokens_used, 12);
}

#[tokio::test]
async fn token_budget_is_shared_across_a_batch() {
    let temp = TempDir::new().expect("tempdir");
    let workspace = workspace_dir(&temp, false);
    let config = ControlConfig::new("mock-v1", &workspace).without_gate();
    let controller = build(&temp, &workspace, config);

    let mut session = planned_session(&controller, &temp, vec![scout("a"), scout("b"), scout("c")]);
    session.budget.max_total_tokens = 1;

    let outcome = controller.run(session, None, None).await.expect("run");

    assert_eq!(outcome.status, SessionStatus::Failed);
    assert_eq!(outcome.tokens_used, 12, "only one call overshoots");
    assert_eq!(worker_count(&outcome), 1);
    assert_eq!(
        statuses(&outcome.task_dag),
        vec![TaskStatus::Failed, TaskStatus::Skipped, TaskStatus::Skipped]
    );
}

#[tokio::test]
async fn step_budget_caps_the_batch() {
    let temp = TempDir::new().expect("tempdir");
    let workspace = workspace_dir(&temp, false);
    let config = ControlConfig::new("mock-v1", &workspace).without_gate();
    let controller = build(&temp, &workspace, config);

    let mut session = planned_session(&controller, &temp, vec![scout("a"), scout("b")]);
    session.budget.max_steps = 1;

    let outcome = controller.run(session, None, None).await.expect("run");

    assert_eq!(worker_count(&outcome), 1);
    assert_eq!(
        statuses(&outcome.task_dag),
        vec![TaskStatus::Succeeded, TaskStatus::Skipped]
    );
}

#[tokio::test]
async fn cancelled_session_dispatches_nothing() {
    let temp = TempDir::new().expect("tempdir");
    let workspace = workspace_dir(&temp, false);
    let config = ControlConfig::new("mock-v1", &workspace).without_gate();
    let controller = build(&temp, &workspace, config);

    let session = planned_session(&controller, &temp, vec![scout("a")]);
    controller
        .store()
        .create_session(&session)
        .expect("persist");
    let cancelled = controller.cancel_session(&session.id).expect("cancel");
    assert_eq!(cancelled.status, SessionStatus::Cancelled);
    controller.cancel_session(&session.id).expect("idempotent");

    // The stale pre-cancel copy must not revive the session.
    let outcome = controller
        .run(session.clone(), None, None)
        .await
        .expect("run");

    assert_eq!(outcome.status, SessionStatus::Cancelled);
    assert_eq!(outcome.tokens_used, 0);
    assert_eq!(outcome.threads.len(), 0);
    assert_eq!(statuses(&outcome.task_dag), vec![TaskStatus::Skipped]);
    let reloaded = controller.find_session(&session.id).expect("reload");
    assert_eq!(reloaded.status, SessionStatus::Cancelled);
}

#[tokio::test]
async fn completed_session_cannot_be_cancelled() {
    let temp = TempDir::new().expect("tempdir");
    let workspace = workspace_dir(&temp, false);
    let config = ControlConfig::new("mock-v1", &workspace).without_gate();
    let controller = build(&temp, &workspace, config);

    let session = planned_session(&controller, &temp, vec![scout("a")]);
    let id = session.id.clone();
    controller.run(session, None, None).await.expect("run");

    assert!(matches!(
        controller.cancel_session(&id),
        Err(ControlError::NotCancellable { .. })
    ));
}

struct CancelOnFirstCall {
    inner: MockProvider,
    store_root: PathBuf,
    target: Arc<OnceLock<(ProjectId, SessionId)>>,
    persisted: Arc<Mutex<Vec<TaskStatus>>>,
}

#[async_trait]
impl LlmProvider for CancelOnFirstCall {
    fn provider_kind(&self) -> ProviderKind {
        self.inner.provider_kind()
    }

    async fn stream_completion(
        &self,
        request: CompletionRequest,
    ) -> Result<ProviderEventStream, CoreError> {
        {
            let mut persisted = self.persisted.lock().expect("lock");
            if persisted.is_empty() {
                let (project_id, session_id) = self.target.get().expect("target");
                let store = HierarchyStore::new(self.store_root.clone());
                let stored = store.load_session(project_id, session_id)?;
                persisted.extend(statuses(&stored.task_dag));
                cancel_stored_session(&store, session_id).expect("cancel");
            }
        }
        self.inner.stream_completion(request).await
    }
}

#[tokio::test]
async fn cancellation_mid_run_stops_before_the_next_batch() {
    let temp = TempDir::new().expect("tempdir");
    let workspace = workspace_dir(&temp, false);
    let target = Arc::new(OnceLock::new());
    let persisted = Arc::new(Mutex::new(Vec::new()));
    let provider = Arc::new(CancelOnFirstCall {
        inner: MockProvider::new(scripted_turns(2)),
        store_root: temp.path().join("data").join("projects"),
        target: Arc::clone(&target),
        persisted: Arc::clone(&persisted),
    });
    let config = ControlConfig::new("mock-v1", &workspace).without_gate();
    let controller = build_with(&temp, &workspace, config, provider);

    let first = scout("first");
    let second = scout("second").depends_on([first.id.clone()]);
    let session = planned_session(&controller, &temp, vec![first, second]);
    target
        .set((session.project_id.clone(), session.id.clone()))
        .expect("set target");
    let id = session.id.clone();

    let outcome = controller.run(session, None, None).await.expect("run");

    assert_eq!(
        *persisted.lock().expect("lock"),
        vec![TaskStatus::Running, TaskStatus::Pending],
        "progress must reach disk before workers run"
    );
    assert_eq!(outcome.status, SessionStatus::Cancelled);
    assert_eq!(
        statuses(&outcome.task_dag),
        vec![TaskStatus::Succeeded, TaskStatus::Skipped]
    );
    assert_eq!(outcome.tokens_used, 12);
    let reloaded = controller.find_session(&id).expect("reload");
    assert_eq!(reloaded.status, SessionStatus::Cancelled);
    assert_eq!(reloaded.task_dag, outcome.task_dag);
}

#[tokio::test]
async fn session_of_another_project_root_is_refused() {
    let temp = TempDir::new().expect("tempdir");
    let workspace = workspace_dir(&temp, false);
    let other = temp.path().join("other");
    fs::create_dir_all(&other).expect("other dir");
    let config = ControlConfig::new("mock-v1", &workspace).without_gate();
    let controller = build(&temp, &workspace, config);
    let project = controller.ensure_project("other", &other).expect("project");
    let session = controller
        .create_session(&project.id, "foreign")
        .expect("session");

    let result = controller
        .run(session, Some("apply the change"), None)
        .await;

    assert!(matches!(
        result,
        Err(ControlError::WorkspaceMismatch { .. })
    ));
}
