use std::path::PathBuf;
use std::process::Stdio;

use agent_core::truncation::{DEFAULT_RING_BUFFER_BYTES, OutputRingBuffer};
use async_trait::async_trait;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;
use tokio::time::timeout;

use crate::error::ToolsError;
use crate::shell::backend::{ExecutionBackend, ShellExecRequest, ShellRawOutput};

const MAX_CAPTURE_BYTES_PER_STREAM: usize = DEFAULT_RING_BUFFER_BYTES;

#[derive(Debug, Default, Clone, Copy)]
pub struct LocalBackend;

#[async_trait]
impl ExecutionBackend for LocalBackend {
    fn name(&self) -> &'static str {
        "local"
    }

    async fn execute(&self, req: &ShellExecRequest) -> Result<ShellRawOutput, ToolsError> {
        let mut cmd = build_local_command(&req.command);
        cmd.current_dir(&req.cwd).envs(&req.env);
        run_bounded_command(cmd, req).await
    }
}

pub(crate) async fn run_bounded_command(
    mut cmd: Command,
    req: &ShellExecRequest,
) -> Result<ShellRawOutput, ToolsError> {
    let worker_permit = crate::process::acquire_worker_permit().await;

    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let mut child = cmd.spawn().map_err(ToolsError::Io)?;
    let mut proc_guard = crate::process::ProcessTreeGuard::new(child.id(), worker_permit);

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let artifact_dir = req.workspace_dir.join(".darkhorse").join("artifacts");
    let run_id = uuid::Uuid::new_v4().simple().to_string();
    let stdout_spill = artifact_dir.join(format!("shell-{run_id}-stdout.log"));
    let stderr_spill = artifact_dir.join(format!("shell-{run_id}-stderr.log"));

    let stdout_task = spawn_bounded_pipe_reader(stdout_pipe, stdout_spill);
    let stderr_task = spawn_bounded_pipe_reader(stderr_pipe, stderr_spill);

    let status = match timeout(req.timeout, child.wait()).await {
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
            return Err(ToolsError::Io(err));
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
            let timeout_ms = u64::try_from(req.timeout.as_millis()).unwrap_or(u64::MAX);
            return Err(ToolsError::Timeout {
                command: req.command.clone(),
                timeout_ms,
            });
        }
    };

    let (stdout, stdout_overflow) = join_reader_task(stdout_task).await?;
    let (stderr, stderr_overflow) = join_reader_task(stderr_task).await?;

    Ok(ShellRawOutput {
        exit_code: status.code(),
        stdout,
        stderr,
        stdout_overflow,
        stderr_overflow,
    })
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
) -> Result<(Vec<u8>, bool), ToolsError> {
    match handle.await {
        Ok(Ok(pair)) => Ok(pair),
        Ok(Err(err)) => Err(ToolsError::Io(err)),
        Err(err) => Err(ToolsError::InvalidInput(format!(
            "pipe reader task failed: {err}"
        ))),
    }
}

#[cfg(windows)]
fn build_local_command(command: &str) -> Command {
    let mut cmd = Command::new("cmd");
    cmd.args(["/C", command]);
    cmd.creation_flags(0x0800_0000);
    cmd
}

#[cfg(not(windows))]
fn build_local_command(command: &str) -> Command {
    let mut cmd = Command::new("sh");
    cmd.args(["-c", command]);
    cmd
}
