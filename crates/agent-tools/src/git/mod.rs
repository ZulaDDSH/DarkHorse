use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use agent_core::truncation::truncate_head_tail;
use agent_core::{CoreError, Tool, ToolContext};
use agent_protocol::{ApprovalKind, ToolOutputEnvelope};
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::process::Command;
use tokio::time::timeout;

use crate::error::ToolsError;
use crate::fs::{DEFAULT_MAX_BYTES, DEFAULT_MAX_LINES, resolve_workspace_path};

const DEFAULT_GIT_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone)]
struct GitCommandOutput {
    exit_code: Option<i32>,
    stdout: String,
    stderr: String,
}

async fn run_git(
    cwd: &Path,
    action: &str,
    args: &[String],
    max_duration: Duration,
) -> Result<GitCommandOutput, ToolsError> {
    let mut cmd = Command::new("git");
    cmd.args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);

    let child = cmd.spawn()?;
    let output = timeout(max_duration, child.wait_with_output())
        .await
        .map_err(|_| ToolsError::Timeout {
            command: format!("git {}", args.join(" ")),
            timeout_ms: u64::try_from(max_duration.as_millis()).unwrap_or(u64::MAX),
        })??;

    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    let exit_code = output.status.code();

    if !output.status.success() {
        return Err(ToolsError::Git {
            action: action.to_owned(),
            exit_code,
            stderr: stderr.trim().to_owned(),
        });
    }

    Ok(GitCommandOutput {
        exit_code,
        stdout,
        stderr,
    })
}

fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

#[derive(Debug, Clone)]
pub struct GitStatusTool {
    max_bytes: usize,
    max_lines: usize,
}

impl Default for GitStatusTool {
    fn default() -> Self {
        Self::new()
    }
}

impl GitStatusTool {
    pub const fn new() -> Self {
        Self {
            max_bytes: DEFAULT_MAX_BYTES,
            max_lines: DEFAULT_MAX_LINES,
        }
    }
}

#[derive(Debug, Deserialize)]
struct GitStatusInput {
    #[serde(default)]
    short: bool,
    #[serde(default)]
    path: Option<String>,
}

#[async_trait]
impl Tool for GitStatusTool {
    fn name(&self) -> &'static str {
        "git_status"
    }

    fn description(&self) -> &'static str {
        "Inspect git working tree status for the workspace."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "short": { "type": "boolean", "default": false, "description": "Use concise porcelain/short format." },
                "path": { "type": "string", "description": "Optional path inside the workspace to scope status." }
            }
        })
    }

    fn approval_kind(&self) -> Option<ApprovalKind> {
        None
    }

    async fn execute(
        &self,
        input: Value,
        ctx: &ToolContext,
    ) -> Result<ToolOutputEnvelope, CoreError> {
        let started = Instant::now();
        let params: GitStatusInput = if input.is_null() {
            GitStatusInput {
                short: false,
                path: None,
            }
        } else {
            serde_json::from_value(input).map_err(|err| {
                ToolsError::InvalidInput(err.to_string()).into_core_error(self.name())
            })?
        };

        let mut args = vec!["status".to_owned()];
        if params.short {
            args.push("--porcelain=v1".to_owned());
            args.push("-b".to_owned());
        }
        if let Some(ref p) = params.path {
            let _ = resolve_workspace_path(&ctx.workspace_dir, p)
                .map_err(|err| err.into_core_error(self.name()))?;
            args.push("--".to_owned());
            args.push(p.clone());
        }

        let output = run_git(&ctx.workspace_dir, "status", &args, ctx.timeout)
            .await
            .map_err(|err| err.into_core_error(self.name()))?;

        let out_trunc = truncate_head_tail(&output.stdout, self.max_bytes, self.max_lines);
        let err_trunc = truncate_head_tail(&output.stderr, self.max_bytes, self.max_lines);

        Ok(ToolOutputEnvelope {
            exit_code: output.exit_code,
            duration_ms: elapsed_ms(started),
            truncated: out_trunc.truncated || err_trunc.truncated,
            total_bytes: out_trunc.total_bytes.saturating_add(err_trunc.total_bytes),
            total_lines: out_trunc.total_lines.saturating_add(err_trunc.total_lines),
            stdout: out_trunc.content,
            stderr: err_trunc.content,
        })
    }
}

#[derive(Debug, Clone)]
pub struct GitDiffTool {
    max_bytes: usize,
    max_lines: usize,
}

impl Default for GitDiffTool {
    fn default() -> Self {
        Self::new()
    }
}

impl GitDiffTool {
    pub const fn new() -> Self {
        Self {
            max_bytes: DEFAULT_MAX_BYTES,
            max_lines: DEFAULT_MAX_LINES,
        }
    }
}

#[derive(Debug, Deserialize)]
struct GitDiffInput {
    #[serde(default)]
    staged: bool,
    #[serde(default)]
    base: Option<String>,
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    max_bytes: Option<usize>,
    #[serde(default)]
    max_lines: Option<usize>,
}

#[async_trait]
impl Tool for GitDiffTool {
    fn name(&self) -> &'static str {
        "git_diff"
    }

    fn description(&self) -> &'static str {
        "Inspect git diff (unstaged, staged, or against a base ref) inside the workspace."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "staged": { "type": "boolean", "default": false, "description": "Diff staged changes (--cached)." },
                "base": { "type": "string", "description": "Optional git ref/commit to diff against." },
                "path": { "type": "string", "description": "Optional workspace path to scope the diff." },
                "max_bytes": { "type": "integer", "minimum": 1 },
                "max_lines": { "type": "integer", "minimum": 1 }
            }
        })
    }

    fn approval_kind(&self) -> Option<ApprovalKind> {
        None
    }

    async fn execute(
        &self,
        input: Value,
        ctx: &ToolContext,
    ) -> Result<ToolOutputEnvelope, CoreError> {
        let started = Instant::now();
        let params: GitDiffInput = if input.is_null() {
            GitDiffInput {
                staged: false,
                base: None,
                path: None,
                max_bytes: None,
                max_lines: None,
            }
        } else {
            serde_json::from_value(input).map_err(|err| {
                ToolsError::InvalidInput(err.to_string()).into_core_error(self.name())
            })?
        };

        let mut args = vec!["diff".to_owned()];
        if params.staged {
            args.push("--cached".to_owned());
        }
        if let Some(ref base) = params.base {
            if base.starts_with('-') {
                return Err(
                    ToolsError::InvalidInput("base ref cannot start with '-'".to_owned())
                        .into_core_error(self.name()),
                );
            }
            args.push(base.clone());
        }
        if let Some(ref p) = params.path {
            let _ = resolve_workspace_path(&ctx.workspace_dir, p)
                .map_err(|err| err.into_core_error(self.name()))?;
            args.push("--".to_owned());
            args.push(p.clone());
        }

        let output = run_git(&ctx.workspace_dir, "diff", &args, ctx.timeout)
            .await
            .map_err(|err| err.into_core_error(self.name()))?;

        let max_bytes = params.max_bytes.unwrap_or(self.max_bytes).max(1);
        let max_lines = params.max_lines.unwrap_or(self.max_lines).max(1);
        let out_trunc = truncate_head_tail(&output.stdout, max_bytes, max_lines);
        let err_trunc = truncate_head_tail(&output.stderr, max_bytes, max_lines);

        Ok(ToolOutputEnvelope {
            exit_code: output.exit_code,
            duration_ms: elapsed_ms(started),
            truncated: out_trunc.truncated || err_trunc.truncated,
            total_bytes: out_trunc.total_bytes.saturating_add(err_trunc.total_bytes),
            total_lines: out_trunc.total_lines.saturating_add(err_trunc.total_lines),
            stdout: out_trunc.content,
            stderr: err_trunc.content,
        })
    }
}

#[derive(Debug, Clone)]
pub struct GitWorktreeHelper {
    repo_root: PathBuf,
    timeout: Duration,
}

impl GitWorktreeHelper {
    pub fn new(repo_root: PathBuf) -> Self {
        Self {
            repo_root,
            timeout: DEFAULT_GIT_TIMEOUT,
        }
    }

    pub const fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub fn repo_root(&self) -> &Path {
        &self.repo_root
    }

    pub async fn create_worktree(
        &self,
        path: &Path,
        branch: Option<&str>,
        start_point: Option<&str>,
    ) -> Result<PathBuf, ToolsError> {
        let mut args = vec!["worktree".to_owned(), "add".to_owned()];
        if let Some(branch_name) = branch {
            if branch_name.trim().is_empty() || branch_name.starts_with('-') {
                return Err(ToolsError::InvalidInput(
                    "invalid branch name for worktree".to_owned(),
                ));
            }
            args.push("-b".to_owned());
            args.push(branch_name.to_owned());
        } else {
            args.push("--detach".to_owned());
        }

        args.push(path.to_string_lossy().into_owned());
        if let Some(ref_name) = start_point {
            if ref_name.starts_with('-') {
                return Err(ToolsError::InvalidInput(
                    "invalid start_point for worktree".to_owned(),
                ));
            }
            args.push(ref_name.to_owned());
        }

        let _ = run_git(&self.repo_root, "worktree add", &args, self.timeout).await?;
        Ok(path.canonicalize().unwrap_or_else(|_| path.to_path_buf()))
    }

    pub async fn remove_worktree(&self, path: &Path, force: bool) -> Result<(), ToolsError> {
        let mut args = vec!["worktree".to_owned(), "remove".to_owned()];
        if force {
            args.push("--force".to_owned());
        }
        args.push(path.to_string_lossy().into_owned());

        let _ = run_git(&self.repo_root, "worktree remove", &args, self.timeout).await?;
        Ok(())
    }

    pub async fn list_worktrees(&self) -> Result<Vec<PathBuf>, ToolsError> {
        let args = vec![
            "worktree".to_owned(),
            "list".to_owned(),
            "--porcelain".to_owned(),
        ];
        let output = run_git(&self.repo_root, "worktree list", &args, self.timeout).await?;
        let paths = output
            .stdout
            .lines()
            .filter_map(|line| line.strip_prefix("worktree "))
            .map(PathBuf::from)
            .collect();
        Ok(paths)
    }
}
