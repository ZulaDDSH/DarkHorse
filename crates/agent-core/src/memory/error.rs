use std::path::PathBuf;

use thiserror::Error;

use crate::error::CoreError;

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum MemoryError {
    #[error("memory i/o error: {0}")]
    Io(#[from] std::io::Error),

    #[error("memory index sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("invalid memory input: {0}")]
    InvalidInput(String),

    #[error("memory entry `{id}` not found in {scope} scope")]
    NotFound { scope: String, id: String },

    #[error("commitment `{0}` not found")]
    CommitmentNotFound(String),

    #[error("organize rollback snapshot `{0}` not found")]
    SnapshotNotFound(String),

    #[error("memory content exceeds maximum size ({size} bytes > {max} bytes)")]
    ContentTooLarge { size: usize, max: usize },

    #[error("failed to parse memory file `{path}`: {reason}")]
    ParseError { path: PathBuf, reason: String },

    #[error("project memory scope is not configured for this store")]
    ProjectScopeUnavailable,

    #[error("speech-to-text is not configured: {0}")]
    SttNotConfigured(String),
}

impl From<MemoryError> for CoreError {
    fn from(err: MemoryError) -> Self {
        match err {
            MemoryError::Io(io_err) => Self::Io(io_err),
            other => Self::InvalidConfig(other.to_string()),
        }
    }
}
