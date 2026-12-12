use thiserror::Error;

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum DesktopError {
    #[error("agent-harness is disconnected ({url}): {reason}")]
    HarnessDisconnected { url: String, reason: String },

    #[error("timed out waiting for agent-harness response to `{method}`")]
    UpstreamTimeout { method: String },

    #[error("failed to launch local agent-harness binary `{binary}`: {source}")]
    HarnessSpawn {
        binary: String,
        #[source]
        source: std::io::Error,
    },

    #[error("harness URL `{url}` does not contain a host:port authority")]
    InvalidHarnessUrl { url: String },

    #[error("agent-harness rejected `{method}`: {message}")]
    Rpc { method: String, message: String },

    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("protocol error: {0}")]
    Protocol(#[from] agent_protocol::ProtocolError),
}
