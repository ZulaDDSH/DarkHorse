use std::path::PathBuf;

use agent_core::{CoreError, PluginError};
use agent_protocol::ProtocolError;
use thiserror::Error;

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum ToolsError {
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),

    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),

    #[error("http error: {0}")]
    Http(#[from] reqwest::Error),

    #[error("protocol error: {0}")]
    Protocol(#[from] ProtocolError),

    #[error("core error: {0}")]
    Core(#[from] CoreError),

    #[error("plugin error: {0}")]
    Plugin(#[from] PluginError),

    #[error("invalid tool input: {0}")]
    InvalidInput(String),

    #[error("path `{path}` resolves outside workspace `{workspace}`")]
    PathOutsideWorkspace { path: PathBuf, workspace: PathBuf },

    #[error("edit target not found in `{path}`")]
    TargetNotFound { path: PathBuf },

    #[error(
        "edit target matched {matches} times in `{path}`; set `replace_all: true` or provide more context"
    )]
    AmbiguousTarget { path: PathBuf, matches: usize },

    #[error("invalid search pattern: {0}")]
    InvalidPattern(String),

    #[error("command `{command}` timed out after {timeout_ms}ms")]
    Timeout { command: String, timeout_ms: u64 },

    #[error("git `{action}` failed (exit_code={exit_code:?}): {stderr}")]
    Git {
        action: String,
        exit_code: Option<i32>,
        stderr: String,
    },

    #[error("mcp server `{server}` error: {message}")]
    Mcp { server: String, message: String },

    #[error("mcp server not found: {0}")]
    McpNotFound(String),

    #[error("execution backend `{backend}` unavailable: {reason}")]
    BackendUnavailable { backend: String, reason: String },
}

impl ToolsError {
    pub fn into_core_error(self, tool_name: &str) -> CoreError {
        match self {
            Self::Core(err) => err,
            Self::Timeout {
                command,
                timeout_ms,
            } => CoreError::Timeout(format!(
                "tool `{tool_name}` command `{command}` timed out after {timeout_ms}ms"
            )),
            other => CoreError::ToolExecution {
                tool: tool_name.to_owned(),
                message: other.to_string(),
            },
        }
    }
}

impl From<ToolsError> for CoreError {
    fn from(value: ToolsError) -> Self {
        value.into_core_error("agent-tools")
    }
}
