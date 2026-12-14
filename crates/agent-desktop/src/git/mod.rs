pub mod worktrees;

pub use worktrees::{
    WorktreeCleanupResult, WorktreeInfo, cleanup_merged_worktrees, list_git_worktrees,
    prune_git_worktrees, remove_git_worktree,
};

use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use tokio::process::Command;

pub const MAX_WORKSPACE_DIFF_FILES: usize = 200;
pub const MAX_DIFF_BYTES_PER_FILE: usize = 65_536;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceDiffFile {
    pub path: String,
    pub status: String,
    pub staged: bool,
    pub untracked: bool,
    pub additions: usize,
    pub deletions: usize,
    pub unified_diff: String,
}

pub fn resolve_workspace_root(
    explicit: Option<&str>,
    fallback: Option<&str>,
) -> Result<PathBuf, String> {
    let raw = explicit
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| fallback.map(str::trim).filter(|s| !s.is_empty()))
        .ok_or_else(|| "no workspace directory is configured for git diff operations".to_owned())?;

    let path = PathBuf::from(raw);
    if !path.is_dir() {
        return Err(format!("workspace path `{raw}` is not a directory"));
    }
    Ok(path)
}

pub fn validate_relative_path(raw: &str) -> Result<PathBuf, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("file path must not be empty".to_owned());
    }
    let path = PathBuf::from(trimmed);
    if path.is_absolute() {
        return Err(format!(
            "file path `{trimmed}` must be relative to workspace"
        ));
    }
    for component in path.components() {
        match component {
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(format!("file path `{trimmed}` escapes workspace boundary"));
            }
            Component::CurDir | Component::Normal(_) => {}
        }
    }
    Ok(path)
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

async fn ensure_git_repo(root: &Path) -> Result<(), String> {
    let output = run_git(root, &["rev-parse", "--is-inside-work-tree"]).await?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        let detail = if stderr.is_empty() {
            "directory is not inside a git work tree".to_owned()
        } else {
            stderr
        };
        return Err(format!(
            "git diff unavailable in `{}`: {detail}",
            root.display()
        ));
    }
    Ok(())
}

fn parse_porcelain_line(line: &str) -> Option<(char, char, String)> {
    if line.len() < 4 {
        return None;
    }
    let mut chars = line.chars();
    let index_status = chars.next()?;
    let worktree_status = chars.next()?;
    let rest = line.get(3..)?.trim();
    if rest.is_empty() {
        return None;
    }
    let raw_path = rest.rsplit_once(" -> ").map_or(rest, |(_, dst)| dst);
    let cleaned = raw_path
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(raw_path);
    Some((index_status, worktree_status, cleaned.to_owned()))
}

fn truncate_utf8(input: &str, max_bytes: usize) -> String {
    if input.len() <= max_bytes {
        return input.to_owned();
    }
    let mut end = max_bytes;
    while end > 0 && !input.is_char_boundary(end) {
        end -= 1;
    }
    let mut out = input[..end].to_owned();
    out.push_str("\n... [diff truncated]");
    out
}

fn count_diff_lines(diff: &str) -> (usize, usize) {
    let mut additions = 0usize;
    let mut deletions = 0usize;
    for line in diff.lines() {
        if line.starts_with("+++") || line.starts_with("---") {
            continue;
        }
        if line.starts_with('+') {
            additions = additions.saturating_add(1);
        } else if line.starts_with('-') {
            deletions = deletions.saturating_add(1);
        }
    }
    (additions, deletions)
}

fn status_label(index_status: char, worktree_status: char) -> (String, bool, bool) {
    if index_status == '?' && worktree_status == '?' {
        return ("untracked".to_owned(), false, true);
    }
    let staged = index_status != ' ' && index_status != '?';
    let code = if worktree_status == ' ' {
        index_status
    } else {
        worktree_status
    };
    let label = match code {
        'A' => "added",
        'D' => "deleted",
        'R' => "renamed",
        'C' => "copied",
        'U' => "conflicted",
        _ => "modified",
    };
    (label.to_owned(), staged, false)
}

async fn build_untracked_diff(root: &Path, relative_path: &str) -> (String, usize) {
    let full = root.join(relative_path);
    match tokio::fs::read(&full).await {
        Ok(bytes) => {
            let text = String::from_utf8_lossy(&bytes);
            let mut diff = format!("--- /dev/null\n+++ b/{relative_path}\n");
            let mut count = 0usize;
            for line in text.lines() {
                if diff.len() >= MAX_DIFF_BYTES_PER_FILE {
                    diff.push_str("... [diff truncated]\n");
                    break;
                }
                diff.push('+');
                diff.push_str(line);
                diff.push('\n');
                count = count.saturating_add(1);
            }
            (truncate_utf8(&diff, MAX_DIFF_BYTES_PER_FILE), count)
        }
        Err(err) => (format!("(unable to read untracked file: {err})"), 0),
    }
}

pub async fn list_workspace_diffs(root: &Path) -> Result<Vec<WorkspaceDiffFile>, String> {
    ensure_git_repo(root).await?;

    let status_out = run_git(root, &["status", "--porcelain=v1", "-uall"]).await?;
    if !status_out.status.success() {
        let stderr = String::from_utf8_lossy(&status_out.stderr)
            .trim()
            .to_owned();
        return Err(format!("git status failed: {stderr}"));
    }

    let stdout = String::from_utf8_lossy(&status_out.stdout);
    let mut entries = Vec::new();

    for line in stdout.lines().take(MAX_WORKSPACE_DIFF_FILES) {
        let Some((index_ch, worktree_ch, rel_path)) = parse_porcelain_line(line) else {
            continue;
        };
        let (status, staged, untracked) = status_label(index_ch, worktree_ch);

        let (unified_diff, additions, deletions) = if untracked {
            let (diff, adds) = build_untracked_diff(root, &rel_path).await;
            (diff, adds, 0)
        } else {
            let mut diff_out = run_git(root, &["diff", "--", &rel_path]).await?;
            if diff_out.stdout.is_empty() && staged {
                diff_out = run_git(root, &["diff", "--cached", "--", &rel_path]).await?;
            }
            let raw_diff = String::from_utf8_lossy(&diff_out.stdout);
            let bounded = truncate_utf8(&raw_diff, MAX_DIFF_BYTES_PER_FILE);
            let (adds, dels) = count_diff_lines(&bounded);
            (bounded, adds, dels)
        };

        entries.push(WorkspaceDiffFile {
            path: rel_path,
            status,
            staged,
            untracked,
            additions,
            deletions,
            unified_diff,
        });
    }

    Ok(entries)
}

pub async fn accept_workspace_file(root: &Path, relative_path: &str) -> Result<String, String> {
    ensure_git_repo(root).await?;
    let _ = validate_relative_path(relative_path)?;

    let out = run_git(root, &["add", "--", relative_path]).await?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        return Err(format!("git add failed for `{relative_path}`: {stderr}"));
    }
    Ok(format!("Accepted (staged) `{relative_path}`"))
}

pub async fn revert_workspace_file(
    root: &Path,
    relative_path: &str,
    untracked: bool,
) -> Result<String, String> {
    ensure_git_repo(root).await?;
    let _ = validate_relative_path(relative_path)?;

    if untracked {
        let out = run_git(root, &["clean", "-f", "--", relative_path]).await?;
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
            return Err(format!(
                "git clean failed for untracked file `{relative_path}`: {stderr}"
            ));
        }
        return Ok(format!("Reverted (removed untracked) `{relative_path}`"));
    }

    let head_spec = format!("HEAD:{relative_path}");
    let in_head = run_git(root, &["cat-file", "-e", &head_spec]).await?;
    if in_head.status.success() {
        let restore = run_git(
            root,
            &["restore", "--staged", "--worktree", "--", relative_path],
        )
        .await?;
        if !restore.status.success() {
            let checkout = run_git(root, &["checkout", "HEAD", "--", relative_path]).await?;
            if !checkout.status.success() {
                let stderr = String::from_utf8_lossy(&checkout.stderr).trim().to_owned();
                return Err(format!("git revert failed for `{relative_path}`: {stderr}"));
            }
        }
    } else {
        let reset = run_git(root, &["reset", "--", relative_path]).await?;
        if !reset.status.success() {
            let stderr = String::from_utf8_lossy(&reset.stderr).trim().to_owned();
            return Err(format!("git reset failed for `{relative_path}`: {stderr}"));
        }
        let clean = run_git(root, &["clean", "-f", "--", relative_path]).await?;
        if !clean.status.success() {
            let stderr = String::from_utf8_lossy(&clean.stderr).trim().to_owned();
            return Err(format!("git clean failed for `{relative_path}`: {stderr}"));
        }
    }

    Ok(format!("Reverted `{relative_path}`"))
}

const SKIP_DIRS: &[&str] = &[
    ".git",
    "target",
    "node_modules",
    "dist",
    ".next",
    ".turbo",
    ".venv",
    "__pycache__",
];

const MAX_WORKSPACE_FILES: usize = 300;

pub fn list_workspace_files(root: &Path, query: Option<&str>) -> Result<Vec<String>, String> {
    if !root.is_dir() {
        return Err(format!("workspace directory not found: {}", root.display()));
    }
    let q = query.unwrap_or_default().trim().to_ascii_lowercase();
    let mut results = Vec::new();
    let mut stack = vec![root.to_path_buf()];

    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut children: Vec<std::path::PathBuf> = entries.flatten().map(|e| e.path()).collect();
        children.sort();

        for path in children {
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let is_dir = path.is_dir();
            if is_dir && SKIP_DIRS.iter().any(|skip| skip.eq_ignore_ascii_case(name)) {
                continue;
            }
            let Ok(rel) = path.strip_prefix(root) else {
                continue;
            };
            let mut rel_str = rel.to_string_lossy().replace('\\', "/");
            if is_dir {
                rel_str.push('/');
            }
            if q.is_empty() || rel_str.to_ascii_lowercase().contains(&q) {
                results.push(rel_str);
                if results.len() >= MAX_WORKSPACE_FILES {
                    return Ok(results);
                }
            }
            if is_dir {
                stack.push(path);
            }
        }
    }

    Ok(results)
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    async fn git_ok(root: &Path, args: &[&str]) {
        let out = run_git(root, args).await.expect("run git");
        assert!(
            out.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
    }

    #[tokio::test]
    async fn rejects_non_git_directory() {
        let dir = TempDir::new().expect("tempdir");
        let err = list_workspace_diffs(dir.path())
            .await
            .expect_err("non-git dir must error");
        assert!(err.contains("git diff unavailable"));
    }

    #[test]
    fn rejects_path_traversal() {
        assert!(validate_relative_path("../outside.txt").is_err());
        assert!(validate_relative_path("").is_err());
        assert!(validate_relative_path("src/lib.rs").is_ok());
    }

    #[tokio::test]
    async fn lists_accepts_and_reverts_modified_and_untracked_files() {
        let dir = TempDir::new().expect("tempdir");
        let root = dir.path();

        git_ok(root, &["init"]).await;
        git_ok(root, &["config", "core.autocrlf", "false"]).await;
        git_ok(root, &["config", "user.email", "test@darkhorse.local"]).await;
        git_ok(root, &["config", "user.name", "DarkHorse Test"]).await;

        std::fs::write(root.join("tracked.txt"), "line1\nline2\n").expect("write base");
        git_ok(root, &["add", "tracked.txt"]).await;
        git_ok(root, &["commit", "-m", "initial"]).await;

        std::fs::write(root.join("tracked.txt"), "line1\nline2-edited\nline3\n")
            .expect("edit tracked");
        std::fs::write(root.join("new_file.txt"), "hello\n").expect("write untracked");

        let diffs = list_workspace_diffs(root).await.expect("list diffs");
        assert_eq!(diffs.len(), 2);

        let tracked = diffs
            .iter()
            .find(|d| d.path == "tracked.txt")
            .expect("tracked diff");
        assert_eq!(tracked.status, "modified");
        assert!(!tracked.untracked);
        assert!(tracked.additions >= 2);
        assert!(tracked.deletions >= 1);

        let untracked = diffs
            .iter()
            .find(|d| d.path == "new_file.txt")
            .expect("untracked diff");
        assert!(untracked.untracked);
        assert_eq!(untracked.additions, 1);

        let accept_msg = accept_workspace_file(root, "tracked.txt")
            .await
            .expect("accept tracked");
        assert!(accept_msg.contains("tracked.txt"));

        let after_accept = list_workspace_diffs(root).await.expect("list after accept");
        let staged = after_accept
            .iter()
            .find(|d| d.path == "tracked.txt")
            .expect("staged tracked");
        assert!(staged.staged);

        revert_workspace_file(root, "tracked.txt", false)
            .await
            .expect("revert tracked");
        assert_eq!(
            std::fs::read_to_string(root.join("tracked.txt")).expect("read reverted"),
            "line1\nline2\n"
        );

        revert_workspace_file(root, "new_file.txt", true)
            .await
            .expect("revert untracked");
        assert!(!root.join("new_file.txt").exists());

        let clean = list_workspace_diffs(root).await.expect("list clean");
        assert_eq!(clean.len(), 0);
    }
}
