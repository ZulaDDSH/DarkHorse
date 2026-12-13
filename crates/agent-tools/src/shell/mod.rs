use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::{Duration, Instant};

use agent_core::truncation::{
    DEFAULT_RING_BUFFER_BYTES, OutputRingBuffer, collapse_ansi_and_spinners, truncate_head_tail,
};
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

pub const DEFAULT_SHELL_TIMEOUT_MS: u64 = 30_000;
const MAX_CAPTURE_BYTES_PER_STREAM: usize = DEFAULT_RING_BUFFER_BYTES;

#[derive(Debug, Clone)]
pub struct ShellExecTool {
    default_timeout_ms: u64,
    max_bytes: usize,
    max_lines: usize,
}

impl Default for ShellExecTool {
    fn default() -> Self {
        Self::new()
    }
}

impl ShellExecTool {
    pub const fn new() -> Self {
        Self {
            default_timeout_ms: DEFAULT_SHELL_TIMEOUT_MS,
            max_bytes: DEFAULT_MAX_BYTES,
            max_lines: DEFAULT_MAX_LINES,
        }
    }

    pub const fn with_limits(default_timeout_ms: u64, max_bytes: usize, max_lines: usize) -> Self {
        Self {
            default_timeout_ms,
            max_bytes,
            max_lines,
        }
    }
}

#[derive(Debug, Deserialize)]
struct ShellExecInput {
    command: String,
    #[serde(default)]
    cwd: Option<String>,
    #[serde(default)]
    timeout_ms: Option<u64>,
    #[serde(default)]
    env: BTreeMap<String, String>,
    #[serde(default)]
    max_bytes: Option<usize>,
    #[serde(default)]
    max_lines: Option<usize>,
}

async fn read_bounded<R: AsyncRead + Unpin>(
    mut reader: R,
    cap: usize,
    spill_path: PathBuf,
) -> Result<(Vec<u8>, bool), std::io::Error> {
    let mut ring = OutputRingBuffer::with_spill_path(cap, spill_path);
    let mut chunk = [0u8; 8192];

    loop {
        let n = reader.read(&mut chunk).await?;
        if n == 0 {
            break;
        }
        ring.push(&chunk[..n]);
    }

    let (bytes, overflowed, _spilled) = ring.finish_bytes();
    Ok((bytes, overflowed))
}

fn spawn_bounded_pipe_reader<R: AsyncRead + Unpin + Send + 'static>(
    pipe: Option<R>,
    spill_path: PathBuf,
) -> tokio::task::JoinHandle<Result<(Vec<u8>, bool), std::io::Error>> {
    tokio::spawn(async move {
        match pipe {
            Some(pipe) => read_bounded(pipe, MAX_CAPTURE_BYTES_PER_STREAM, spill_path).await,
            None => Ok((Vec::new(), false)),
        }
    })
}

async fn join_reader_task(
    handle: tokio::task::JoinHandle<Result<(Vec<u8>, bool), std::io::Error>>,
    tool_name: &str,
    stream_name: &str,
) -> Result<(Vec<u8>, bool), CoreError> {
    match handle.await {
        Ok(Ok(pair)) => Ok(pair),
        Ok(Err(err)) => Err(ToolsError::Io(err).into_core_error(tool_name)),
        Err(err) => Err(CoreError::ToolExecution {
            tool: tool_name.to_owned(),
            message: format!("{stream_name} reader task failed: {err}"),
        }),
    }
}

fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

#[async_trait]
impl Tool for ShellExecTool {
    fn name(&self) -> &'static str {
        "shell_exec"
    }

    fn description(&self) -> &'static str {
        "Execute a shell command inside the workspace with a hard timeout and bounded stdout/stderr capture."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "command": { "type": "string", "description": "Shell command string to execute." },
                "cwd": { "type": "string", "description": "Optional working directory inside the workspace." },
                "timeout_ms": { "type": "integer", "minimum": 1, "description": "Hard timeout in milliseconds." },
                "env": {
                    "type": "object",
                    "additionalProperties": { "type": "string" },
                    "description": "Optional environment variables to inject."
                },
                "max_bytes": { "type": "integer", "minimum": 1 },
                "max_lines": { "type": "integer", "minimum": 1 }
            },
            "required": ["command"]
        })
    }

    fn approval_kind(&self) -> Option<ApprovalKind> {
        Some(ApprovalKind::ShellCommand)
    }

    async fn execute(
        &self,
        input: Value,
        ctx: &ToolContext,
    ) -> Result<ToolOutputEnvelope, CoreError> {
        let started = Instant::now();
        let params: ShellExecInput = serde_json::from_value(input).map_err(|err| {
            ToolsError::InvalidInput(err.to_string()).into_core_error(self.name())
        })?;

        if params.command.trim().is_empty() {
            return Err(
                ToolsError::InvalidInput("command cannot be empty".to_owned())
                    .into_core_error(self.name()),
            );
        }

        let cwd = match params.cwd.as_deref() {
            Some(sub) => resolve_workspace_path(&ctx.workspace_dir, sub)
                .map_err(|err| err.into_core_error(self.name()))?,
            None => ctx.workspace_dir.clone(),
        };

        let ctx_timeout_ms = u64::try_from(ctx.timeout.as_millis()).unwrap_or(u64::MAX);
        // The tool timeout must never exceed the policy timeout of the tool context.
        let timeout_ms = params
            .timeout_ms
            .unwrap_or(self.default_timeout_ms)
            .min(ctx_timeout_ms)
            .max(1);
        let deadline = Duration::from_millis(timeout_ms);

        let worker_permit = crate::process::acquire_worker_permit().await;

        let mut cmd = build_shell_command(&params.command);
        cmd.current_dir(&cwd)
            .envs(&params.env)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        let mut child = cmd
            .spawn()
            .map_err(|err| ToolsError::Io(err).into_core_error(self.name()))?;
        let mut proc_guard = crate::process::ProcessTreeGuard::new(child.id(), worker_permit);

        let stdout_pipe = child.stdout.take();
        let stderr_pipe = child.stderr.take();
        let artifact_dir = ctx.workspace_dir.join(".darkhorse").join("artifacts");
        let run_id = uuid::Uuid::new_v4().simple().to_string();
        let stdout_spill = artifact_dir.join(format!("shell-{run_id}-stdout.log"));
        let stderr_spill = artifact_dir.join(format!("shell-{run_id}-stderr.log"));

        let stdout_task = spawn_bounded_pipe_reader(stdout_pipe, stdout_spill);
        let stderr_task = spawn_bounded_pipe_reader(stderr_pipe, stderr_spill);

        let status = match timeout(deadline, child.wait()).await {
            Ok(Ok(status)) => {
                proc_guard.disarm();
                status
            }
            Ok(Err(err)) => {
                if let Some(pid) = child.id() {
                    crate::process::kill_process_tree(pid);
                }
                proc_guard.disarm();
                stdout_task.abort();
                stderr_task.abort();
                return Err(ToolsError::Io(err).into_core_error(self.name()));
            }
            Err(_) => {
                if let Some(pid) = child.id() {
                    crate::process::kill_process_tree(pid);
                }
                let _ = child.kill().await;
                let _ = child.wait().await;
                proc_guard.disarm();
                stdout_task.abort();
                stderr_task.abort();
                return Err(ToolsError::Timeout {
                    command: params.command,
                    timeout_ms,
                }
                .into_core_error(self.name()));
            }
        };

        let (stdout_bytes, stdout_overflow) =
            join_reader_task(stdout_task, self.name(), "stdout").await?;
        let (stderr_bytes, stderr_overflow) =
            join_reader_task(stderr_task, self.name(), "stderr").await?;

        let stdout_raw = String::from_utf8_lossy(&stdout_bytes);
        let stderr_raw = String::from_utf8_lossy(&stderr_bytes);
        let stdout_str = collapse_ansi_and_spinners(&stdout_raw);
        let stderr_str = collapse_ansi_and_spinners(&stderr_raw);

        let max_bytes = params.max_bytes.unwrap_or(self.max_bytes).max(1);
        let max_lines = params.max_lines.unwrap_or(self.max_lines).max(1);

        let out_trunc = truncate_head_tail(&stdout_str, max_bytes, max_lines);
        let err_trunc = truncate_head_tail(&stderr_str, max_bytes, max_lines);

        Ok(ToolOutputEnvelope {
            exit_code: status.code(),
            duration_ms: elapsed_ms(started),
            truncated: stdout_overflow
                || stderr_overflow
                || out_trunc.truncated
                || err_trunc.truncated,
            total_bytes: out_trunc.total_bytes.saturating_add(err_trunc.total_bytes),
            total_lines: out_trunc.total_lines.saturating_add(err_trunc.total_lines),
            stdout: out_trunc.content,
            stderr: err_trunc.content,
        })
    }
}

#[cfg(windows)]
fn build_shell_command(command: &str) -> Command {
    let mut cmd = Command::new("cmd");
    cmd.args(["/C", command]);
    cmd.creation_flags(0x0800_0000);
    cmd
}

#[cfg(not(windows))]
fn build_shell_command(command: &str) -> Command {
    let mut cmd = Command::new("sh");
    cmd.args(["-c", command]);
    cmd
}
