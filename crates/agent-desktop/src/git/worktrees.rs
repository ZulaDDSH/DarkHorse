use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tokio::process::Command;

const MAX_DIRTY_PREVIEW_FILES: usize = 12;

#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeInfo {
    pub path: String,
    pub branch: Option<String>,
    pub head_sha: String,
    pub is_main: bool,
    pub is_detached: bool,
    pub is_prunable: bool,
    pub is_locked: bool,
    pub exists: bool,
    pub is_dirty: bool,
    pub dirty_count: usize,
    pub dirty_files: Vec<String>,
    pub merged_into_main: bool,
    pub category: String,
    pub last_commit_subject: String,
    pub last_commit_age: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeCleanupResult {
    pub removed: Vec<String>,
    pub failed: Vec<String>,
    pub pruned: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct RawWorktreeEntry {
    path: String,
    head_sha: String,
    branch: Option<String>,
    is_detached: bool,
    is_prunable: bool,
    is_locked: bool,
}

async fn run_git(root: &Path, args: &[&str]) -> Result<std::process::Output, String> {
    let mut cmd = Command::new("git");
    cmd.args(args).current_dir(root);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    cmd.output()
        .await
        .map_err(|err| format!("failed to execute git: {err}"))
}

fn parse_worktree_porcelain(stdout: &str) -> Vec<RawWorktreeEntry> {
    let mut entries = Vec::new();
    let mut current: Option<RawWorktreeEntry> = None;

    for raw_line in stdout.lines() {
        let line = raw_line.trim_end_matches('\r');
        if line.is_empty() {
            if let Some(entry) = current.take() {
                entries.push(entry);
            }
            continue;
        }
        if let Some(path) = line.strip_prefix("worktree ") {
            if let Some(entry) = current.take() {
                entries.push(entry);
            }
            current = Some(RawWorktreeEntry {
                path: path.trim().to_owned(),
                head_sha: String::new(),
                branch: None,
                is_detached: false,
                is_prunable: false,
                is_locked: false,
            });
        } else if let Some(entry) = current.as_mut() {
            if let Some(sha) = line.strip_prefix("HEAD ") {
                sha.trim().clone_into(&mut entry.head_sha);
            } else if let Some(branch_ref) = line.strip_prefix("branch ") {
                let short = branch_ref
                    .trim()
                    .strip_prefix("refs/heads/")
                    .unwrap_or(branch_ref.trim());
                entry.branch = Some(short.to_owned());
            } else if line == "detached" {
                entry.is_detached = true;
            } else if line.starts_with("prunable") {
                entry.is_prunable = true;
            } else if line.starts_with("locked") {
                entry.is_locked = true;
            }
        }
    }

    if let Some(entry) = current {
        entries.push(entry);
    }

    entries
}

#[allow(clippy::fn_params_excessive_bools)]
fn categorize_worktree(
    is_main: bool,
    exists: bool,
    is_prunable: bool,
    is_dirty: bool,
    merged_into_main: bool,
) -> &'static str {
    if is_main {
        return "main";
    }
    if !exists || is_prunable {
        return "prunable";
    }
    if is_dirty {
        return "dirty";
    }
    if merged_into_main {
        return "merged_clean";
    }
    "clean"
}

fn normalize_path_key(raw: &str) -> String {
    let replaced = raw.trim().replace('\\', "/");
    let stripped = replaced.trim_end_matches('/');
    #[cfg(windows)]
    {
        stripped.to_ascii_lowercase()
    }
    #[cfg(not(windows))]
    {
        stripped.to_owned()
    }
}

fn is_protected_branch(branch: &str) -> bool {
    matches!(branch.trim(), "main" | "master" | "HEAD")
}

async fn resolve_default_base_ref(root: &Path) -> Option<String> {
    for candidate in ["origin/main", "main", "origin/master", "master"] {
        if let Ok(out) = run_git(root, &["rev-parse", "--verify", "--quiet", candidate]).await
            && out.status.success()
        {
            return Some(candidate.to_owned());
        }
    }
    None
}

async fn inspect_dirty_status(wt_path: &Path) -> (bool, usize, Vec<String>) {
    let Ok(out) = run_git(
        wt_path,
        &["status", "--porcelain=v1", "--untracked-files=all"],
    )
    .await
    else {
        return (false, 0, Vec::new());
    };
    if !out.status.success() {
        return (false, 0, Vec::new());
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut total = 0usize;
    let mut preview = Vec::new();
    for line in stdout.lines() {
        if line.trim().is_empty() {
            continue;
        }
        total = total.saturating_add(1);
        if preview.len() < MAX_DIRTY_PREVIEW_FILES {
            preview.push(line.trim().to_owned());
        }
    }
    (total > 0, total, preview)
}

async fn inspect_last_commit(wt_path: &Path) -> (String, String) {
    let Ok(out) = run_git(wt_path, &["log", "-1", "--format=%s%x1f%cr"]).await else {
        return (String::new(), String::new());
    };
    if !out.status.success() {
        return (String::new(), String::new());
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let trimmed = text.trim();
    if let Some((subject, age)) = trimmed.split_once('\x1f') {
        (subject.trim().to_owned(), age.trim().to_owned())
    } else {
        (trimmed.to_owned(), String::new())
    }
}

async fn is_commit_merged(root: &Path, head_sha: &str, base_ref: Option<&str>) -> bool {
    let Some(base) = base_ref else {
        return false;
    };
    if head_sha.trim().is_empty() {
        return false;
    }
    let Ok(out) = run_git(root, &["merge-base", "--is-ancestor", head_sha, base]).await else {
        return false;
    };
    out.status.success()
}

pub async fn list_git_worktrees(root: &Path) -> Result<Vec<WorktreeInfo>, String> {
    let out = run_git(root, &["worktree", "list", "--porcelain"]).await?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        return Err(if stderr.is_empty() {
            "directory is not a git repository".to_owned()
        } else {
            stderr
        });
    }

    let raw_entries = parse_worktree_porcelain(&String::from_utf8_lossy(&out.stdout));
    let base_ref = resolve_default_base_ref(root).await;
    let mut results = Vec::with_capacity(raw_entries.len());

    for (idx, entry) in raw_entries.into_iter().enumerate() {
        let is_main = idx == 0;
        let wt_path = PathBuf::from(&entry.path);
        let exists = wt_path.is_dir();

        let (is_dirty, dirty_count, dirty_files) = if exists {
            inspect_dirty_status(&wt_path).await
        } else {
            (false, 0, Vec::new())
        };

        let (last_commit_subject, last_commit_age) = if exists {
            inspect_last_commit(&wt_path).await
        } else {
            (String::new(), String::new())
        };

        let merged_into_main = if is_main {
            true
        } else {
            is_commit_merged(root, &entry.head_sha, base_ref.as_deref()).await
        };

        let category = categorize_worktree(
            is_main,
            exists,
            entry.is_prunable,
            is_dirty,
            merged_into_main,
        )
        .to_owned();

        results.push(WorktreeInfo {
            path: entry.path,
            branch: entry.branch,
            head_sha: entry.head_sha,
            is_main,
            is_detached: entry.is_detached,
            is_prunable: entry.is_prunable,
            is_locked: entry.is_locked,
            exists,
            is_dirty,
            dirty_count,
            dirty_files,
            merged_into_main,
            category,
            last_commit_subject,
            last_commit_age,
        });
    }

    Ok(results)
}

pub async fn remove_git_worktree(
    root: &Path,
    target_path: &str,
    force: bool,
    delete_branch: bool,
) -> Result<String, String> {
    let entries = list_git_worktrees(root).await?;
    let target_key = normalize_path_key(target_path);
    let matched = entries
        .into_iter()
        .find(|e| normalize_path_key(&e.path) == target_key)
        .ok_or_else(|| format!("worktree `{target_path}` is not registered in this repository"))?;

    if matched.is_main {
        return Err("cannot remove the main repository worktree".to_owned());
    }
    if matched.is_dirty && !force {
        return Err(
            "worktree has uncommitted changes; pass force=true to discard and remove".to_owned(),
        );
    }

    let mut args = vec!["-c", "status.showUntrackedFiles=all", "worktree", "remove"];
    if force {
        args.push("--force");
    }
    args.push(&matched.path);

    let out = run_git(root, &args).await?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        return Err(if stderr.is_empty() {
            format!("failed to remove worktree `{}`", matched.path)
        } else {
            stderr
        });
    }

    let mut summary = format!("Removed worktree {}", matched.path);
    if delete_branch
        && let Some(branch) = matched.branch.as_deref()
        && !is_protected_branch(branch)
    {
        let flag = if force { "-D" } else { "-d" };
        if let Ok(b_out) = run_git(root, &["branch", flag, branch]).await
            && b_out.status.success()
        {
            let _ = write!(summary, " and deleted branch {branch}");
        }
    }

    Ok(summary)
}

pub async fn prune_git_worktrees(root: &Path) -> Result<String, String> {
    let out = run_git(root, &["worktree", "prune", "-v"]).await?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        return Err(if stderr.is_empty() {
            "git worktree prune failed".to_owned()
        } else {
            stderr
        });
    }
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let trimmed = combined.trim().to_owned();
    if trimmed.is_empty() {
        Ok("No stale worktree references to prune.".to_owned())
    } else {
        Ok(trimmed)
    }
}

async fn remove_merged_worktree_verified(
    root: &Path,
    target_path: &str,
    expected_head_sha: &str,
    delete_branch: bool,
) -> Result<String, String> {
    let entries = list_git_worktrees(root).await?;
    let target_key = normalize_path_key(target_path);
    let matched = entries
        .into_iter()
        .find(|e| normalize_path_key(&e.path) == target_key)
        .ok_or_else(|| format!("worktree `{target_path}` is no longer registered"))?;

    if matched.is_main {
        return Err("cannot remove the main repository worktree".to_owned());
    }
    if matched.head_sha != expected_head_sha {
        return Err("worktree HEAD changed during cleanup; skipping".to_owned());
    }
    if matched.category != "merged_clean" {
        return Err("worktree is no longer merged and clean; skipping".to_owned());
    }

    remove_git_worktree(root, &matched.path, false, delete_branch).await
}

pub async fn cleanup_merged_worktrees(
    root: &Path,
    delete_branches: bool,
) -> Result<WorktreeCleanupResult, String> {
    let entries = list_git_worktrees(root).await?;
    let active_key = normalize_path_key(&root.display().to_string());
    let active_canon_key = std::fs::canonicalize(root)
        .ok()
        .map(|p| normalize_path_key(&p.display().to_string()));
    let mut removed = Vec::new();
    let mut failed = Vec::new();

    for entry in entries {
        let entry_key = normalize_path_key(&entry.path);
        let is_active_root = entry_key == active_key
            || active_canon_key
                .as_deref()
                .is_some_and(|ck| ck == entry_key);
        if entry.is_main || is_active_root || entry.category != "merged_clean" {
            continue;
        }
        match remove_merged_worktree_verified(root, &entry.path, &entry.head_sha, delete_branches)
            .await
        {
            Ok(_) => removed.push(entry.path),
            Err(err) => failed.push(format!("{}: {err}", entry.path)),
        }
    }

    let pruned = prune_git_worktrees(root).await.is_ok();
    Ok(WorktreeCleanupResult {
        removed,
        failed,
        pruned,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_porcelain_worktrees() {
        let sample = "\
worktree /workspace/demo-app
HEAD a7298451234567890
branch refs/heads/main

worktree /workspace/demo-app-pr1
HEAD 6a0a30b1234567890
branch refs/heads/swarm/pr1

worktree /workspace/demo-app-stale
HEAD 11111111111111111
detached
prunable gitdir file points to non-existent location
";
        let parsed = parse_worktree_porcelain(sample);
        assert_eq!(parsed.len(), 3);
        assert_eq!(parsed[0].path, "/workspace/demo-app");
        assert_eq!(parsed[0].branch.as_deref(), Some("main"));
        assert!(!parsed[0].is_detached);
        assert_eq!(parsed[1].branch.as_deref(), Some("swarm/pr1"));
        assert!(parsed[2].is_detached);
        assert!(parsed[2].is_prunable);
    }

    #[test]
    fn categorizes_worktree_states_cleanly() {
        assert_eq!(categorize_worktree(true, true, false, true, true), "main");
        assert_eq!(
            categorize_worktree(false, false, false, false, true),
            "prunable"
        );
        assert_eq!(
            categorize_worktree(false, true, true, false, true),
            "prunable"
        );
        assert_eq!(categorize_worktree(false, true, false, true, true), "dirty");
        assert_eq!(
            categorize_worktree(false, true, false, false, true),
            "merged_clean"
        );
        assert_eq!(
            categorize_worktree(false, true, false, false, false),
            "clean"
        );
    }
}
