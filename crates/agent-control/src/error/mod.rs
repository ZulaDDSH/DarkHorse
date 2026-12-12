use agent_core::CoreError;
use agent_harness::HarnessError;
use agent_protocol::{HierarchyError, ProjectId, SessionId, TaskNodeId};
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

    #[error("task `{0}` not found in session plan")]
    TaskNotFound(TaskNodeId),

    #[error("session `{0}` has no executable plan")]
    EmptyPlan(SessionId),

    #[error("session budget exhausted ({kind})")]
    BudgetExhausted { kind: &'static str },

    #[error("verification gate failed: {failed} check(s) failed")]
    VerificationFailed { failed: usize },

    #[error("worker `{task}` failed: {reason}")]
    WorkerFailed { task: TaskNodeId, reason: String },

    #[error("git operation `{operation}` failed in `{cwd}`: {message}")]
    Git {
        operation: String,
        cwd: String,
        message: String,
    },

    #[error("invalid control configuration: {0}")]
    InvalidConfig(String),
}
