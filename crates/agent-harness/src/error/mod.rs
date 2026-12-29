use agent_core::{CoreError, MemoryError, PluginError};
use agent_protocol::{ApprovalId, ProtocolError, TurnId};
use thiserror::Error;

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum HarnessError {
    #[error("core error: {0}")]
    Core(#[from] CoreError),

    #[error("memory error: {0}")]
    Memory(#[from] MemoryError),

    #[error("plugin error: {0}")]
    Plugin(#[from] PluginError),

    #[error("protocol error: {0}")]
    Protocol(#[from] ProtocolError),

    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),

    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),

    #[error("policy denied `{action}`: {reason}")]
    PolicyDenied { action: String, reason: String },

    #[error("approval `{approval_id}` denied{}", reason.as_deref().map(|r| format!(": {r}")).unwrap_or_default())]
    ApprovalDenied {
        approval_id: ApprovalId,
        reason: Option<String>,
    },

    #[error("approval `{approval_id}` timed out")]
    ApprovalTimedOut { approval_id: ApprovalId },

    #[error("approval `{approval_id}` channel closed before resolution")]
    ApprovalChannelClosed { approval_id: ApprovalId },

    #[error("turn `{turn_id}` cancelled")]
    TurnCancelled { turn_id: TurnId },

    #[error("turn exceeded maximum tool steps ({max_steps})")]
    MaxStepsExceeded { max_steps: usize },

    #[error("response cut off (stop reason `{stop_reason}`): {detail}")]
    ResponseTruncated { stop_reason: String, detail: String },

    #[error("model returned an empty response")]
    EmptyResponse,

    #[error(
        "request needs about {estimated} tokens but the context window is {window}; raise OLLAMA_CONTEXT_LENGTH / num_ctx (32k or more is recommended) or the context window setting, or start a new thread"
    )]
    ContextWindowExceeded { estimated: u64, window: u64 },

    #[error("invalid harness state: {0}")]
    InvalidState(String),

    #[error("hook `{hook}` timed out after {timeout_ms}ms")]
    HookTimeout { hook: String, timeout_ms: u64 },

    #[error("hook `{hook}` failed: {reason}")]
    HookFailed { hook: String, reason: String },
}
