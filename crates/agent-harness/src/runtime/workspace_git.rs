use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

use agent_protocol::{
    MAX_DIFF_BYTES_PER_FILE, MAX_WORKSPACE_DIFF_FILES, WorkspaceDiffFile, WorkspaceFileStatus,
    WorkspaceGitAcceptParams, WorkspaceGitAcceptResult, WorkspaceGitDiffParams,
    WorkspaceGitDiffResult, WorkspaceGitRevertParams, WorkspaceGitRevertResult,
    WorkspaceGitStatusParams, WorkspaceGitStatusResult,
};

use crate::error::HarnessError;
use crate::policy::PolicyDecision;
use crate::runtime::HarnessRuntime;

impl HarnessRuntime {
    pub fn resolve_workspace_root(&self, explicit: Option<&str>) -> Result<PathBuf, HarnessError> {
        resolve_workspace_root(&self.config.workspace_dir, explicit)
    }

    pub fn workspace_git_status(
        &self,
        params: &WorkspaceGitStatusParams,
    ) -> Result<WorkspaceGitStatusResult, HarnessError> {
        let root = self.resolve_workspace_root(params.workspace.as_deref())?;
        let files = list_workspace_diffs(&root)?;
        Ok(WorkspaceGitStatusResult { files })
    }

    pub fn workspace_git_diff(
        &self,
        params: &WorkspaceGitDiffParams,
    ) -> Result<WorkspaceGitDiffResult, HarnessError> {
        let root = self.resolve_workspace_root(params.workspace.as_deref())?;
        let all = list_workspace_diffs(&root)?;
        if let Some(raw_path) = params
            .path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let validated = validate_relative_path(raw_path)?;
            let wanted = validated.to_string_lossy().replace('\\', "/");
            let files: Vec<WorkspaceDiffFile> =
                all.into_iter().filter(|file| file.path == wanted).collect();
            return Ok(WorkspaceGitDiffResult {
                files,
                path: Some(wanted),
            });
        }
        Ok(WorkspaceGitDiffResult {
            files: all,
            path: None,
        })
    }

    pub fn workspace_git_accept(
        &self,
        params: &WorkspaceGitAcceptParams,
    ) -> Result<WorkspaceGitAcceptResult, HarnessError> {
        let root = self.resolve_workspace_root(params.workspace.as_deref())?;
        let relative = validate_relative_path(params.path.trim())?;
        ensure_git_mutation_allowed(self, &root, &relative, "git add")?;
        let message = accept_workspace_file(&root, &relative)?;
        Ok(WorkspaceGitAcceptResult {
            message,
            path: relative.to_string_lossy().into_owned(),
        })
    }

    pub fn workspace_git_revert(
        &self,
        params: &WorkspaceGitRevertParams,
    ) -> Result<WorkspaceGitRevertResult, HarnessError> {
        let root = self.resolve_workspace_root(params.workspace.as_deref())?;
        let relative = validate_relative_path(params.path.trim())?;
        ensure_git_mutation_allowed(self, &root, &relative, "git revert")?;
        let message = revert_workspace_file(&root, &relative, params.untracked)?;
        Ok(WorkspaceGitRevertResult {
            message,
            path: relative.to_string_lossy().into_owned(),
            untracked: params.untracked,
        })
    }
}

fn ensure_git_mutation_allowed(
    runtime: &HarnessRuntime,
    workspace_root: &Path,
    relative: &Path,
    action: &str,
) -> Result<(), HarnessError> {
    if runtime.policy().canonical_root() != workspace_root {
        return Err(HarnessError::PolicyDenied {
            action: action.to_owned(),
            reason: format!(
                "workspace root `{}` does not match policy workspace root `{}`",
                workspace_root.display(),
                runtime.policy().canonical_root().display()
            ),
        });
    }
    let target = workspace_root.join(relative);
    match runtime.policy().evaluate_file_write(&target) {
        PolicyDecision::Allow | PolicyDecision::RequireApproval { .. } => Ok(()),
        PolicyDecision::Deny { reason } => Err(HarnessError::PolicyDenied {
            action: action.to_owned(),
            reason,
        }),
    }
}

pub(crate) fn resolve_workspace_root(
    runtime_root: &Path,
    explicit: Option<&str>,
) -> Result<PathBuf, HarnessError> {
    let trimmed = explicit.map(str::trim).filter(|s| !s.is_empty());
    let raw = match trimmed {
        Some(value) => value.to_owned(),
        None => runtime_root.to_string_lossy().into_owned(),
    };
    let candidate = PathBuf::from(&raw);
    let root = if candidate.is_absolute() {
        candidate
    } else {
        runtime_root.join(candidate)
    };
    let canonical_root =
        std::fs::canonicalize(runtime_root).unwrap_or_else(|_| runtime_root.to_path_buf());
    let canonical = std::fs::canonicalize(&root).map_err(|err| {
        HarnessError::InvalidState(format!("workspace path `{raw}` is not a directory: {err}"))
    })?;
    if !canonical.is_dir() {
        return Err(HarnessError::InvalidState(format!(
            "workspace path `{raw}` is not a directory"
        )));
    }
    if canonical != canonical_root && !canonical.starts_with(&canonical_root) {
        return Err(HarnessError::PolicyDenied {
            action: "workspace/git".to_owned(),
            reason: format!(
                "workspace path `{}` escapes harness workspace root `{}`",
                canonical.display(),
                canonical_root.display()
            ),
        });
    }
    Ok(canonical)
}

pub(crate) fn validate_relative_path(raw: &str) -> Result<PathBuf, HarnessError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(HarnessError::InvalidState(
            "file path must not be empty".to_owned(),
        ));
    }
    if trimmed.starts_with('-') {
        return Err(HarnessError::PolicyDenied {
            action: "workspace/git".to_owned(),
            reason: format!("file path `{trimmed}` must not start with '-'"),
        });
    }
    let path = PathBuf::from(trimmed);
    if path.is_absolute() {
        return Err(HarnessError::PolicyDenied {
            action: "workspace/git".to_owned(),
            reason: format!("file path `{trimmed}` must be relative to workspace"),
        });
    }
    for component in path.components() {
        match component {
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(HarnessError::PolicyDenied {
                    action: "workspace/git".to_owned(),
                    reason: format!("file path `{trimmed}` escapes workspace boundary"),
                });
            }
            Component::CurDir | Component::Normal(_) => {}
        }
    }
    Ok(path)
}

fn run_git(root: &Path, args: &[&str]) -> Result<std::process::Output, HarnessError> {
    Command::new("git")
        .args(args)
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|err| HarnessError::InvalidState(format!("failed to execute git: {err}")))
}

fn ensure_git_repo(root: &Path) -> Result<(), HarnessError> {
    let output = run_git(root, &["rev-parse", "--is-inside-work-tree"])?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        let detail = if stderr.is_empty() {
            "directory is not inside a git work tree".to_owned()
        } else {
            stderr
        };
        return Err(HarnessError::InvalidState(format!(
            "git diff unavailable in `{}`: {detail}",
            root.display()
        )));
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

fn status_for(index_status: char, worktree_status: char) -> (WorkspaceFileStatus, bool, bool) {
    if index_status == '?' && worktree_status == '?' {
        return (WorkspaceFileStatus::Untracked, false, true);
    }
    let staged = index_status != ' ' && index_status != '?';
    let code = if worktree_status == ' ' {
        index_status
    } else {
        worktree_status
    };
    let status = match code {
        'A' => WorkspaceFileStatus::Added,
        'D' => WorkspaceFileStatus::Deleted,
        'R' => WorkspaceFileStatus::Renamed,
        'C' => WorkspaceFileStatus::Copied,
        'U' => WorkspaceFileStatus::Conflicted,
        _ => WorkspaceFileStatus::Modified,
    };
    (status, staged, false)
}

fn resolve_contained_untracked_path(root: &Path, relative_path: &str) -> Option<PathBuf> {
    let resolved = agent_tools::resolve_workspace_path(root, relative_path).ok()?;
    let canonical_root = std::fs::canonicalize(root).ok()?;
    if resolved != canonical_root && !resolved.starts_with(&canonical_root) {
        return None;
    }
    if resolved.is_dir() {
        return None;
    }
    Some(resolved)
}

fn build_untracked_diff(root: &Path, relative_path: &str) -> (String, usize) {
    let Some(full) = resolve_contained_untracked_path(root, relative_path) else {
        return (String::new(), 0);
    };
    match std::fs::read(&full) {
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

pub(crate) fn list_workspace_diffs(root: &Path) -> Result<Vec<WorkspaceDiffFile>, HarnessError> {
    ensure_git_repo(root)?;
    let status_out = run_git(root, &["status", "--porcelain=v1", "-uall"])?;
    if !status_out.status.success() {
        let stderr = String::from_utf8_lossy(&status_out.stderr)
            .trim()
            .to_owned();
        return Err(HarnessError::InvalidState(format!(
            "git status failed: {stderr}"
        )));
    }
    let stdout = String::from_utf8_lossy(&status_out.stdout);
    let mut entries = Vec::new();
    for line in stdout.lines().take(MAX_WORKSPACE_DIFF_FILES) {
        let Some((index_ch, worktree_ch, rel_path)) = parse_porcelain_line(line) else {
            continue;
        };
        if validate_relative_path(&rel_path).is_err() {
            continue;
        }
        let (status, staged, untracked) = status_for(index_ch, worktree_ch);
        let (unified_diff, additions, deletions) = if untracked {
            if resolve_contained_untracked_path(root, &rel_path).is_none() {
                continue;
            }
            let (diff, adds) = build_untracked_diff(root, &rel_path);
            (diff, adds, 0)
        } else {
            let mut diff_out = run_git(root, &["diff", "--", &rel_path])?;
            if diff_out.stdout.is_empty() && staged {
                diff_out = run_git(root, &["diff", "--cached", "--", &rel_path])?;
            }
            let raw_diff = String::from_utf8_lossy(&diff_out.stdout);
            let bounded = truncate_utf8(&raw_diff, MAX_DIFF_BYTES_PER_FILE);
            let (adds, dels) = count_diff_lines(&bounded);
            (bounded, adds, dels)
        };
        entries.push(WorkspaceDiffFile {
            path: rel_path.clone(),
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

pub(crate) fn accept_workspace_file(
    root: &Path,
    relative_path: &Path,
) -> Result<String, HarnessError> {
    ensure_git_repo(root)?;
    let rel_str = relative_path.to_string_lossy().into_owned();
    let out = run_git(root, &["add", "--", &rel_str])?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        return Err(HarnessError::InvalidState(format!(
            "git add failed for `{rel_str}`: {stderr}"
        )));
    }
    Ok(format!("Accepted (staged) `{rel_str}`"))
}

pub(crate) fn revert_workspace_file(
    root: &Path,
    relative_path: &Path,
    untracked: bool,
) -> Result<String, HarnessError> {
    ensure_git_repo(root)?;
    let rel_str = relative_path.to_string_lossy().into_owned();
    if untracked {
        let out = run_git(root, &["clean", "-f", "--", &rel_str])?;
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
            return Err(HarnessError::InvalidState(format!(
                "git clean failed for untracked file `{rel_str}`: {stderr}"
            )));
        }
        return Ok(format!("Reverted (removed untracked) `{rel_str}`"));
    }
    let head_spec = format!("HEAD:{rel_str}");
    let in_head = run_git(root, &["cat-file", "-e", &head_spec])?;
    if in_head.status.success() {
        let restore = run_git(root, &["restore", "--staged", "--worktree", "--", &rel_str])?;
        if !restore.status.success() {
            let checkout = run_git(root, &["checkout", "HEAD", "--", &rel_str])?;
            if !checkout.status.success() {
                let stderr = String::from_utf8_lossy(&checkout.stderr).trim().to_owned();
                return Err(HarnessError::InvalidState(format!(
                    "git revert failed for `{rel_str}`: {stderr}"
                )));
            }
        }
    } else {
        let reset = run_git(root, &["reset", "--", &rel_str])?;
        if !reset.status.success() {
            let stderr = String::from_utf8_lossy(&reset.stderr).trim().to_owned();
            return Err(HarnessError::InvalidState(format!(
                "git reset failed for `{rel_str}`: {stderr}"
            )));
        }
        let clean = run_git(root, &["clean", "-f", "--", &rel_str])?;
        if !clean.status.success() {
            let stderr = String::from_utf8_lossy(&clean.stderr).trim().to_owned();
            return Err(HarnessError::InvalidState(format!(
                "git clean failed for `{rel_str}`: {stderr}"
            )));
        }
    }
    Ok(format!("Reverted `{rel_str}`"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_path_traversal() {
        assert!(validate_relative_path("../outside.txt").is_err());
        assert!(validate_relative_path("").is_err());
        assert!(validate_relative_path("src/lib.rs").is_ok());
        assert!(validate_relative_path("/etc/passwd").is_err());
    }
}
