use agent_core::CoreError;
use agent_harness::HarnessError;
use agent_protocol::{HierarchyError, ProjectId, SessionId};
use agent_swarm::SwarmError;
use thiserror::Error;

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum ControlError {
    #[error("core error: {0}")]
    Core(#[from] CoreError),

    #[error("harness error: {0}")]
    Harness(#[from] HarnessError),

    #[error("swarm error: {0}")]
    Swarm(#[from] SwarmError),

    #[error("hierarchy error: {0}")]
    Hierarchy(#[from] HierarchyError),

    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),

    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),

    #[error("project `{0}` not found")]
    ProjectNotFound(ProjectId),

    #[error("session `{0}` not found")]
    SessionNotFound(SessionId),

    #[error("session `{0}` has no executable plan")]
    EmptyPlan(SessionId),

    #[error("session `{0}` is already being run")]
    SessionBusy(SessionId),

    #[error("repository `{0}` is locked by another run")]
    RepositoryBusy(String),

    #[error(
        "`{branch}` is still checked out in `{repo}` from an interrupted run; check out your own branch and run again"
    )]
    InterruptedRun { repo: String, branch: String },

    #[error("session `{0}` was cancelled")]
    SessionCancelled(SessionId),

    #[error("session `{session}` belongs to project root `{expected}`, not workspace `{actual}`")]
    WorkspaceMismatch {
        session: SessionId,
        expected: String,
        actual: String,
    },

    #[error("session `{session}` is already {status} and cannot be cancelled")]
    NotCancellable {
        session: SessionId,
        status: &'static str,
    },

    #[error("git operation `{operation}` failed in `{cwd}`: {message}")]
    Git {
        operation: String,
        cwd: String,
        message: String,
    },

    #[error("invalid control configuration: {0}")]
    InvalidConfig(String),
}
