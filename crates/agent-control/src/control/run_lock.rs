use std::fs::File;

use agent_core::HierarchyStore;
use agent_protocol::Session;

use crate::error::ControlError;
use crate::lock::open_exclusive;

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
