use thiserror::Error;

#[derive(Debug, Error)]
pub enum DesktopError {
    #[error("failed to bind desktop server on {address}: {source}")]
    Bind {
        address: String,
        #[source]
        source: std::io::Error,
    },

    #[error("desktop server error: {0}")]
    Serve(#[from] std::io::Error),

    #[error("agent-harness is disconnected ({url}): {reason}")]
    HarnessDisconnected { url: String, reason: String },

    #[error("timed out waiting for agent-harness response to `{method}`")]
    UpstreamTimeout { method: String },

    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("protocol error: {0}")]
    Protocol(#[from] agent_protocol::ProtocolError),
}
