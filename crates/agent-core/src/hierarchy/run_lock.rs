use std::fs::File;

use agent_protocol::{Session, SessionStatus};

use crate::error::CoreError;
use crate::hierarchy::HierarchyStore;

const LOCK_FILE: &str = "run.lock";

/// Exclusive hold on a session for one controller run or plan update. The OS
/// releases it when the process dies, so the file itself is never removed.
#[derive(Debug)]
pub struct SessionRunLock {
    _file: File,
}

impl SessionRunLock {
    pub fn acquire(store: &HierarchyStore, session: &Session) -> Result<Self, CoreError> {
        let dir = store.session_dir(&session.project_id, &session.id);
        std::fs::create_dir_all(&dir)?;
        match open_exclusive(&dir.join(LOCK_FILE))? {
            Some(file) => Ok(Self { _file: file }),
            None => Err(CoreError::HierarchySessionBusy(session.id.clone())),
        }
    }
}

/// Refuses a plan update while a controller holds the session or after the
/// session was cancelled. Calling this with a freshly loaded session leaves
/// only a small race before the caller writes the new plan; the exclusive
/// lock still keeps concurrent plan writers from overlapping.
pub fn lock_session_for_planning(
    store: &HierarchyStore,
    session: &Session,
) -> Result<SessionRunLock, CoreError> {
    if session.status == SessionStatus::Cancelled {
        return Err(CoreError::HierarchySessionCancelled(session.id.clone()));
    }
    SessionRunLock::acquire(store, session)
}

/// `None` when another holder still has the lock.
#[cfg(unix)]
fn open_exclusive(path: &std::path::Path) -> std::io::Result<Option<File>> {
    use rustix::fs::{FlockOperation, flock};
    use rustix::io::Errno;
    use std::fs::OpenOptions;

    let file = OpenOptions::new().create(true).append(true).open(path)?;
    match flock(&file, FlockOperation::NonBlockingLockExclusive) {
        Ok(()) => Ok(Some(file)),
        Err(Errno::WOULDBLOCK) => Ok(None),
        Err(err) => Err(err.into()),
    }
}

/// `None` when another holder still has the lock.
#[cfg(windows)]
fn open_exclusive(path: &std::path::Path) -> std::io::Result<Option<File>> {
    use std::fs::OpenOptions;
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

    fn store_and_session(dir: &std::path::Path) -> (HierarchyStore, Session) {
        let store = HierarchyStore::new(dir.join("hierarchy"));
        let session = Session::new(agent_protocol::ProjectId::new("project"), "Plan");
        store.create_session(&session).expect("create session");
        (store, session)
    }

    #[test]
    fn second_holder_is_busy_until_the_first_lock_drops() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (store, session) = store_and_session(dir.path());
        let first = SessionRunLock::acquire(&store, &session).expect("first lock");
        assert!(matches!(
            SessionRunLock::acquire(&store, &session),
            Err(CoreError::HierarchySessionBusy(id)) if id == session.id
        ));
        drop(first);
        assert!(SessionRunLock::acquire(&store, &session).is_ok());
    }

    #[test]
    fn cancelled_session_cannot_be_replanned() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (store, mut session) = store_and_session(dir.path());
        session.set_status(SessionStatus::Cancelled);
        store.create_session(&session).expect("persist cancelled");
        assert!(matches!(
            lock_session_for_planning(&store, &session),
            Err(CoreError::HierarchySessionCancelled(id)) if id == session.id
        ));
    }
}
