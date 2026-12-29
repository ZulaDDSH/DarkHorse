use std::path::{Path, PathBuf};

use agent_core::{CoreError, HierarchyStore};
use agent_protocol::{Project, Session, SessionId, SessionStatus};

use crate::control::MasterController;
use crate::error::ControlError;

pub(crate) fn find_session_in(
    store: &HierarchyStore,
    session_id: &SessionId,
) -> Result<Session, ControlError> {
    for project in store.list_projects(None)? {
        match store.load_session(&project.id, session_id) {
            Ok(session) => return Ok(session),
            Err(CoreError::HierarchySessionNotFound(_)) => {}
            Err(err) => return Err(err.into()),
        }
    }
    Err(ControlError::SessionNotFound(session_id.clone()))
}

/// Cancels a persisted session. Needs no provider, so any process can call it.
pub fn cancel_stored_session(
    store: &HierarchyStore,
    session_id: &SessionId,
) -> Result<Session, ControlError> {
    let mut session = find_session_in(store, session_id)?;
    if session.status == SessionStatus::Cancelled {
        return Ok(session);
    }
    if session.status.is_terminal() {
        return Err(ControlError::NotCancellable {
            session: session_id.clone(),
            status: session.status.as_str(),
        });
    }
    session.task_dag.skip_pending();
    session.set_status(SessionStatus::Cancelled);
    store.create_session(&session)?;
    Ok(session)
}

impl MasterController {
    /// Marks the session cancelled. A `run` in progress lets its current batch
    /// finish and dispatches nothing further.
    pub fn cancel_session(&self, session_id: &SessionId) -> Result<Session, ControlError> {
        let session = cancel_stored_session(&self.store, session_id)?;
        self.emit_session(&session);
        Ok(session)
    }

    pub(super) fn stored_session(
        &self,
        session: &Session,
    ) -> Result<Option<Session>, ControlError> {
        match self.store.load_session(&session.project_id, &session.id) {
            Ok(stored) => Ok(Some(stored)),
            Err(CoreError::HierarchySessionNotFound(_)) => Ok(None),
            Err(err) => Err(err.into()),
        }
    }

    pub(super) fn is_cancelled(&self, session: &Session) -> Result<bool, ControlError> {
        Ok(session.status == SessionStatus::Cancelled
            || self
                .stored_session(session)?
                .is_some_and(|stored| stored.status == SessionStatus::Cancelled))
    }

    /// Persists run progress without overwriting a cancellation made on disk
    /// meanwhile. Returns whether the session is cancelled.
    pub(super) fn save_progress(&self, session: &mut Session) -> Result<bool, ControlError> {
        let cancelled = self.is_cancelled(session)?;
        if cancelled {
            session.set_status(SessionStatus::Cancelled);
        }
        self.store.create_session(session)?;
        Ok(cancelled)
    }

    /// Loads the session's project and refuses to run it outside that
    /// project's root. Worktree-scoped controllers run elsewhere by design.
    pub(super) fn session_project(&self, session: &Session) -> Result<Project, ControlError> {
        let project = self
            .store
            .load_project(&session.project_id)
            .map_err(|err| match err {
                CoreError::ProjectNotFound(id) => ControlError::ProjectNotFound(id),
                other => other.into(),
            })?;
        let root = Path::new(&project.workspace_root);
        if !self.scoped && canonical_or_self(root) != canonical_or_self(&self.workspace_root) {
            return Err(ControlError::WorkspaceMismatch {
                session: session.id.clone(),
                expected: project.workspace_root.clone(),
                actual: self.workspace_root.display().to_string(),
            });
        }
        Ok(project)
    }
}

fn canonical_or_self(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}
