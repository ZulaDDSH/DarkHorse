use agent_core::Tool;
use agent_tools::{GitDiffTool, GitStatusTool, GitWorktreeHelper};
use serde_json::json;
use tempfile::TempDir;

use crate::common::{make_ctx, run_git_sync};

#[tokio::test]
async fn git_status_diff_and_worktree_lifecycle() {
    let tmp = TempDir::new().unwrap();
    let repo = tmp.path().join("repo");
    std::fs::create_dir_all(&repo).unwrap();

    run_git_sync(&repo, &["init"]);
    run_git_sync(&repo, &["config", "user.email", "test@darkhorse.dev"]);
    run_git_sync(&repo, &["config", "user.name", "DarkHorse Test"]);

    std::fs::write(repo.join("hello.txt"), "v1\n").unwrap();
    run_git_sync(&repo, &["add", "hello.txt"]);
    run_git_sync(&repo, &["commit", "-m", "initial"]);

    std::fs::write(repo.join("hello.txt"), "v1\nv2\n").unwrap();

    let ctx = make_ctx(&repo);
    let status_tool = GitStatusTool::new();
    let status_env = status_tool
        .execute(json!({ "short": true }), &ctx)
        .await
        .unwrap();
    assert_eq!(status_env.exit_code, Some(0));
    assert!(status_env.stdout.contains("hello.txt"));

    let diff_tool = GitDiffTool::new();
    let diff_env = diff_tool.execute(json!({}), &ctx).await.unwrap();
    assert_eq!(diff_env.exit_code, Some(0));
    assert!(diff_env.stdout.contains("+v2"));

    run_git_sync(&repo, &["add", "hello.txt"]);
    let staged_env = diff_tool
        .execute(json!({ "staged": true }), &ctx)
        .await
        .unwrap();
    assert!(staged_env.stdout.contains("+v2"));

    let wt_helper = GitWorktreeHelper::new(repo.clone());
    let wt_path = tmp.path().join("worker-wt");
    let created = wt_helper
        .create_worktree(&wt_path, Some("worker-branch"), None)
        .await
        .unwrap();
    assert!(created.join("hello.txt").is_file());

    let listed = wt_helper.list_worktrees().await.unwrap();
    assert!(listed.len() >= 2);

    wt_helper.remove_worktree(&wt_path, true).await.unwrap();
    assert!(!wt_path.exists());
}
