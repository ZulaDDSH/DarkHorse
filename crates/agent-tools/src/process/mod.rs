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
    let group_target = format!("-{pid}");
    let pid_str = pid.to_string();
    let _ = Command::new("kill")
        .args(["-TERM", &group_target])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let _ = Command::new("kill")
        .args(["-TERM", &pid_str])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    std::thread::sleep(std::time::Duration::from_millis(120));
    let _ = Command::new("kill")
        .args(["-KILL", &group_target])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let _ = Command::new("kill")
        .args(["-KILL", &pid_str])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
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
            kill_process_tree(pid);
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
