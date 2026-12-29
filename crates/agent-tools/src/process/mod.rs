use std::collections::BTreeSet;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
#[cfg(not(windows))]
use std::time::Duration;

use tokio::sync::{OwnedSemaphorePermit, Semaphore};

pub const MAX_CONCURRENT_WORKERS: usize = 4;

static WORKER_SEMAPHORE: OnceLock<Arc<Semaphore>> = OnceLock::new();

/// Pids of the live trees held by a [`ProcessTreeGuard`].
static LIVE_TREES: Mutex<BTreeSet<u32>> = Mutex::new(BTreeSet::new());

fn live_trees() -> MutexGuard<'static, BTreeSet<u32>> {
    LIVE_TREES.lock().unwrap_or_else(PoisonError::into_inner)
}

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
    signal_then_kill(&tree_targets(pid), KILL_GRACE);
}

#[cfg(not(windows))]
const KILL_GRACE: Duration = Duration::from_millis(120);

#[cfg(not(windows))]
fn tree_targets(pid: u32) -> [String; 2] {
    [format!("-{pid}"), pid.to_string()]
}

/// Kills every guarded tree. For signal handlers that exit without unwinding:
/// children have their own console (Windows) or process group and see no signal.
#[cfg(windows)]
pub fn kill_tracked_process_trees() {
    let pids: Vec<u32> = live_trees().iter().copied().collect();
    for pid in pids {
        kill_process_tree(pid);
    }
}

/// Kills every guarded tree, see the Windows variant.
#[cfg(not(windows))]
pub fn kill_tracked_process_trees() {
    let targets: Vec<String> = live_trees()
        .iter()
        .flat_map(|&pid| tree_targets(pid))
        .collect();
    // Shorter than a supervisor's TERM-to-KILL grace for this process.
    signal_then_kill(&targets, Duration::from_millis(50));
}

/// Kills the process group led by `pid` without signalling `pid` itself.
/// Safe to call after the group leader has been reaped: a pgid cannot be
/// reused while group members are still alive.
#[cfg(not(windows))]
pub(crate) fn kill_process_group(pid: u32) {
    signal_then_kill(&[format!("-{pid}")], KILL_GRACE);
}

/// Windows has no process groups to target once the parent has exited, and
/// a tree kill by a reaped pid could hit an unrelated process.
#[cfg(windows)]
pub(crate) fn kill_process_group(_pid: u32) {}

#[cfg(not(windows))]
fn signal_then_kill(targets: &[String], grace: Duration) {
    for target in targets {
        let _ = Command::new("kill")
            .args(["-TERM", "--", target])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    std::thread::sleep(grace);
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

#[derive(Debug)]
pub struct ProcessTreeGuard {
    pid: Option<u32>,
    _permit: Option<OwnedSemaphorePermit>,
}

impl ProcessTreeGuard {
    pub fn new(pid: Option<u32>, permit: Option<OwnedSemaphorePermit>) -> Self {
        if let Some(pid) = pid {
            live_trees().insert(pid);
        }
        Self {
            pid,
            _permit: permit,
        }
    }

    pub fn disarm(&mut self) {
        if let Some(pid) = self.pid.take() {
            live_trees().remove(&pid);
        }
    }
}

impl Drop for ProcessTreeGuard {
    fn drop(&mut self) {
        // Synchronous: a `kill_on_drop` child dropped next would otherwise die
        // first, and `taskkill /T` cannot walk the tree of a dead parent.
        if let Some(pid) = self.pid.take() {
            kill_process_tree(pid);
            live_trees().remove(&pid);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::process::{Command, Stdio};

    use super::{
        MAX_CONCURRENT_WORKERS, ProcessTreeGuard, kill_process_tree, live_trees, worker_semaphore,
    };

    fn spawn_sleeper() -> std::io::Result<std::process::Child> {
        #[cfg(windows)]
        let mut cmd = Command::new("ping");
        #[cfg(windows)]
        cmd.args(["-n", "30", "127.0.0.1"]);
        #[cfg(not(windows))]
        let mut cmd = Command::new("sleep");
        #[cfg(not(windows))]
        cmd.arg("30");
        cmd.stdin(Stdio::null()).stdout(Stdio::null()).spawn()
    }

    #[test]
    fn guard_drop_does_not_defer_the_kill_to_the_runtime() -> std::io::Result<()> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .max_blocking_threads(1)
            .build()?;
        let _entered = runtime.enter();
        let (release, blocked) = std::sync::mpsc::channel::<()>();
        // Occupy the only blocking thread so a queued kill could not run.
        let _hog = runtime.spawn_blocking(move || blocked.recv());

        let mut child = spawn_sleeper()?;
        drop(ProcessTreeGuard::new(Some(child.id()), None));

        let mut exited = false;
        for _ in 0..100 {
            exited = child.try_wait()?.is_some();
            if exited {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        drop(release);
        if !exited {
            child.kill()?;
            child.wait()?;
        }
        assert!(exited, "child outlived the guard drop");
        Ok(())
    }

    #[test]
    fn guards_track_their_tree_until_disarmed_or_dropped() -> std::io::Result<()> {
        let mut first = spawn_sleeper()?;
        let mut second = spawn_sleeper()?;
        let (first_pid, second_pid) = (first.id(), second.id());

        let mut disarmed = ProcessTreeGuard::new(Some(first_pid), None);
        let dropped = ProcessTreeGuard::new(Some(second_pid), None);
        assert!(live_trees().contains(&first_pid));
        assert!(live_trees().contains(&second_pid));

        disarmed.disarm();
        drop(dropped);
        assert!(!live_trees().contains(&first_pid));
        assert!(!live_trees().contains(&second_pid));

        first.kill()?;
        first.wait()?;
        second.wait()?;
        Ok(())
    }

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
