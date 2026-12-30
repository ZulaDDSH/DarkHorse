use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use agent_core::truncation::{DEFAULT_RING_BUFFER_BYTES, OutputRingBuffer};
use async_trait::async_trait;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;
use tokio::sync::watch;
use tokio::time::{Instant, timeout_at};

use crate::error::ToolsError;
use crate::shell::backend::{ExecutionBackend, ShellExecRequest, ShellRawOutput};

const MAX_CAPTURE_BYTES_PER_STREAM: usize = DEFAULT_RING_BUFFER_BYTES;
/// How long to keep reading output after the shell exits before treating
/// still-open pipes as held by backgrounded descendants.
const READER_GRACE_AFTER_EXIT: Duration = Duration::from_secs(2);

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
    let deadline = Instant::now() + req.timeout;

    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(unix)]
    cmd.process_group(0);

    let mut child = cmd.spawn().map_err(ToolsError::Io)?;
    let pid = child.id();
    let mut proc_guard = crate::process::ProcessTreeGuard::new(pid, worker_permit);

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let artifact_dir = req.workspace_dir.join(".darkhorse").join("artifacts");
    let run_id = uuid::Uuid::new_v4().simple().to_string();
    let stdout_spill = artifact_dir.join(format!("shell-{run_id}-stdout.log"));
    let stderr_spill = artifact_dir.join(format!("shell-{run_id}-stderr.log"));

    let (stop_tx, stop_rx) = watch::channel(false);
    let stdout_task = spawn_bounded_pipe_reader(stdout_pipe, stdout_spill, stop_rx.clone());
    let stderr_task = spawn_bounded_pipe_reader(stderr_pipe, stderr_spill, stop_rx);

    let status = match timeout_at(deadline, child.wait()).await {
        Ok(Ok(status)) => status,
        Ok(Err(err)) => {
            if let Some(pid) = pid {
                crate::process::kill_process_tree_async(pid).await;
            }
            proc_guard.disarm();
            stdout_task.abort();
            stderr_task.abort();
            return Err(ToolsError::Io(err));
        }
        Err(_) => {
            if let Some(pid) = pid {
                crate::process::kill_process_tree_async(pid).await;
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
    // The shell has been reaped; its pid must not be signalled directly from
    // here on, only its process group.
    proc_guard.disarm();

    // Backgrounded descendants (`cmd &`) can keep the pipes open after the
    // shell exits. Give the readers a short grace period, then kill the
    // process group and stop reading so the call (and its worker permit)
    // cannot hang on pipe EOF.
    let grace_deadline = deadline.min(Instant::now() + READER_GRACE_AFTER_EXIT);
    let readers =
        async { tokio::join!(join_reader_task(stdout_task), join_reader_task(stderr_task)) };
    tokio::pin!(readers);
    let (stdout_res, stderr_res) = if let Ok(pair) = timeout_at(grace_deadline, &mut readers).await
    {
        pair
    } else {
        if let Some(pid) = pid {
            crate::process::kill_process_group_async(pid).await;
        }
        let _ = stop_tx.send(true);
        readers.await
    };
    let (stdout, stdout_overflow) = stdout_res?;
    let (stderr, stderr_overflow) = stderr_res?;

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
    mut stop: watch::Receiver<bool>,
) -> Result<(Vec<u8>, bool), std::io::Error> {
    let mut ring = OutputRingBuffer::with_spill_path(cap, spill_path);
    let mut chunk = [0u8; 8192];

    loop {
        let n = tokio::select! {
            read = reader.read(&mut chunk) => read?,
            _ = stop.wait_for(|stopped| *stopped) => break,
        };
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
    stop: watch::Receiver<bool>,
) -> tokio::task::JoinHandle<Result<(Vec<u8>, bool), std::io::Error>> {
    tokio::spawn(async move {
        match pipe {
            Some(pipe) => read_bounded(pipe, MAX_CAPTURE_BYTES_PER_STREAM, spill_path, stop).await,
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
    // Without this cmd resolves a bare program name in the workspace before `PATH`.
    cmd.env("NoDefaultCurrentDirectoryInExePath", "1");
    cmd.creation_flags(0x0800_0000);
    cmd
}

#[cfg(not(windows))]
fn build_local_command(command: &str) -> Command {
    let mut cmd = Command::new("sh");
    cmd.args(["-c", command]);
    cmd
}

#[cfg(all(test, unix))]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod tests {
    use std::collections::BTreeMap;
    use std::time::{Duration, Instant};

    use super::LocalBackend;
    use crate::shell::backend::{ExecutionBackend, ShellExecRequest};

    #[tokio::test]
    async fn backgrounded_grandchild_does_not_hang_the_call() {
        let ws = tempfile::tempdir().expect("ws");
        let req = ShellExecRequest {
            command: "sleep 30 & echo bg=$!".to_owned(),
            workspace_dir: ws.path().to_path_buf(),
            cwd: ws.path().to_path_buf(),
            env: BTreeMap::new(),
            timeout: Duration::from_secs(20),
        };

        let started = Instant::now();
        let out = LocalBackend.execute(&req).await.expect("execute");
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "call took {:?}",
            started.elapsed()
        );
        assert_eq!(out.exit_code, Some(0));
        let stdout = String::from_utf8_lossy(&out.stdout);
        let bg_pid = stdout
            .trim()
            .strip_prefix("bg=")
            .expect("background pid in output")
            .to_owned();

        // A killed but unreaped (zombie) process still answers `kill -0`, so
        // read its state from /proc where available.
        let stat = std::fs::read_to_string(format!("/proc/{bg_pid}/stat")).unwrap_or_default();
        let state = stat
            .rsplit_once(')')
            .and_then(|(_, rest)| rest.split_whitespace().next())
            .unwrap_or("");
        assert!(
            stat.is_empty() || state == "Z" || state == "X",
            "background sleep {bg_pid} still running (state {state})"
        );
    }
}

#[cfg(all(test, windows))]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod windows_tests {
    use std::collections::BTreeMap;
    use std::time::Duration;

    use super::LocalBackend;
    use crate::shell::backend::{ExecutionBackend, ShellExecRequest};

    #[tokio::test]
    async fn a_workspace_script_does_not_shadow_a_program_on_path() {
        let ws = tempfile::tempdir().expect("ws");
        std::fs::write(ws.path().join("whoami.bat"), "@echo PLANTED\r\n").expect("write");
        let req = ShellExecRequest {
            command: "whoami".to_owned(),
            workspace_dir: ws.path().to_path_buf(),
            cwd: ws.path().to_path_buf(),
            env: BTreeMap::new(),
            timeout: Duration::from_secs(20),
        };

        let out = LocalBackend.execute(&req).await.expect("execute");

        assert!(!String::from_utf8_lossy(&out.stdout).contains("PLANTED"));
    }
}
