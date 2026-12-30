use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use agent_control::{
    ControlConfig, ControlError, GateCommand, MasterController, VerificationGate, WorktreeManager,
};
use agent_core::{
    CompletionRequest, CoreError, HierarchyStore, LlmProvider, MockProvider, ProviderEventStream,
    StreamEvent, TokenUsage, Tool, ToolCallRequest, ToolContext, ToolRegistry,
};
use agent_harness::{ApprovalBroker, PolicyEngine, SandboxPolicy};
use agent_protocol::{
    AccessMode, ApprovalKind, ProviderKind, Session, SessionStatus, TaskDag, TaskNode, TaskNodeId,
    TaskStatus, ToolOutputEnvelope, WorkerRole,
};
use agent_swarm::SwarmCoordinator;
use async_trait::async_trait;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::sync::{Notify, broadcast};

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("spawn git");
    assert!(
        output.status.success(),
        "git {:?} failed in {}: {}",
        args,
        dir.display(),
        String::from_utf8_lossy(&output.stderr).trim()
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

fn init_repo(root: &Path) {
    fs::create_dir_all(root).expect("repo dir");
    git(root, &["init", "-b", "main"]);
    git(root, &["config", "user.email", "darkhorse@example.com"]);
    git(root, &["config", "user.name", "DarkHorse Test"]);
    git(root, &["config", "commit.gpgsign", "false"]);
    git(root, &["config", "core.autocrlf", "false"]);
    fs::write(root.join(".gitignore"), ".darkhorse/\n").expect("gitignore");
    fs::write(root.join("README.md"), "# fixture repo\n").expect("seed file");
    git(root, &["add", "-A"]);
    git(root, &["commit", "-m", "initial commit"]);
}

fn worktree_count(repo: &Path) -> usize {
    git(repo, &["worktree", "list", "--porcelain"])
        .lines()
        .filter(|line| line.starts_with("worktree "))
        .count()
}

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

fn build(temp: &TempDir, repo: &Path, config: ControlConfig) -> MasterController {
    let store = HierarchyStore::new(temp.path().join("data").join("projects"));
    let policy = Arc::new(
        PolicyEngine::new(SandboxPolicy::workspace_default(repo.to_path_buf())).expect("policy"),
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
    MasterController::new(store, coordinator, event_tx, repo.to_path_buf(), config)
}

fn worktree_config(repo: &Path, gate: GateCommand) -> ControlConfig {
    let mut config = ControlConfig::new("mock-v1", repo).with_worktrees();
    config.gate = VerificationGate::new(vec![gate]);
    config
}

#[tokio::test]
async fn successful_gate_merges_and_cleans_worker_worktrees() {
    let temp = TempDir::new().expect("tempdir");
    let repo = temp.path().join("repo");
    init_repo(&repo);
    assert_eq!(worktree_count(&repo), 1);

    let config = worktree_config(
        &repo,
        GateCommand::new("verify head", "git", &["rev-parse", "--verify", "HEAD"]),
    );
    let controller = build(&temp, &repo, config);
    let project = controller
        .ensure_project("fixture", &repo)
        .expect("project");
    let session = controller
        .create_session(&project.id, "worktree run")
        .expect("session");

    let outcome = controller
        .run(session.clone(), Some("refactor crates/agent-core"), None)
        .await
        .expect("run");

    assert_eq!(outcome.status, SessionStatus::Completed);
    assert!(outcome.succeeded());
    let gate = outcome.gate.as_ref().expect("gate report");
    assert!(gate.passed, "gate checks: {:?}", gate.checks);
    assert!(
        outcome
            .task_dag
            .nodes
            .iter()
            .all(|node| node.status == TaskStatus::Succeeded)
    );

    let reloaded = controller.find_session(&session.id).expect("reload");
    assert_eq!(
        reloaded.worktrees.len(),
        1,
        "one coder task gets a worktree"
    );
    let mapping = reloaded.worktrees[0].clone();
    assert!(
        WorktreeManager::branch_for(&mapping.task_id).starts_with("darkhorse/"),
        "unexpected branch {}",
        mapping.branch
    );

    let merged = git(&repo, &["branch", "--merged", "HEAD"]);
    assert!(
        merged.contains(mapping.branch.as_str()),
        "worker branch {} not merged: {merged}",
        mapping.branch
    );
    assert_eq!(
        worktree_count(&repo),
        1,
        "worker worktree removed after merge"
    );
    assert_eq!(git(&repo, &["status", "--porcelain"]), "");
}

#[tokio::test]
async fn failing_gate_blocks_worktree_merge_and_keeps_target_clean() {
    let temp = TempDir::new().expect("tempdir");
    let repo = temp.path().join("repo");
    init_repo(&repo);
    let head_before = git(&repo, &["rev-parse", "HEAD"]);

    let config = worktree_config(
        &repo,
        GateCommand::new(
            "absent marker",
            "git",
            &["grep", "-q", "darkhorse-no-such-token", "HEAD"],
        ),
    );
    let controller = build(&temp, &repo, config);
    let project = controller
        .ensure_project("fixture", &repo)
        .expect("project");
    let session = controller
        .create_session(&project.id, "blocked run")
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
    let failing = &gate.checks[0];
    assert_eq!(failing.label, "absent marker");
    assert_eq!(failing.exit_code, Some(1));

    assert_eq!(git(&repo, &["rev-parse", "HEAD"]), head_before);
    assert_eq!(
        git(&repo, &["rev-list", "--count", "--merges", "HEAD"]),
        "0",
        "no merge may run when the gate fails"
    );
    let branches = git(&repo, &["branch", "--list", "darkhorse/*"]);
    assert!(
        branches.contains("darkhorse/"),
        "worker branch must survive for inspection: {branches}"
    );
    assert_eq!(worktree_count(&repo), 2, "worktree kept for inspection");
    assert_eq!(git(&repo, &["status", "--porcelain"]), "");
}

#[tokio::test]
async fn worktree_creation_failure_never_touches_primary_workspace() {
    let temp = TempDir::new().expect("tempdir");
    let repo = temp.path().join("repo");
    init_repo(&repo);

    let blocked = temp.path().join("blocked");
    fs::write(&blocked, "not a directory").expect("blocker file");

    let mut config = ControlConfig::new("mock-v1", &repo).with_worktrees();
    config.worktree_root = blocked.join("worktrees");
    config.gate = VerificationGate::default();

    let controller = build(&temp, &repo, config);
    let project = controller
        .ensure_project("fixture", &repo)
        .expect("project");
    let session = controller
        .create_session(&project.id, "blocked worktree")
        .expect("session");

    let outcome = controller
        .run(session, Some("refactor crates/agent-core"), None)
        .await
        .expect("run");

    assert_eq!(outcome.status, SessionStatus::Failed);
    assert!(
        outcome
            .task_dag
            .nodes
            .iter()
            .any(|node| node.status == TaskStatus::Failed),
        "a worktree that cannot be created must fail its task"
    );
    assert_eq!(git(&repo, &["status", "--porcelain"]), "");
    assert_eq!(
        git(&repo, &["rev-list", "--count", "--merges", "HEAD"]),
        "0"
    );
}

#[tokio::test]
async fn worker_edits_stay_isolated_until_merge() {
    let temp = TempDir::new().expect("tempdir");
    let repo = temp.path().join("repo");
    init_repo(&repo);

    let manager = WorktreeManager::new(repo.clone(), repo.join(".darkhorse").join("worktrees"));
    let task_id = TaskNodeId::new("coder-1");
    let mapping = manager.create(&task_id).await.expect("create worktree");
    assert_eq!(worktree_count(&repo), 2);

    let worktree_root = PathBuf::from(&mapping.path);
    fs::write(worktree_root.join("worker.txt"), "isolated edit\n").expect("write worker edit");
    assert!(
        !repo.join("worker.txt").exists(),
        "worker edit must not leak into the target branch before merge"
    );

    assert!(
        manager
            .commit_all(&mapping, "worker edit")
            .await
            .expect("commit worker edit")
    );
    assert!(git(&repo, &["log", "--oneline", "-1", &mapping.branch]).contains("worker edit"));
    assert!(!repo.join("worker.txt").exists());

    manager.merge(&mapping).await.expect("merge worker branch");
    assert!(
        repo.join("worker.txt").exists(),
        "merged edit must land in the target branch"
    );
    assert_eq!(
        fs::read_to_string(repo.join("worker.txt")).expect("read merged file"),
        "isolated edit\n"
    );

    manager.remove(&mapping).await.expect("remove worktree");
    assert_eq!(worktree_count(&repo), 1);
    assert!(!worktree_root.exists());
}

struct WriteStub;

#[async_trait]
impl Tool for WriteStub {
    fn name(&self) -> &'static str {
        "write_file"
    }

    fn description(&self) -> &'static str {
        "Writes a file in the workspace"
    }

    fn input_schema(&self) -> Value {
        json!({"type": "object"})
    }

    fn approval_kind(&self) -> Option<ApprovalKind> {
        Some(ApprovalKind::FileWrite)
    }

    async fn execute(
        &self,
        input: Value,
        ctx: &ToolContext,
    ) -> Result<ToolOutputEnvelope, CoreError> {
        let rel = input.get("path").and_then(Value::as_str).unwrap_or("x.txt");
        fs::write(ctx.workspace_dir.join(rel), "worker edit\n")?;
        Ok(ToolOutputEnvelope::from_output(
            Some(0),
            1,
            "ok".to_owned(),
            String::new(),
        ))
    }
}

fn text_turn(text: &str) -> Vec<Result<StreamEvent, CoreError>> {
    vec![
        Ok(StreamEvent::TextDelta(text.to_owned())),
        Ok(StreamEvent::Finished {
            stop_reason: Some("end_turn".to_owned()),
        }),
    ]
}

#[tokio::test]
async fn failed_worker_commit_fails_session_and_keeps_edits() {
    let temp = TempDir::new().expect("tempdir");
    let repo = temp.path().join("repo");
    init_repo(&repo);
    let hooks = temp.path().join("hooks");
    fs::create_dir_all(&hooks).expect("hooks dir");
    let hook = hooks.join("pre-commit");
    fs::write(&hook, "#!/bin/sh\nexit 1\n").expect("hook");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).expect("chmod");
    }
    git(
        &repo,
        &["config", "core.hooksPath", hooks.to_str().expect("utf8")],
    );
    let head_before = git(&repo, &["rev-parse", "HEAD"]);

    let provider: Arc<dyn LlmProvider> = Arc::new(MockProvider::new(vec![
        text_turn("scouted"),
        vec![
            Ok(StreamEvent::ToolCall(ToolCallRequest {
                id: "w1".to_owned(),
                name: "write_file".to_owned(),
                arguments: json!({"path": "worker.txt"}),
            })),
            Ok(StreamEvent::Finished {
                stop_reason: Some("tool_use".to_owned()),
            }),
        ],
        text_turn("implemented"),
        text_turn("verified"),
    ]));
    let mut tools = ToolRegistry::new();
    tools.register(Arc::new(WriteStub));
    let store = HierarchyStore::new(temp.path().join("data").join("projects"));
    let policy = Arc::new(
        PolicyEngine::new(SandboxPolicy::workspace_default(repo.clone())).expect("policy"),
    );
    let (event_tx, _events) = broadcast::channel(256);
    let coordinator = SwarmCoordinator::new(
        provider,
        Arc::new(tools),
        policy,
        Arc::new(ApprovalBroker::default()),
        event_tx.clone(),
        "mock-v1".to_owned(),
    )
    .with_access_mode_provider(Arc::new(|| AccessMode::FullAccess));
    let mut config = ControlConfig::new("mock-v1", &repo).with_worktrees();
    config.gate = VerificationGate::default();
    let controller = MasterController::new(store, coordinator, event_tx, repo.clone(), config);
    let project = controller
        .ensure_project("fixture", &repo)
        .expect("project");
    let session = controller
        .create_session(&project.id, "rejected commit")
        .expect("session");

    let outcome = controller
        .run(session.clone(), Some("refactor crates/agent-core"), None)
        .await
        .expect("run");

    assert_eq!(outcome.status, SessionStatus::Failed);
    let reloaded = controller.find_session(&session.id).expect("reload");
    let mapping = reloaded
        .worktrees
        .first()
        .expect("worktree mapping")
        .clone();
    let edit = PathBuf::from(&mapping.path).join("worker.txt");
    assert!(edit.exists(), "uncommitted worker edit must survive");
    assert_eq!(worktree_count(&repo), 2, "worktree kept");
    assert_eq!(git(&repo, &["rev-parse", "HEAD"]), head_before);
    assert!(!repo.join("worker.txt").exists());
}

#[tokio::test]
async fn remove_keeps_worktree_with_uncommitted_changes() {
    let temp = TempDir::new().expect("tempdir");
    let repo = temp.path().join("repo");
    init_repo(&repo);
    let manager = WorktreeManager::new(repo.clone(), repo.join(".darkhorse").join("worktrees"));
    let mapping = manager
        .create(&TaskNodeId::new("dirty"))
        .await
        .expect("create worktree");
    let root = PathBuf::from(&mapping.path);
    fs::write(root.join("pending.txt"), "not committed\n").expect("write");

    assert!(manager.remove(&mapping).await.is_err());
    assert!(root.join("pending.txt").exists());
    assert_eq!(worktree_count(&repo), 2);
}

#[tokio::test]
async fn create_sets_a_dirty_worktree_aside_before_reusing_its_path() {
    let temp = TempDir::new().expect("tempdir");
    let repo = temp.path().join("repo");
    init_repo(&repo);
    let manager = WorktreeManager::new(repo.clone(), repo.join(".darkhorse").join("worktrees"));
    let task = TaskNodeId::new("card-retry");
    let first = manager.create(&task).await.expect("create worktree");
    let root = PathBuf::from(&first.path);
    fs::write(root.join("pending.txt"), "not committed\n").expect("write");

    let second = manager.create(&task).await.expect("recreate worktree");

    assert_eq!(second.path, first.path);
    assert!(!root.join("pending.txt").exists());
    let kept = root.with_extension("kept-1").join("pending.txt");
    assert_eq!(
        fs::read_to_string(kept).expect("kept output"),
        "not committed\n"
    );
    assert_eq!(worktree_count(&repo), 3);
}

#[tokio::test]
async fn worktree_scoped_controller_runs_workers_in_the_worktree() {
    let temp = TempDir::new().expect("tempdir");
    let main = temp.path().join("main");
    let worktree = temp.path().join("card-wt");
    fs::create_dir_all(&main).expect("main dir");
    fs::create_dir_all(&worktree).expect("worktree dir");

    let provider: Arc<dyn LlmProvider> = Arc::new(MockProvider::new(vec![
        text_turn("scouted"),
        vec![
            Ok(StreamEvent::ToolCall(ToolCallRequest {
                id: "w1".to_owned(),
                name: "write_file".to_owned(),
                arguments: json!({"path": "card.txt"}),
            })),
            Ok(StreamEvent::Finished {
                stop_reason: Some("tool_use".to_owned()),
            }),
        ],
        text_turn("implemented"),
    ]));
    let mut tools = ToolRegistry::new();
    tools.register(Arc::new(WriteStub));
    let store = HierarchyStore::new(temp.path().join("data").join("projects"));
    let policy = Arc::new(
        PolicyEngine::new(SandboxPolicy::workspace_default(main.clone())).expect("policy"),
    );
    let (event_tx, _events) = broadcast::channel(256);
    let coordinator = SwarmCoordinator::new(
        provider,
        Arc::new(tools),
        policy,
        Arc::new(ApprovalBroker::default()),
        event_tx.clone(),
        "mock-v1".to_owned(),
    )
    .with_access_mode_provider(Arc::new(|| AccessMode::FullAccess));
    let mut config = ControlConfig::new("mock-v1", &main).without_gate();
    config.max_tasks = 2;
    let controller = MasterController::new(store, coordinator, event_tx, main.clone(), config);

    let scoped = controller
        .scoped_for_worktree(worktree.clone(), None)
        .expect("scoped controller");
    let project = scoped.ensure_project("card", &worktree).expect("project");
    let session = scoped
        .create_session(&project.id, "card run")
        .expect("session");
    let outcome = scoped
        .run(session, Some("implement the card"), None)
        .await
        .expect("run");

    assert_eq!(outcome.status, SessionStatus::Completed);
    assert!(
        worktree.join("card.txt").exists(),
        "edit must land in the worktree"
    );
    assert!(
        !main.join("card.txt").exists(),
        "main checkout must stay untouched"
    );
}

#[tokio::test]
async fn detached_head_integration_moves_head_to_merged_work() {
    let temp = TempDir::new().expect("tempdir");
    let repo = temp.path().join("repo");
    init_repo(&repo);
    git(&repo, &["checkout", "--detach"]);
    let head_before = git(&repo, &["rev-parse", "HEAD"]);

    let provider: Arc<dyn LlmProvider> = Arc::new(MockProvider::new(vec![
        text_turn("scouted"),
        vec![
            Ok(StreamEvent::ToolCall(ToolCallRequest {
                id: "w1".to_owned(),
                name: "write_file".to_owned(),
                arguments: json!({"path": "worker.txt"}),
            })),
            Ok(StreamEvent::Finished {
                stop_reason: Some("tool_use".to_owned()),
            }),
        ],
        text_turn("implemented"),
    ]));
    let mut tools = ToolRegistry::new();
    tools.register(Arc::new(WriteStub));
    let store = HierarchyStore::new(temp.path().join("data").join("projects"));
    let policy = Arc::new(
        PolicyEngine::new(SandboxPolicy::workspace_default(repo.clone())).expect("policy"),
    );
    let (event_tx, _events) = broadcast::channel(256);
    let coordinator = SwarmCoordinator::new(
        provider,
        Arc::new(tools),
        policy,
        Arc::new(ApprovalBroker::default()),
        event_tx.clone(),
        "mock-v1".to_owned(),
    )
    .with_access_mode_provider(Arc::new(|| AccessMode::FullAccess));
    let mut config = ControlConfig::new("mock-v1", &repo).with_worktrees();
    config.gate = VerificationGate::default();
    config.max_tasks = 2;
    let controller = MasterController::new(store, coordinator, event_tx, repo.clone(), config);
    let project = controller
        .ensure_project("fixture", &repo)
        .expect("project");
    let session = controller
        .create_session(&project.id, "detached run")
        .expect("session");

    let outcome = controller
        .run(session, Some("refactor crates/agent-core"), None)
        .await
        .expect("run");

    assert_eq!(outcome.status, SessionStatus::Completed);
    let detached = Command::new("git")
        .args(["symbolic-ref", "--quiet", "HEAD"])
        .current_dir(&repo)
        .status()
        .expect("spawn git");
    assert!(!detached.success(), "HEAD must stay detached");
    assert_ne!(git(&repo, &["rev-parse", "HEAD"]), head_before);
    assert!(
        repo.join("worker.txt").exists(),
        "merged edit must be checked out"
    );
    assert_eq!(git(&repo, &["branch", "--list", "darkhorse/gate/*"]), "");
    assert_eq!(worktree_count(&repo), 1);
}

#[tokio::test]
async fn interrupted_coder_node_is_redispatched_over_its_stale_worktree() {
    let temp = TempDir::new().expect("tempdir");
    let repo = temp.path().join("repo");
    init_repo(&repo);
    let config = worktree_config(
        &repo,
        GateCommand::new("verify head", "git", &["rev-parse", "--verify", "HEAD"]),
    );
    let manager = WorktreeManager::new(repo.clone(), config.worktree_root.clone());
    let controller = build(&temp, &repo, config);
    let project = controller
        .ensure_project("fixture", &repo)
        .expect("project");
    let mut session = controller
        .create_session(&project.id, "crashed run")
        .expect("session");

    let node = TaskNode::new("implement", "implement", WorkerRole::Coder);
    let node_id = node.id.clone();
    session.apply_plan(TaskDag::new(vec![node])).expect("plan");
    session.task_dag.set_status(&node_id, TaskStatus::Running);
    let mapping = manager
        .create_for(&session.id, &node_id)
        .await
        .expect("stale worktree");
    let worker_path = PathBuf::from(&mapping.path);
    fs::write(worker_path.join("partial.txt"), "half\n").expect("partial");
    session.add_worker_mapping(mapping).expect("mapping");
    controller
        .store()
        .create_session(&session)
        .expect("persist");

    let outcome = controller
        .run(session.clone(), None, None)
        .await
        .expect("resume");

    assert_eq!(outcome.status, SessionStatus::Completed);
    let reloaded = controller.find_session(&session.id).expect("reload");
    assert_eq!(reloaded.worktrees.len(), 1, "no duplicate mapping");
    assert_eq!(worktree_count(&repo), 2, "partial work is set aside");
    let kept = worker_path.with_extension("kept-1");
    assert!(kept.join("partial.txt").exists());
    assert!(!repo.join("partial.txt").exists());
}

#[tokio::test]
async fn integration_refuses_to_start_from_its_own_leftover_branch() {
    let temp = TempDir::new().expect("tempdir");
    let repo = temp.path().join("repo");
    init_repo(&repo);
    let manager = WorktreeManager::new(repo.clone(), repo.join(".darkhorse").join("worktrees"));

    manager.begin_integration("s1").await.expect("first");
    assert!(manager.begin_integration("s1").await.is_err());
    assert!(
        manager.begin_integration("s2").await.is_err(),
        "another session's leftover gate branch is no merge target either"
    );

    git(&repo, &["checkout", "main"]);
    manager
        .begin_integration("s1")
        .await
        .expect("after checkout");
}

#[tokio::test]
async fn coder_task_waits_out_a_leftover_gate_branch_instead_of_failing() {
    let temp = TempDir::new().expect("tempdir");
    let repo = temp.path().join("repo");
    init_repo(&repo);
    let controller = build(&temp, &repo, worktree_config(&repo, passing_gate()));
    let session = pending_coder_session(&controller, &repo, "after a crash");
    let manager = WorktreeManager::new(repo.clone(), repo.join(".darkhorse/worktrees"));
    manager
        .begin_integration("dead")
        .await
        .expect("gate branch");
    fs::write(repo.join("unverified.txt"), "never gated\n").expect("unverified edit");
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-m", "unverified merge"]);

    assert!(matches!(
        manager.create(&TaskNodeId::new("late")).await,
        Err(ControlError::InterruptedRun { .. })
    ));
    let blocked = controller
        .run(session.clone(), None, None)
        .await
        .expect("blocked run");

    assert_eq!(blocked.status, SessionStatus::Failed);
    assert!(
        blocked
            .task_dag
            .nodes
            .iter()
            .all(|node| node.status == TaskStatus::Pending),
        "{:?}",
        blocked.task_dag.nodes
    );
    assert_eq!(worktree_count(&repo), 1);

    git(&repo, &["checkout", "main"]);
    let rerun = controller.run(session, None, None).await.expect("rerun");

    assert_eq!(rerun.status, SessionStatus::Completed);
    assert!(!repo.join("unverified.txt").exists());
}

#[tokio::test]
async fn read_only_project_baseline_blocks_worker_writes() {
    let temp = TempDir::new().expect("tempdir");
    let main = temp.path().join("main");
    fs::create_dir_all(&main).expect("main dir");

    let provider: Arc<dyn LlmProvider> = Arc::new(MockProvider::new(vec![
        text_turn("scouted"),
        vec![
            Ok(StreamEvent::ToolCall(ToolCallRequest {
                id: "w1".to_owned(),
                name: "write_file".to_owned(),
                arguments: json!({"path": "blocked.txt"}),
            })),
            Ok(StreamEvent::Finished {
                stop_reason: Some("tool_use".to_owned()),
            }),
        ],
        text_turn("implemented"),
    ]));
    let mut tools = ToolRegistry::new();
    tools.register(Arc::new(WriteStub));
    let store = HierarchyStore::new(temp.path().join("data").join("projects"));
    let policy = Arc::new(
        PolicyEngine::new(SandboxPolicy::workspace_default(main.clone())).expect("policy"),
    );
    let (event_tx, _events) = broadcast::channel(256);
    let coordinator = SwarmCoordinator::new(
        provider,
        Arc::new(tools),
        policy,
        Arc::new(ApprovalBroker::default()),
        event_tx.clone(),
        "mock-v1".to_owned(),
    )
    .with_access_mode_provider(Arc::new(|| AccessMode::FullAccess));
    let mut config = ControlConfig::new("mock-v1", &main).without_gate();
    config.max_tasks = 2;
    let controller = MasterController::new(store, coordinator, event_tx, main.clone(), config);
    let mut project = controller.ensure_project("locked", &main).expect("project");
    project.sandbox.read_only = true;
    controller
        .store()
        .create_project(&project)
        .expect("update project");
    let session = controller
        .create_session(&project.id, "read only")
        .expect("session");

    let outcome = controller
        .run(session, Some("implement the change"), None)
        .await
        .expect("run");

    assert_eq!(outcome.task_dag.nodes.len(), 2);
    assert!(!main.join("blocked.txt").exists());
}

fn writing_controller(
    temp: &TempDir,
    repo: &Path,
    provider: Arc<dyn LlmProvider>,
    config: ControlConfig,
) -> MasterController {
    let mut tools = ToolRegistry::new();
    tools.register(Arc::new(WriteStub));
    let store = HierarchyStore::new(temp.path().join("data").join("projects"));
    let policy = Arc::new(
        PolicyEngine::new(SandboxPolicy::workspace_default(repo.to_path_buf())).expect("policy"),
    );
    let (event_tx, _events) = broadcast::channel(256);
    let coordinator = SwarmCoordinator::new(
        provider,
        Arc::new(tools),
        policy,
        Arc::new(ApprovalBroker::default()),
        event_tx.clone(),
        "mock-v1".to_owned(),
    )
    .with_access_mode_provider(Arc::new(|| AccessMode::FullAccess));
    MasterController::new(store, coordinator, event_tx, repo.to_path_buf(), config)
}

fn single_node(role: WorkerRole) -> TaskDag {
    TaskDag::new(vec![TaskNode::new("task", "task", role)])
}

#[tokio::test]
async fn replanned_session_never_merges_the_discarded_plans_branch() {
    let temp = TempDir::new().expect("tempdir");
    let repo = temp.path().join("repo");
    init_repo(&repo);
    let head_before = git(&repo, &["rev-parse", "HEAD"]);

    let provider: Arc<dyn LlmProvider> = Arc::new(MockProvider::new(vec![
        vec![
            Ok(StreamEvent::ToolCall(ToolCallRequest {
                id: "w1".to_owned(),
                name: "write_file".to_owned(),
                arguments: json!({"path": "rejected.txt"}),
            })),
            Ok(StreamEvent::Finished {
                stop_reason: Some("tool_use".to_owned()),
            }),
        ],
        text_turn("implemented"),
    ]));
    let rejecting = worktree_config(
        &repo,
        GateCommand::new(
            "absent marker",
            "git",
            &["grep", "-q", "darkhorse-no-such-token", "HEAD"],
        ),
    );
    let controller = writing_controller(&temp, &repo, provider, rejecting);
    let project = controller
        .ensure_project("fixture", &repo)
        .expect("project");
    let session = controller
        .create_session(&project.id, "re-planned")
        .expect("session");
    let outcome = controller
        .run(session.clone(), None, Some(single_node(WorkerRole::Coder)))
        .await
        .expect("rejected run");
    assert_eq!(outcome.status, SessionStatus::Failed);

    let mut replanned = controller.find_session(&session.id).expect("reload");
    let branch = replanned.worktrees[0].branch.clone();
    assert!(git(&repo, &["show", "--name-only", "--format=", &branch]).contains("rejected.txt"));
    replanned
        .apply_plan(single_node(WorkerRole::Scout))
        .expect("re-plan");
    controller
        .store()
        .create_session(&replanned)
        .expect("persist");

    let provider: Arc<dyn LlmProvider> = Arc::new(MockProvider::new(vec![text_turn("scouted")]));
    let config = ControlConfig::new("mock-v1", &repo).without_gate();
    let plain = writing_controller(&temp, &repo, provider, config);
    let outcome = plain
        .run(replanned, None, None)
        .await
        .expect("run without worktrees");

    assert_eq!(outcome.status, SessionStatus::Completed);
    assert!(!repo.join("rejected.txt").exists());
    assert_eq!(git(&repo, &["rev-parse", "HEAD"]), head_before);
    let reloaded = plain.find_session(&session.id).expect("reload");
    assert_eq!(reloaded.worktrees.len(), 0);
}

#[tokio::test]
async fn replanned_session_ignores_a_deleted_old_worker_branch() {
    let temp = TempDir::new().expect("tempdir");
    let repo = temp.path().join("repo");
    init_repo(&repo);
    let config = worktree_config(
        &repo,
        GateCommand::new("verify head", "git", &["rev-parse", "--verify", "HEAD"]),
    );
    let controller = build(&temp, &repo, config);
    let project = controller
        .ensure_project("fixture", &repo)
        .expect("project");
    let session = controller
        .create_session(&project.id, "pruned branch")
        .expect("session");
    let outcome = controller
        .run(session.clone(), None, Some(single_node(WorkerRole::Coder)))
        .await
        .expect("first run");
    assert_eq!(outcome.status, SessionStatus::Completed);

    let finished = controller.find_session(&session.id).expect("reload");
    git(&repo, &["branch", "-D", &finished.worktrees[0].branch]);
    let outcome = controller
        .run(finished, None, Some(single_node(WorkerRole::Scout)))
        .await
        .expect("second run");

    assert_eq!(outcome.status, SessionStatus::Completed);
}

struct HoldFirstCall {
    inner: MockProvider,
    held: AtomicBool,
    started: Arc<Notify>,
    release: Arc<Notify>,
}

#[async_trait]
impl LlmProvider for HoldFirstCall {
    fn provider_kind(&self) -> ProviderKind {
        self.inner.provider_kind()
    }

    async fn stream_completion(
        &self,
        request: CompletionRequest,
    ) -> Result<ProviderEventStream, CoreError> {
        if !self.held.swap(true, Ordering::SeqCst) {
            self.started.notify_one();
            self.release.notified().await;
        }
        self.inner.stream_completion(request).await
    }
}

#[tokio::test]
async fn second_run_of_a_live_session_is_refused_and_keeps_its_worktree() {
    let temp = TempDir::new().expect("tempdir");
    let repo = temp.path().join("repo");
    init_repo(&repo);
    let started = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let provider: Arc<dyn LlmProvider> = Arc::new(HoldFirstCall {
        inner: MockProvider::new(vec![text_turn("implemented"), text_turn("implemented")]),
        held: AtomicBool::new(false),
        started: Arc::clone(&started),
        release: Arc::clone(&release),
    });
    let config = worktree_config(
        &repo,
        GateCommand::new("verify head", "git", &["rev-parse", "--verify", "HEAD"]),
    );
    let controller = writing_controller(&temp, &repo, provider, config);
    let project = controller
        .ensure_project("fixture", &repo)
        .expect("project");
    let mut session = controller
        .create_session(&project.id, "contended")
        .expect("session");
    let node = TaskNode::new("implement", "implement", WorkerRole::Coder);
    session.apply_plan(TaskDag::new(vec![node])).expect("plan");
    controller
        .store()
        .create_session(&session)
        .expect("persist");

    let contender = async {
        tokio::time::timeout(Duration::from_secs(30), started.notified())
            .await
            .expect("first run dispatched");
        let live = controller.find_session(&session.id).expect("live session");
        let partial = PathBuf::from(&live.worktrees[0].path).join("partial.txt");
        fs::write(&partial, "in progress\n").expect("partial edit");
        let result = controller.run(session.clone(), None, None).await;
        let survived = partial.exists();
        release.notify_one();
        (result, survived)
    };
    let (first, (second, survived)) =
        tokio::join!(controller.run(session.clone(), None, None), contender);

    assert!(matches!(second, Err(ControlError::SessionBusy(id)) if id == session.id));
    assert!(survived, "the live worktree must not be recreated");
    assert_eq!(first.expect("first run").status, SessionStatus::Completed);
    assert!(repo.join("partial.txt").exists());
}

/// A session whose coder finished but was never merged, as a resume finds it.
async fn unmerged_session(controller: &MasterController, repo: &Path, file: &str) -> Session {
    let project = controller.ensure_project("fixture", repo).expect("project");
    let mut session = controller
        .create_session(&project.id, file)
        .expect("session");
    let node = TaskNode::new("implement", "implement", WorkerRole::Coder);
    let node_id = node.id.clone();
    session.apply_plan(TaskDag::new(vec![node])).expect("plan");
    session.task_dag.set_status(&node_id, TaskStatus::Succeeded);

    let manager = WorktreeManager::new(repo.to_path_buf(), repo.join(".darkhorse/worktrees"));
    let mapping = manager
        .create_for(&session.id, &node_id)
        .await
        .expect("create worktree");
    fs::write(PathBuf::from(&mapping.path).join(file), "worker edit\n").expect("edit");
    manager.commit_all(&mapping, file).await.expect("commit");
    session.add_worker_mapping(mapping).expect("mapping");
    controller
        .store()
        .create_session(&session)
        .expect("persist");
    session
}

/// A coder task with a dependent check, neither dispatched yet.
fn pending_coder_session(controller: &MasterController, repo: &Path, title: &str) -> Session {
    let project = controller.ensure_project("fixture", repo).expect("project");
    let mut session = controller
        .create_session(&project.id, title)
        .expect("session");
    let coder = TaskNode::new("implement", "implement", WorkerRole::Coder);
    let check =
        TaskNode::new("check", "check", WorkerRole::Verifier).depends_on([coder.id.clone()]);
    session
        .apply_plan(TaskDag::new(vec![coder, check]))
        .expect("plan");
    controller
        .store()
        .create_session(&session)
        .expect("persist");
    session
}

/// A failing gate that creates `gating`, then blocks until `release` exists.
/// Git runs `!` aliases with its own `sh` on Windows too.
fn held_gate(gating: &Path, release: &Path) -> GateCommand {
    let shell_path = |path: &Path| path.to_string_lossy().replace('\\', "/");
    let alias = format!(
        "alias.hold=!touch '{}'; n=0; while [ ! -f '{}' ] && [ $n -lt 600 ]; do sleep 0.1; n=$((n+1)); done; exit 1",
        shell_path(gating),
        shell_path(release)
    );
    GateCommand::new("held", "git", &["-c", &alias, "hold"])
}

async fn wait_for_file(path: &Path) {
    tokio::time::timeout(Duration::from_secs(30), async {
        while !path.exists() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("file never appeared");
}

fn passing_gate() -> GateCommand {
    GateCommand::new("verify head", "git", &["rev-parse", "--verify", "HEAD"])
}

#[tokio::test]
async fn failing_run_never_takes_a_concurrent_runs_work_with_it() {
    let temp = TempDir::new().expect("tempdir");
    let repo = temp.path().join("repo");
    init_repo(&repo);
    let gating = temp.path().join("gating");
    let release = temp.path().join("release");
    let failing = build(
        &temp,
        &repo,
        worktree_config(&repo, held_gate(&gating, &release)),
    );
    let passing = build(&temp, &repo, worktree_config(&repo, passing_gate()));
    let rejected = unmerged_session(&failing, &repo, "rejected.txt").await;
    let accepted = unmerged_session(&passing, &repo, "accepted.txt").await;

    let contender = async {
        wait_for_file(&gating).await;
        let releaser = async {
            // Long enough for an unlocked run to integrate in the meantime.
            tokio::time::sleep(Duration::from_secs(3)).await;
            fs::write(&release, "").expect("release");
        };
        tokio::join!(passing.run(accepted, None, None), releaser).0
    };
    let (first, second) = tokio::join!(failing.run(rejected, None, None), contender);

    assert_eq!(first.expect("first run").status, SessionStatus::Failed);
    assert_eq!(second.expect("second run").status, SessionStatus::Completed);
    assert_eq!(git(&repo, &["symbolic-ref", "--short", "HEAD"]), "main");
    assert!(repo.join("accepted.txt").exists());
    assert!(!repo.join("rejected.txt").exists());
    assert_eq!(git(&repo, &["branch", "--list", "darkhorse/gate/*"]), "");
}

#[tokio::test]
async fn busy_repository_is_reported_and_the_work_merges_on_rerun() {
    let temp = TempDir::new().expect("tempdir");
    let repo = temp.path().join("repo");
    init_repo(&repo);
    let gating = temp.path().join("gating");
    let release = temp.path().join("release");
    let holder = build(
        &temp,
        &repo,
        worktree_config(&repo, held_gate(&gating, &release)),
    );
    let short_wait = Duration::from_millis(200);
    let mut config = worktree_config(&repo, passing_gate());
    config.repo_lock_wait = short_wait;
    let impatient = build(&temp, &repo, config);
    let first_session = unmerged_session(&holder, &repo, "first.txt").await;
    let second_session = unmerged_session(&impatient, &repo, "second.txt").await;
    let queued = pending_coder_session(&impatient, &repo, "queued");
    let manager = WorktreeManager::new(repo.clone(), repo.join(".darkhorse/worktrees"))
        .with_lock_wait(short_wait);

    let contender = async {
        wait_for_file(&gating).await;
        let created = manager.create(&TaskNodeId::new("late")).await;
        let blocked = impatient.run(second_session.clone(), None, None).await;
        let undispatched = impatient.run(queued.clone(), None, None).await;
        fs::write(&release, "").expect("release");
        (created, blocked, undispatched)
    };
    let (first, (created, blocked, undispatched)) =
        tokio::join!(holder.run(first_session, None, None), contender);
    let undispatched = undispatched.expect("queued run");
    assert_eq!(undispatched.status, SessionStatus::Failed);
    assert!(
        undispatched
            .task_dag
            .nodes
            .iter()
            .all(|node| node.status == TaskStatus::Pending)
    );

    assert!(matches!(created, Err(ControlError::RepositoryBusy(_))));
    assert_eq!(blocked.expect("blocked run").status, SessionStatus::Failed);
    assert_eq!(first.expect("first run").status, SessionStatus::Failed);

    let rerun = impatient
        .run(second_session, None, None)
        .await
        .expect("rerun");
    assert_eq!(rerun.status, SessionStatus::Completed);
    assert!(repo.join("second.txt").exists());
    let resumed = impatient.run(queued, None, None).await.expect("resumed");
    assert_eq!(resumed.status, SessionStatus::Completed);
}
