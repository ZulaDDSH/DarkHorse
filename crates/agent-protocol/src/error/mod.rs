use thiserror::Error;

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum ProtocolError {
    #[error("identifier `{kind}` cannot be empty")]
    EmptyId { kind: &'static str },

    #[error("invalid jsonrpc version `{found}`, expected `2.0`")]
    InvalidJsonRpcVersion { found: String },

    #[error("line length {actual_bytes} bytes exceeds maximum allowed {max_bytes} bytes")]
    LineTooLong {
        max_bytes: usize,
        actual_bytes: usize,
    },

    #[error("empty json line frame")]
    EmptyFrame,

    #[error("encoded json payload contains an embedded newline")]
    EmbeddedNewline,

    #[error("invalid utf-8 in wire frame: {0}")]
    InvalidUtf8(#[from] std::string::FromUtf8Error),

    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),

    #[error("invalid protocol value: {0}")]
    InvalidValue(String),
}
