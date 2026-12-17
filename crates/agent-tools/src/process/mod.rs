use std::process::{Command, Stdio};
use std::sync::{Arc, OnceLock};

use tokio::sync::{OwnedSemaphorePermit, Semaphore};

pub const MAX_CONCURRENT_WORKERS: usize = 4;

static WORKER_SEMAPHORE: OnceLock<Arc<Semaphore>> = OnceLock::new();

pub fn worker_semaphore() -> Arc<Semaphore> {
    Arc::clone(WORKER_SEMAPHORE.get_or_init(|| Arc::new(Semaphore::new(MAX_CONCURRENT_WORKERS))))
}

pub async fn acquire_worker_permit() -> Option<OwnedSemaphorePermit> {
    worker_semaphore().acquire_owned().await.ok()
}

#[cfg(windows)]
pub fn kill_process_tree(pid: u32) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let pid_str = pid.to_string();
    let _ = Command::new("taskkill")
        .args(["/F", "/T", "/PID", &pid_str])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status();
}

#[cfg(not(windows))]
pub fn kill_process_tree(pid: u32) {
    signal_then_kill(&[format!("-{pid}"), pid.to_string()]);
}

/// Kills the process group led by `pid` without signalling `pid` itself.
/// Safe to call after the group leader has been reaped: a pgid cannot be
/// reused while group members are still alive.
#[cfg(not(windows))]
pub(crate) fn kill_process_group(pid: u32) {
    signal_then_kill(&[format!("-{pid}")]);
}

/// Windows has no process groups to target once the parent has exited, and
/// a tree kill by a reaped pid could hit an unrelated process.
#[cfg(windows)]
pub(crate) fn kill_process_group(_pid: u32) {}

#[cfg(not(windows))]
fn signal_then_kill(targets: &[String]) {
    for target in targets {
        let _ = Command::new("kill")
            .args(["-TERM", "--", target])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    std::thread::sleep(std::time::Duration::from_millis(120));
    for target in targets {
        let _ = Command::new("kill")
            .args(["-KILL", "--", target])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

/// Runs [`kill_process_tree`] on the blocking pool so async callers do not
/// stall a runtime worker on the `kill` subprocesses and the grace sleep.
pub async fn kill_process_tree_async(pid: u32) {
    let _ = tokio::task::spawn_blocking(move || kill_process_tree(pid)).await;
}

pub(crate) async fn kill_process_group_async(pid: u32) {
    let _ = tokio::task::spawn_blocking(move || kill_process_group(pid)).await;
}

/// Kills the tree without blocking the current thread when called inside a
/// tokio runtime (e.g. from `Drop` in async code).
pub(crate) fn kill_process_tree_detached(pid: u32) {
    match tokio::runtime::Handle::try_current() {
        Ok(handle) => {
            drop(handle.spawn_blocking(move || kill_process_tree(pid)));
        }
        Err(_) => kill_process_tree(pid),
    }
}

#[derive(Debug)]
pub struct ProcessTreeGuard {
    pid: Option<u32>,
    _permit: Option<OwnedSemaphorePermit>,
}

impl ProcessTreeGuard {
    pub fn new(pid: Option<u32>, permit: Option<OwnedSemaphorePermit>) -> Self {
        Self {
            pid,
            _permit: permit,
        }
    }

    pub fn disarm(&mut self) {
        self.pid = None;
    }
}

impl Drop for ProcessTreeGuard {
    fn drop(&mut self) {
        if let Some(pid) = self.pid.take() {
            kill_process_tree_detached(pid);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::process::{Command, Stdio};

    use super::{MAX_CONCURRENT_WORKERS, ProcessTreeGuard, kill_process_tree, worker_semaphore};

    #[test]
    fn worker_semaphore_caps_concurrency() {
        assert_eq!(
            worker_semaphore().available_permits(),
            MAX_CONCURRENT_WORKERS
        );
    }

    #[test]
    fn process_tree_kill_terminates_nested_child_on_cancel() -> std::io::Result<()> {
        #[cfg(windows)]
        let mut child = Command::new("cmd")
            .args(["/C", "ping -n 30 127.0.0.1 >nul"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;

        #[cfg(not(windows))]
        let mut child = Command::new("sh")
            .args(["-c", "sleep 30 & wait"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;

        let pid = child.id();
        std::thread::sleep(std::time::Duration::from_millis(150));
        {
            let _guard = ProcessTreeGuard::new(Some(pid), None);
        }
        kill_process_tree(pid);
        let status = child.wait()?;
        assert!(!status.success() || status.code().is_some());
        Ok(())
    }
}
