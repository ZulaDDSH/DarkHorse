use std::path::PathBuf;

use agent_protocol::{CardId, ProjectId, ProtocolError, SessionId, ThreadId};
use thiserror::Error;

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum CoreError {
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),

    #[error("http error: {0}")]
    Http(#[from] reqwest::Error),

    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),

    #[error("url parse error: {0}")]
    Url(#[from] url::ParseError),

    #[error("protocol error: {0}")]
    Protocol(#[from] ProtocolError),

    #[error("unauthenticated for provider `{provider}`: {hint}")]
    Unauthenticated { provider: String, hint: String },

    #[error("authentication error: {0}")]
    Auth(String),

    #[error("oauth error: {0}")]
    OAuth(String),

    #[error("provider `{provider}` returned HTTP {status}: {message}")]
    ProviderApi {
        provider: String,
        status: u16,
        message: String,
    },

    #[error("stream parse error: {0}")]
    StreamParse(String),

    #[error("session not found: {0}")]
    SessionNotFound(ThreadId),

    #[error("project not found: {0}")]
    ProjectNotFound(ProjectId),

    #[error("hierarchy session not found: {0}")]
    HierarchySessionNotFound(SessionId),

    #[error("session `{0}` is already being run")]
    HierarchySessionBusy(SessionId),

    #[error("session `{0}` was cancelled")]
    HierarchySessionCancelled(SessionId),

    #[error("thread not found: {0}")]
    ThreadNotFound(ThreadId),

    #[error("board card not found: {0}")]
    CardNotFound(CardId),

    #[error("invalid board card transition for `{card_id}`: cannot move from `{from}` to `{to}`")]
    InvalidCardTransition {
        card_id: CardId,
        from: String,
        to: String,
    },

    #[error("provider quota exceeded for `{provider}`: {reason}")]
    ProviderQuotaExceeded { provider: String, reason: String },

    #[error("corrupted session file `{path}` at line {line}: {reason}")]
    SessionCorrupted {
        path: PathBuf,
        line: usize,
        reason: String,
    },

    #[error("tool not found: {0}")]
    ToolNotFound(String),

    #[error("tool `{tool}` failed: {message}")]
    ToolExecution { tool: String, message: String },

    #[error("operation timed out: {0}")]
    Timeout(String),

    #[error("invalid configuration: {0}")]
    InvalidConfig(String),

    #[error("quota exceeded: {0}")]
    QuotaExceeded(String),

    #[error("checkpoint not found for thread `{thread_id}` at frame {frame_id}")]
    CheckpointNotFound { thread_id: ThreadId, frame_id: u64 },

    #[error(
        "dirty_workspace_conflict: untracked or modified files would be overwritten ({files}); retry with force=true"
    )]
    DirtyWorkspaceConflict {
        conflicting_files: Vec<String>,
        files: String,
    },
}

impl CoreError {
    pub fn dirty_workspace_conflict(conflicting_files: Vec<String>) -> Self {
        let files = conflicting_files.join(", ");
        Self::DirtyWorkspaceConflict {
            conflicting_files,
            files,
        }
    }
}
