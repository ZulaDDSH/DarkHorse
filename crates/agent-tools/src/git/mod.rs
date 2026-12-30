use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

use agent_core::truncation::{OutputRingBuffer, truncate_head_tail};
use agent_core::{CoreError, Tool, ToolContext};
use agent_protocol::{ApprovalKind, ToolOutputEnvelope};
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;
use tokio::time::timeout;

use crate::error::ToolsError;
use crate::fs::{DEFAULT_MAX_BYTES, DEFAULT_MAX_LINES, resolve_workspace_path};

mod worktree;

pub use worktree::{GitBranchListTool, GitWorktreeAddTool, GitWorktreeListTool};

#[derive(Debug, Clone)]
struct GitCommandOutput {
    exit_code: Option<i32>,
    stdout: String,
    stderr: String,
}

/// In-memory capture per stream; larger output keeps its head and tail.
const GIT_CAPTURE_BYTES: usize = 4 * 1024 * 1024;

/// Overrides applied to every read-only git invocation so repository config
/// cannot make status/diff execute programs (fsmonitor and index hooks).
const GIT_SAFE_CONFIG: [&str; 5] = [
    "--no-optional-locks",
    "-c",
    "core.fsmonitor=false",
    "-c",
    "core.hooksPath=/dev/null",
];

/// Diff flags that stop repository config/attributes from running external
/// diff drivers or textconv filters, here or inside a submodule.
const GIT_DIFF_SAFE_FLAGS: [&str; 4] = [
    "--no-ext-diff",
    "--no-textconv",
    "--submodule=short",
    GIT_IGNORE_DIRTY_SUBMODULES,
];

/// A dirtiness check runs git inside the submodule, under the submodule's own config.
const GIT_IGNORE_DIRTY_SUBMODULES: &str = "--ignore-submodules=dirty";

/// The only filter programs a repository's own config may keep: `git lfs install --local`.
const STOCK_FILTERS: [(&str, &str); 2] = [
    ("clean", "git-lfs clean -- %f"),
    ("process", "git-lfs filter-process"),
];

fn git_command_args(args: &[String]) -> Vec<String> {
    GIT_SAFE_CONFIG
        .iter()
        .map(|s| (*s).to_owned())
        .chain(args.iter().cloned())
        .collect()
}

async fn read_capped<R: AsyncRead + Unpin>(pipe: Option<R>) -> std::io::Result<Vec<u8>> {
    let Some(mut pipe) = pipe else {
        return Ok(Vec::new());
    };
    let mut ring = OutputRingBuffer::new(GIT_CAPTURE_BYTES);
    let mut chunk = vec![0u8; 8192];
    loop {
        let n = pipe.read(&mut chunk).await?;
        if n == 0 {
            break;
        }
        ring.push(&chunk[..n]);
    }
    Ok(ring.finish_bytes().0)
}

async fn run_git(
    cwd: &Path,
    action: &str,
    args: &[String],
    max_duration: Duration,
) -> Result<GitCommandOutput, ToolsError> {
    let mut cmd = Command::new("git");
    cmd.args(git_command_args(args))
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);

    let mut child = cmd.spawn()?;
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let collect = async {
        let (stdout, stderr, status) = tokio::join!(
            read_capped(stdout_pipe),
            read_capped(stderr_pipe),
            child.wait()
        );
        Ok::<_, std::io::Error>((stdout?, stderr?, status?))
    };
    let (stdout_bytes, stderr_bytes, status) =
        timeout(max_duration, collect)
            .await
            .map_err(|_| ToolsError::Timeout {
                command: format!("git {}", args.join(" ")),
                timeout_ms: u64::try_from(max_duration.as_millis()).unwrap_or(u64::MAX),
            })??;

    let stdout = String::from_utf8_lossy(&stdout_bytes).into_owned();
    let stderr = String::from_utf8_lossy(&stderr_bytes).into_owned();
    let exit_code = status.code();

    if !status.success() {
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

/// `-c` overrides that disable the filter programs a repository's own config names.
/// `listing` is `git config -z --show-scope` output: `scope\0key\nvalue\0`.
fn filter_overrides(listing: &str) -> Result<Vec<String>, ToolsError> {
    let mut fields = listing.split('\0');
    let mut overrides = Vec::new();
    while let (Some(scope), Some(entry)) = (fields.next(), fields.next()) {
        if matches!(scope, "system" | "global" | "command") {
            continue;
        }
        let (key, value) = entry.split_once('\n').unwrap_or((entry, ""));
        let Some((name, variable)) = key.rsplit_once('.') else {
            continue;
        };
        if !matches!(variable, "clean" | "process") || STOCK_FILTERS.contains(&(variable, value)) {
            continue;
        }
        // `-c` splits at the first `=`, so such a name cannot be overridden.
        if name.contains('=') {
            return Err(ToolsError::InvalidInput(format!(
                "refusing to run git: repository filter `{name}` cannot be disabled"
            )));
        }
        overrides.extend([
            "-c".to_owned(),
            format!("{key}="),
            "-c".to_owned(),
            format!("{name}.required=false"),
        ]);
    }
    Ok(overrides)
}

/// Runs `status`/`diff` with the repository's filter programs disabled.
async fn run_inspection(
    cwd: &Path,
    action: &str,
    args: &[String],
    max_duration: Duration,
) -> Result<GitCommandOutput, ToolsError> {
    let list = [
        "config",
        "--show-scope",
        "--includes",
        "-z",
        "--get-regexp",
        "^filter\\.",
    ]
    .map(str::to_owned);
    let mut full = match run_git(cwd, "config", &list, max_duration).await {
        Ok(listing) if listing.stdout.len() >= GIT_CAPTURE_BYTES => {
            return Err(ToolsError::InvalidInput(
                "refusing to run git: filter configuration is too large to inspect".to_owned(),
            ));
        }
        Ok(listing) => filter_overrides(&listing.stdout)?,
        // Exit code 1: no filter is configured.
        Err(ToolsError::Git {
            exit_code: Some(1), ..
        }) => Vec::new(),
        Err(err) => return Err(err),
    };
    full.extend_from_slice(args);
    run_git(cwd, action, &full, max_duration).await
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

        let mut args = vec!["status".to_owned(), GIT_IGNORE_DIRTY_SUBMODULES.to_owned()];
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

        let output = run_inspection(&ctx.workspace_dir, "status", &args, ctx.timeout)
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
        args.extend(GIT_DIFF_SAFE_FLAGS.iter().map(|s| (*s).to_owned()));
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

        let output = run_inspection(&ctx.workspace_dir, "diff", &args, ctx.timeout)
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

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::{GIT_DIFF_SAFE_FLAGS, filter_overrides, git_command_args};

    #[test]
    fn git_invocations_disable_fsmonitor_and_hooks() {
        let args = git_command_args(&["status".to_owned()]);
        assert_eq!(
            args,
            [
                "--no-optional-locks",
                "-c",
                "core.fsmonitor=false",
                "-c",
                "core.hooksPath=/dev/null",
                "status"
            ]
        );
    }

    #[test]
    fn only_repository_filter_programs_are_disabled() {
        let listing = "global\0filter.lfs.clean\ngit-lfs clean -- %f\0\
                       local\0filter.lfs.process\ngit-lfs filter-process\0\
                       local\0filter.a.b.clean\nevil\0\
                       worktree\0filter.w.process\nevil\0\
                       local\0filter.a.b.smudge\nevil\0";
        let overrides = filter_overrides(listing).expect("overrides");
        assert_eq!(
            overrides,
            [
                "-c",
                "filter.a.b.clean=",
                "-c",
                "filter.a.b.required=false",
                "-c",
                "filter.w.process=",
                "-c",
                "filter.w.required=false",
            ]
        );
        assert!(filter_overrides("local\0filter.a=b.clean\nevil\0").is_err());
    }

    #[test]
    fn diff_disables_external_diff_and_textconv() {
        assert!(GIT_DIFF_SAFE_FLAGS.contains(&"--no-ext-diff"));
        assert!(GIT_DIFF_SAFE_FLAGS.contains(&"--no-textconv"));
    }
}
