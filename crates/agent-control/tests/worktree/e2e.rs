use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use agent_control::{
    ControlConfig, GateCommand, MasterController, VerificationGate, WorktreeManager,
};
use agent_core::{
    HierarchyStore, LlmProvider, MockProvider, StreamEvent, TokenUsage, ToolRegistry,
};
use agent_harness::{ApprovalBroker, PolicyEngine, SandboxPolicy};
use agent_protocol::{SessionStatus, TaskNodeId, TaskStatus};
use agent_swarm::SwarmCoordinator;
use tempfile::TempDir;
use tokio::sync::broadcast;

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
