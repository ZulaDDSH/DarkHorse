use agent_core::{CoreError, HierarchyStore, SessionRunLock};
use agent_protocol::Session;

use crate::error::ControlError;

/// Exclusive hold on a session for one `run`. The OS releases it when the
/// process dies, so the file itself is never removed.
#[derive(Debug)]
pub(super) struct RunLock {
    _lock: SessionRunLock,
}

impl RunLock {
    pub(super) fn acquire(store: &HierarchyStore, session: &Session) -> Result<Self, ControlError> {
        match SessionRunLock::acquire(store, session) {
            Ok(lock) => Ok(Self { _lock: lock }),
            Err(CoreError::HierarchySessionBusy(_)) => {
                Err(ControlError::SessionBusy(session.id.clone()))
            }
            Err(err) => Err(ControlError::Core(err)),
        }
    }
}
