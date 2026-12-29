use std::fs::{File, OpenOptions};
use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

/// Longer than the default gate, which may hold the lock for its whole run.
pub(crate) const DEFAULT_REPO_LOCK_WAIT: Duration = Duration::from_secs(1_800);

const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// `None` when another holder still has the lock after `wait`.
pub(crate) async fn wait_exclusive(path: &Path, wait: Duration) -> io::Result<Option<File>> {
    let started = Instant::now();
    loop {
        if let Some(file) = open_exclusive(path)? {
            return Ok(Some(file));
        }
        if started.elapsed() >= wait {
            return Ok(None);
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// `None` when another holder has the lock.
#[cfg(unix)]
pub(crate) fn open_exclusive(path: &Path) -> io::Result<Option<File>> {
    use rustix::fs::{FlockOperation, flock};
    use rustix::io::Errno;

    let file = OpenOptions::new().create(true).append(true).open(path)?;
    match flock(&file, FlockOperation::NonBlockingLockExclusive) {
        Ok(()) => Ok(Some(file)),
        Err(Errno::WOULDBLOCK) => Ok(None),
        Err(err) => Err(err.into()),
    }
}

/// `None` when another holder has the lock.
#[cfg(windows)]
pub(crate) fn open_exclusive(path: &Path) -> io::Result<Option<File>> {
    use std::os::windows::fs::OpenOptionsExt as _;

    const ERROR_SHARING_VIOLATION: i32 = 32;

    let opened = OpenOptions::new()
        .create(true)
        .append(true)
        .share_mode(0)
        .open(path);
    match opened {
        Ok(file) => Ok(Some(file)),
        Err(err) if err.raw_os_error() == Some(ERROR_SHARING_VIOLATION) => Ok(None),
        Err(err) => Err(err),
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn lock_excludes_a_second_holder_until_released() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("x.lock");

        let held = open_exclusive(&path).expect("open").expect("free lock");
        assert!(open_exclusive(&path).expect("contended").is_none());
        assert!(
            wait_exclusive(&path, Duration::from_millis(200))
                .await
                .expect("bounded wait")
                .is_none()
        );

        let waiter = wait_exclusive(&path, Duration::from_secs(30));
        let release = async {
            tokio::time::sleep(Duration::from_millis(300)).await;
            drop(held);
        };
        let (reacquired, ()) = tokio::join!(waiter, release);
        assert!(reacquired.expect("wait").is_some());
        assert!(path.exists(), "the lock file is never removed");
    }

    #[test]
    fn unopenable_lock_file_is_an_error_rather_than_busy() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert!(open_exclusive(&dir.path().join("missing").join("x.lock")).is_err());
    }
}
