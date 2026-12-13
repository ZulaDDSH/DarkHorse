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
        let repo_root = resolve_git_repo_root(&root)?;
        let prefix = workspace_prefix(&repo_root, &root)?;
        let files = list_workspace_diffs(&repo_root, &root, prefix.as_deref())?;
        Ok(WorkspaceGitStatusResult { files })
    }

    pub fn workspace_git_diff(
        &self,
        params: &WorkspaceGitDiffParams,
    ) -> Result<WorkspaceGitDiffResult, HarnessError> {
        let root = self.resolve_workspace_root(params.workspace.as_deref())?;
        let repo_root = resolve_git_repo_root(&root)?;
        let prefix = workspace_prefix(&repo_root, &root)?;
        let all = list_workspace_diffs(&repo_root, &root, prefix.as_deref())?;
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
        let relative = validate_literal_relative_path(params.path.trim())?;
        let repo_root = resolve_git_repo_root(&root)?;
        let literal_target = resolve_literal_target(&repo_root, &root, &relative)?;
        if literal_target.is_dir() {
            return Err(HarnessError::PolicyDenied {
                action: "workspace/git_accept".to_owned(),
                reason: format!(
                    "target `{}` is a directory; only single files may be staged",
                    relative.display()
                ),
            });
        }
        let repo_relative = to_repo_relative(&repo_root, &root, &relative)?;
        ensure_scoped_mutation_allowed(
            self,
            &repo_root,
            &literal_target,
            &relative,
            "git add",
            true,
        )?;
        let message = accept_workspace_file(&repo_root, &repo_relative)?;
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
        let relative = validate_literal_relative_path(params.path.trim())?;
        let repo_root = resolve_git_repo_root(&root)?;
        let literal_target = resolve_literal_target(&repo_root, &root, &relative)?;
        if literal_target.is_dir() {
            return Err(HarnessError::PolicyDenied {
                action: "workspace/git_revert".to_owned(),
                reason: format!(
                    "target `{}` is a directory; only single files may be reverted",
                    relative.display()
                ),
            });
        }
        let repo_relative = to_repo_relative(&repo_root, &root, &relative)?;
        ensure_scoped_mutation_allowed(
            self,
            &repo_root,
            &literal_target,
            &relative,
            "git revert",
            params.confirmed,
        )?;
        let message = revert_workspace_file(&repo_root, &repo_relative, params.untracked)?;
        Ok(WorkspaceGitRevertResult {
            message,
            path: relative.to_string_lossy().into_owned(),
            untracked: params.untracked,
        })
    }
}

fn resolve_git_repo_root(root: &Path) -> Result<PathBuf, HarnessError> {
    ensure_git_repo(root)?;
    let output = run_git(root, &["rev-parse", "--show-toplevel"])?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(HarnessError::InvalidState(format!(
            "git top-level unavailable in `{}`: {stderr}",
            root.display()
        )));
    }
    let raw = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if raw.is_empty() {
        return Err(HarnessError::InvalidState(format!(
            "git top-level unavailable in `{}`",
            root.display()
        )));
    }
    let candidate = PathBuf::from(&raw);
    let canonical = std::fs::canonicalize(&candidate).map_err(|err| {
        HarnessError::InvalidState(format!("git top-level `{raw}` is not a directory: {err}"))
    })?;
    if !canonical.is_dir() {
        return Err(HarnessError::InvalidState(format!(
            "git top-level `{raw}` is not a directory"
        )));
    }
    Ok(canonical)
}

fn resolve_literal_target(
    repo_root: &Path,
    workspace_root: &Path,
    relative: &Path,
) -> Result<PathBuf, HarnessError> {
    let rel_to_repo = if repo_root == workspace_root {
        relative.to_path_buf()
    } else if let Ok(stripped) = workspace_root.strip_prefix(repo_root) {
        let mut joined = stripped.to_path_buf();
        joined.push(relative);
        joined
    } else if let Ok(repo_rel) = repo_root.strip_prefix(workspace_root) {
        match relative.strip_prefix(repo_rel) {
            Ok(stripped) => stripped.to_path_buf(),
            Err(_) => {
                return Err(HarnessError::PolicyDenied {
                    action: "workspace/git".to_owned(),
                    reason: format!(
                        "file path `{}` is outside repository root `{}`",
                        relative.display(),
                        repo_root.display()
                    ),
                });
            }
        }
    } else {
        return Err(HarnessError::PolicyDenied {
            action: "workspace/git".to_owned(),
            reason: format!(
                "workspace root `{}` is outside repository root `{}`",
                workspace_root.display(),
                repo_root.display()
            ),
        });
    };
    let candidate = repo_root.join(&rel_to_repo);
    let resolved = if let Ok(path) = std::fs::canonicalize(&candidate) {
        path
    } else {
        let mut existing = candidate.clone();
        let mut suffix = Vec::new();
        while !existing.exists() {
            let Some(name) = existing.file_name().map(std::ffi::OsStr::to_os_string) else {
                return Err(HarnessError::PolicyDenied {
                    action: "workspace/git".to_owned(),
                    reason: format!(
                        "file path `{}` has no existing ancestor",
                        relative.display()
                    ),
                });
            };
            suffix.push(name);
            let Some(parent) = existing.parent().map(std::path::Path::to_path_buf) else {
                return Err(HarnessError::PolicyDenied {
                    action: "workspace/git".to_owned(),
                    reason: format!(
                        "file path `{}` has no existing ancestor",
                        relative.display()
                    ),
                });
            };
            existing = parent;
        }
        let mut resolved = std::fs::canonicalize(&existing).map_err(|err| {
            HarnessError::InvalidState(format!(
                "unable to resolve file path `{}`: {err}",
                relative.display()
            ))
        })?;
        for part in suffix.into_iter().rev() {
            resolved.push(part);
        }
        resolved
    };
    if resolved != repo_root && !resolved.starts_with(repo_root) {
        return Err(HarnessError::PolicyDenied {
            action: "workspace/git".to_owned(),
            reason: format!(
                "file path `{}` escapes repository root `{}`",
                resolved.display(),
                repo_root.display()
            ),
        });
    }
    Ok(resolved)
}

fn scoped_policy_for_repo(
    policy: &crate::policy::PolicyEngine,
    repo_root: &Path,
) -> Result<crate::policy::PolicyEngine, HarnessError> {
    let canonical_root = policy.canonical_root();
    if repo_root != canonical_root
        && !repo_root.starts_with(canonical_root)
        && !canonical_root.starts_with(repo_root)
    {
        return Err(HarnessError::PolicyDenied {
            action: "workspace/git".to_owned(),
            reason: format!(
                "repository root `{}` is disjoint from policy workspace root `{}`",
                repo_root.display(),
                canonical_root.display()
            ),
        });
    }
    if repo_root.starts_with(canonical_root) || repo_root == canonical_root {
        let mut scoped_policy = policy.policy().clone();
        scoped_policy.workspace_root = repo_root.to_path_buf();
        return crate::policy::PolicyEngine::new(scoped_policy).map_err(|err| {
            HarnessError::PolicyDenied {
                action: "workspace/git".to_owned(),
                reason: err.to_string(),
            }
        });
    }
    if canonical_root.starts_with(repo_root) {
        if let Ok(rel) = canonical_root.strip_prefix(repo_root) {
            let mut scoped_policy = policy.policy().clone();
            scoped_policy.workspace_root = canonical_root.to_path_buf();
            let scoped = crate::policy::PolicyEngine::new(scoped_policy).map_err(|err| {
                HarnessError::PolicyDenied {
                    action: "workspace/git".to_owned(),
                    reason: err.to_string(),
                }
            })?;
            let _ = rel;
            return Ok(scoped);
        }
    }
    let mut scoped_policy = policy.policy().clone();
    scoped_policy.workspace_root = repo_root.to_path_buf();
    crate::policy::PolicyEngine::new(scoped_policy).map_err(|err| HarnessError::PolicyDenied {
        action: "workspace/git".to_owned(),
        reason: err.to_string(),
    })
}

fn ensure_scoped_mutation_allowed(
    runtime: &HarnessRuntime,
    repo_root: &Path,
    literal_target: &Path,
    relative: &Path,
    action: &str,
    confirmed: bool,
) -> Result<(), HarnessError> {
    let _ = relative;
    let scoped = scoped_policy_for_repo(runtime.policy(), repo_root)?;
    match scoped.evaluate_file_write(literal_target) {
        PolicyDecision::Allow => Ok(()),
        PolicyDecision::Deny { reason } => Err(HarnessError::PolicyDenied {
            action: action.to_owned(),
            reason,
        }),
        PolicyDecision::RequireApproval {
            summary, details, ..
        } => {
            if confirmed {
                Ok(())
            } else {
                Err(HarnessError::PolicyDenied {
                    action: action.to_owned(),
                    reason: format!(
                        "approval required for {action} on `{}`: {summary} {details}",
                        literal_target.display()
                    ),
                })
            }
        }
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

pub(crate) fn validate_literal_relative_path(raw: &str) -> Result<PathBuf, HarnessError> {
    if raw.contains(":(") {
        return Err(HarnessError::PolicyDenied {
            action: "workspace/git".to_owned(),
            reason: format!("file path `{raw}` must not use git pathspec magic"),
        });
    }
    validate_relative_path(raw)
}

pub(crate) fn validate_relative_path(raw: &str) -> Result<PathBuf, HarnessError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(HarnessError::InvalidState(
            "file path must not be empty".to_owned(),
        ));
    }
    let path = PathBuf::from(trimmed);
    if path.is_absolute() {
        return Err(HarnessError::PolicyDenied {
            action: "workspace/git".to_owned(),
            reason: format!("file path `{trimmed}` must be relative to workspace"),
        });
    }
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(HarnessError::PolicyDenied {
                    action: "workspace/git".to_owned(),
                    reason: format!("file path `{trimmed}` escapes workspace boundary"),
                });
            }
            Component::CurDir => {}
            Component::Normal(part) => normalized.push(part),
        }
    }
    if normalized.as_os_str().is_empty() {
        return Err(HarnessError::InvalidState(
            "file path must not be empty".to_owned(),
        ));
    }
    Ok(normalized)
}

const GIT_OUTPUT_CAP_BYTES: usize = MAX_DIFF_BYTES_PER_FILE * 32;
const GIT_STATUS_CAP_BYTES: usize = MAX_WORKSPACE_DIFF_FILES * 16_384;

fn read_bounded<R: std::io::Read>(reader: R, cap: usize) -> Result<Vec<u8>, HarnessError> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    let mut reader = reader;
    loop {
        let n = std::io::Read::read(&mut reader, &mut chunk)
            .map_err(|err| HarnessError::InvalidState(format!("failed to execute git: {err}")))?;
        if n == 0 {
            break;
        }
        let remaining = cap.saturating_sub(buf.len());
        if remaining > 0 {
            let take = n.min(remaining);
            buf.extend_from_slice(&chunk[..take]);
        }
    }
    Ok(buf)
}

fn repo_path_to_workspace(repo_rel_path: &str, prefix: Option<&str>) -> Option<String> {
    let Some(prefix) = prefix else {
        return Some(repo_rel_path.to_owned());
    };
    let head = format!("{prefix}/");
    repo_rel_path.strip_prefix(&head).map(str::to_owned)
}

fn run_git(root: &Path, args: &[&str]) -> Result<std::process::Output, HarnessError> {
    run_git_bounded(root, args, GIT_OUTPUT_CAP_BYTES)
}

fn run_git_bounded(
    root: &Path,
    args: &[&str],
    stdout_cap: usize,
) -> Result<std::process::Output, HarnessError> {
    let mut child = Command::new("git")
        .args(args)
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| HarnessError::InvalidState(format!("failed to execute git: {err}")))?;
    let mut stdout_pipe = child.stdout.take();
    let mut stderr_pipe = child.stderr.take();
    let stdout_thread = std::thread::spawn(move || match stdout_pipe.take() {
        Some(pipe) => read_bounded(pipe, stdout_cap),
        None => Ok(Vec::new()),
    });
    let stderr_thread = std::thread::spawn(move || match stderr_pipe.take() {
        Some(pipe) => read_bounded(pipe, GIT_OUTPUT_CAP_BYTES),
        None => Ok(Vec::new()),
    });
    let status = child
        .wait()
        .map_err(|err| HarnessError::InvalidState(format!("failed to execute git: {err}")))?;
    let stdout = stdout_thread.join().map_err(|_| {
        HarnessError::InvalidState("failed to execute git: worker panicked".to_owned())
    })??;
    let stderr = stderr_thread.join().map_err(|_| {
        HarnessError::InvalidState("failed to execute git: worker panicked".to_owned())
    })??;
    Ok(std::process::Output {
        status,
        stdout,
        stderr,
    })
}

fn workspace_prefix(
    repo_root: &Path,
    workspace_root: &Path,
) -> Result<Option<String>, HarnessError> {
    if repo_root == workspace_root {
        return Ok(None);
    }
    if let Ok(stripped) = workspace_root.strip_prefix(repo_root) {
        return Ok(Some(stripped.to_string_lossy().replace('\\', "/")));
    }
    Err(HarnessError::PolicyDenied {
        action: "workspace/git".to_owned(),
        reason: format!(
            "workspace root `{}` is outside repository root `{}`",
            workspace_root.display(),
            repo_root.display()
        ),
    })
}

fn to_repo_relative(
    repo_root: &Path,
    workspace_root: &Path,
    relative: &Path,
) -> Result<PathBuf, HarnessError> {
    if repo_root == workspace_root {
        return Ok(relative.to_path_buf());
    }
    let Ok(stripped) = workspace_root.strip_prefix(repo_root) else {
        return Err(HarnessError::PolicyDenied {
            action: "workspace/git".to_owned(),
            reason: format!(
                "workspace root `{}` is outside repository root `{}`",
                workspace_root.display(),
                repo_root.display()
            ),
        });
    };
    let mut joined = stripped.to_path_buf();
    joined.push(relative);
    Ok(joined)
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

fn parse_porcelain_line(line: &str) -> Option<(char, char, Option<String>, String)> {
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
    if let Some((src, dst)) = rest.rsplit_once(" -> ") {
        Some((
            index_status,
            worktree_status,
            Some(unquote_porcelain_path(src)),
            unquote_porcelain_path(dst),
        ))
    } else {
        Some((
            index_status,
            worktree_status,
            None,
            unquote_porcelain_path(rest),
        ))
    }
}

fn unquote_porcelain_path(raw: &str) -> String {
    let Some(inner) = raw.strip_prefix('"').and_then(|s| s.strip_suffix('"')) else {
        return raw.to_owned();
    };
    let bytes = inner.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] != b'\\' {
            out.push(bytes[i]);
            i += 1;
            continue;
        }
        if i + 1 >= bytes.len() {
            out.push(b'\\');
            break;
        }
        match bytes[i + 1] {
            b'n' => {
                out.push(b'\n');
                i += 2;
            }
            b't' => {
                out.push(b'\t');
                i += 2;
            }
            b'r' => {
                out.push(b'\r');
                i += 2;
            }
            b'\\' => {
                out.push(b'\\');
                i += 2;
            }
            b'"' => {
                out.push(b'"');
                i += 2;
            }
            b'a' => {
                out.push(7);
                i += 2;
            }
            b'b' => {
                out.push(8);
                i += 2;
            }
            b'f' => {
                out.push(12);
                i += 2;
            }
            b'v' => {
                out.push(11);
                i += 2;
            }
            digit @ b'0'..=b'7' => {
                let mut value = u32::from(digit - b'0');
                let mut j = i + 2;
                let mut count = 1usize;
                while count < 3 && j < bytes.len() && (b'0'..=b'7').contains(&bytes[j]) {
                    value = value.saturating_mul(8) + u32::from(bytes[j] - b'0');
                    j += 1;
                    count += 1;
                }
                out.push(value.clamp(0, 255) as u8);
                i = j;
            }
            _ => {
                out.push(b'\\');
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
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

fn read_untracked_bytes(path: &Path) -> std::io::Result<Vec<u8>> {
    use std::io::Read as _;
    let file = std::fs::File::open(path)?;
    let mut buf = Vec::new();
    file.take((MAX_DIFF_BYTES_PER_FILE as u64).saturating_add(1))
        .read_to_end(&mut buf)?;
    Ok(buf)
}

fn build_untracked_diff(root: &Path, relative_path: &str) -> (String, usize) {
    let Some(full) = resolve_contained_untracked_path(root, relative_path) else {
        return (String::new(), 0);
    };
    match read_untracked_bytes(&full) {
        Ok(bytes) => {
            let text = String::from_utf8_lossy(&bytes);
            let marker = "... [diff truncated]\n";
            let budget = MAX_DIFF_BYTES_PER_FILE.saturating_sub(marker.len());
            let mut diff = format!("--- /dev/null\n+++ b/{relative_path}\n");
            let mut count = 0usize;
            let mut truncated = false;
            for line in text.lines() {
                let next_len = diff
                    .len()
                    .saturating_add(1)
                    .saturating_add(line.len())
                    .saturating_add(1);
                if next_len > budget {
                    truncated = true;
                    break;
                }
                diff.push('+');
                diff.push_str(line);
                diff.push('\n');
                count = count.saturating_add(1);
            }
            let bounded = if truncated {
                let mut clipped = truncate_utf8(&diff, budget);
                clipped.push_str(marker);
                clipped
            } else {
                truncate_utf8(&diff, MAX_DIFF_BYTES_PER_FILE)
            };
            (bounded, count)
        }
        Err(err) => (format!("(unable to read untracked file: {err})"), 0),
    }
}

pub(crate) fn list_workspace_diffs(
    repo_root: &Path,
    workspace_root: &Path,
    prefix: Option<&str>,
) -> Result<Vec<WorkspaceDiffFile>, HarnessError> {
    ensure_git_repo(repo_root)?;
    let root = repo_root;
    let status_out = run_git_bounded(
        root,
        &["status", "--porcelain=v1", "-uall"],
        GIT_STATUS_CAP_BYTES,
    )?;
    if !status_out.status.success() {
        let stderr = String::from_utf8_lossy(&status_out.stderr)
            .trim()
            .to_owned();
        return Err(HarnessError::InvalidState(format!(
            "git status failed: {stderr}"
        )));
    }
    let capped = status_out.stdout.len() >= GIT_STATUS_CAP_BYTES;
    let raw_stdout = String::from_utf8_lossy(&status_out.stdout);
    let stdout = if capped && !raw_stdout.ends_with('\n') {
        match raw_stdout.rfind('\n') {
            Some(idx) => &raw_stdout[..idx],
            None => "",
        }
    } else {
        raw_stdout.as_ref()
    };
    let mut entries = Vec::new();
    for line in stdout.lines() {
        if entries.len() >= MAX_WORKSPACE_DIFF_FILES {
            break;
        }
        let Some((index_ch, worktree_ch, old_repo_path, repo_rel_path)) =
            parse_porcelain_line(line)
        else {
            continue;
        };
        let (effective_repo_path, rel_path, force_deleted) =
            if let Some(rel) = repo_path_to_workspace(&repo_rel_path, prefix) {
                (repo_rel_path, rel, false)
            } else if let Some(old_path) = old_repo_path
                && let Some(old_rel) = repo_path_to_workspace(&old_path, prefix)
            {
                (old_path, old_rel, true)
            } else {
                continue;
            };
        if validate_relative_path(&rel_path).is_err()
            || validate_relative_path(&effective_repo_path).is_err()
        {
            continue;
        }
        let (status, staged, untracked) = if force_deleted {
            (agent_protocol::WorkspaceFileStatus::Deleted, true, false)
        } else {
            status_for(index_ch, worktree_ch)
        };
        let literal_spec = format!(":(literal){effective_repo_path}");
        let (unified_diff, additions, deletions) = if untracked {
            if resolve_contained_untracked_path(workspace_root, &rel_path).is_none() {
                continue;
            }
            let (diff, adds) = build_untracked_diff(workspace_root, &rel_path);
            (diff, adds, 0)
        } else {
            let mut diff_out = if force_deleted {
                run_git(root, &["diff", "--cached", "--", &literal_spec])?
            } else {
                run_git(root, &["diff", "--", &literal_spec])?
            };
            if diff_out.stdout.is_empty() && staged && !force_deleted {
                diff_out = run_git(root, &["diff", "--cached", "--", &literal_spec])?;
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
    let rel_str = relative_path.to_string_lossy().replace('\\', "/");
    let literal_spec = format!(":(literal){rel_str}");
    let out = run_git(root, &["add", "--", &literal_spec])?;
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
    let rel_str = relative_path.to_string_lossy().replace('\\', "/");
    let literal_spec = format!(":(literal){rel_str}");
    if untracked {
        let status_check = run_git(root, &["status", "--porcelain=v1", "--", &literal_spec])?;
        let status_text = String::from_utf8_lossy(&status_check.stdout);
        let still_untracked = status_text.lines().any(|line| line.starts_with("?? "));
        if !still_untracked {
            return Err(HarnessError::InvalidState(format!(
                "file `{rel_str}` is no longer untracked; refresh workspace status and retry"
            )));
        }
        let out = run_git(root, &["clean", "-f", "--", &literal_spec])?;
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
        let restore = run_git(
            root,
            &["restore", "--staged", "--worktree", "--", &literal_spec],
        )?;
        if !restore.status.success() {
            let checkout = run_git(root, &["checkout", "HEAD", "--", &literal_spec])?;
            if !checkout.status.success() {
                let stderr = String::from_utf8_lossy(&checkout.stderr).trim().to_owned();
                return Err(HarnessError::InvalidState(format!(
                    "git revert failed for `{rel_str}`: {stderr}"
                )));
            }
        }
    } else {
        let rename_check = run_git(root, &["status", "--porcelain=v1"])?;
        let rename_stdout = String::from_utf8_lossy(&rename_check.stdout);
        let is_staged_rename = rename_stdout.lines().any(|line| {
            parse_porcelain_line(line).is_some_and(|(idx, _, old_opt, dst)| {
                idx == 'R' && old_opt.is_some() && dst == rel_str
            })
        });
        if is_staged_rename {
            return Err(HarnessError::InvalidState(format!(
                "cannot single-file revert staged rename destination `{rel_str}`; unstage or revert the rename as a pair"
            )));
        }
        let reset = run_git(root, &["reset", "--", &literal_spec])?;
        if !reset.status.success() {
            let stderr = String::from_utf8_lossy(&reset.stderr).trim().to_owned();
            return Err(HarnessError::InvalidState(format!(
                "git reset failed for `{rel_str}`: {stderr}"
            )));
        }
        let clean = run_git(root, &["clean", "-f", "--", &literal_spec])?;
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

    #[test]
    fn validates_literal_and_normalized_paths() {
        assert!(validate_literal_relative_path(":(exclude)*.rs").is_err());
        assert!(validate_literal_relative_path("src/[id].tsx").is_ok());
        assert!(validate_literal_relative_path("-notes.txt").is_ok());
        assert_eq!(
            validate_relative_path("./src/lib.rs").ok(),
            Some(PathBuf::from("src/lib.rs"))
        );
        assert!(validate_literal_relative_path("src/lib.rs").is_ok());
    }
}
