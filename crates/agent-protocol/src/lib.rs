#![forbid(unsafe_code)]

pub mod approval;
pub mod codec;
pub mod connector;
pub mod error;
pub mod events;
pub mod ids;
pub mod jsonrpc;
pub mod methods;

pub use approval::{ApprovalDecision, ApprovalKind, ApprovalRequest};
pub use codec::{DEFAULT_MAX_LINE_BYTES, StdioCodec};
pub use connector::{AuthMode, ConnectorStatus, McpServerConfig, McpTransport, ProviderKind};
pub use error::ProtocolError;
pub use events::{HarnessEvent, ToolOutputEnvelope};
pub use ids::{ApprovalId, ItemId, RequestId, SubAgentId, ThreadId, TurnId};
pub use jsonrpc::{
    JSONRPC_VERSION, JsonRpcError, JsonRpcNotification, JsonRpcRequest, JsonRpcResponse,
    RpcMessage, error_codes,
};
pub use methods::{
    ApprovalRespondParams, ApprovalRespondResult, ConnectorStatusParams, ConnectorStatusResult,
    McpListParams, McpListResult, McpToggleParams, McpToggleResult, SwarmRunParams, SwarmRunResult,
    ThreadCreateParams, ThreadCreateResult, ThreadListParams, ThreadListResult, ThreadResumeParams,
    ThreadResumeResult, ThreadSummary, TurnCancelParams, TurnCancelResult, TurnStartParams,
    TurnStartResult,
};
