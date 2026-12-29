use std::fs::{File, OpenOptions};
use std::io;
use std::path::Path;

use agent_core::HierarchyStore;
use agent_protocol::Session;

use crate::error::ControlError;

const LOCK_FILE: &str = "run.lock";

/// Exclusive hold on a session for one `run`. The OS releases it when the
/// process dies, so the file itself is never removed.
#[derive(Debug)]
pub(super) struct RunLock {
    _file: File,
}

impl RunLock {
    pub(super) fn acquire(store: &HierarchyStore, session: &Session) -> Result<Self, ControlError> {
        let dir = store.session_dir(&session.project_id, &session.id);
        std::fs::create_dir_all(&dir)?;
        match open_exclusive(&dir.join(LOCK_FILE))? {
            Some(file) => Ok(Self { _file: file }),
            None => Err(ControlError::SessionBusy(session.id.clone())),
        }
    }
}

/// `None` when another holder has the lock.
#[cfg(unix)]
fn open_exclusive(path: &Path) -> io::Result<Option<File>> {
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
fn open_exclusive(path: &Path) -> io::Result<Option<File>> {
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
