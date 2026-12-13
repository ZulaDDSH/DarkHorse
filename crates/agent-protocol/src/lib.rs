#![forbid(unsafe_code)]

pub mod approval;
pub mod checkpoint;
pub mod codec;
pub mod connectors;
pub mod error;
pub mod events;
pub mod hierarchy;
pub mod ids;
pub mod memory;
pub mod plugins;
pub mod recovery;
pub mod rpc;

pub use approval::{ApprovalDecision, ApprovalKind, ApprovalRequest};
pub use checkpoint::{CheckpointInfo, CheckpointStorageKind};
pub use codec::{DEFAULT_MAX_LINE_BYTES, StdioCodec};
pub use connectors::{AuthMode, ConnectorStatus, McpServerConfig, McpTransport, ProviderKind};
pub use error::ProtocolError;
pub use events::{HarnessEvent, ToolOutputEnvelope};
pub use hierarchy::{
    BaselineSandbox, HierarchyError, Project, Session, SessionBudget, SessionStatus, TaskDag,
    TaskNode, TaskScope, TaskStatus, ThreadInfo, ThreadRole, WorkerMapping, WorkerRole,
};
pub use ids::{
    ApprovalId, ItemId, ProjectId, RequestId, SessionId, SubAgentId, TaskNodeId, ThreadId, TurnId,
};
pub use memory::{
    Commitment, CommitmentAction, CommitmentStatus, GraphNode, GraphProject, GraphSnapshot,
    MemoryCitation, MemoryEdge, MemoryEdgeKind, MemoryEntry, MemoryKind, MemoryNote, MemoryScope,
    MemorySearchHit, OrganizeRollbackSnapshot, OrganizeSuggestion,
};
pub use plugins::{
    InstalledPluginInfo, McpBundleSpec, PLUGIN_SCHEMA_VERSION_V1, PluginCapabilities, PluginKind,
    PluginManifest, PluginMcpTransport, RegistryPluginEntry, SkillPackSpec,
};
pub use recovery::{
    FrameStatus, InterruptedToolInfo, SessionRecoverySummary, ThreadRecoveryState,
    ThreadRecoverySummary,
};
pub use rpc::methods::{
    ApprovalRespondParams, ApprovalRespondResult, ConnectorConfigureParams,
    ConnectorConfigureResult, ConnectorLogoutParams, ConnectorLogoutResult,
    ConnectorOAuthStartParams, ConnectorOAuthStartResult, ConnectorStatusParams,
    ConnectorStatusResult, ControlPlanParams, ControlPlanResult, ControlRunParams,
    ControlRunResult, ControlStatusParams, ControlStatusResult, HierarchySnapshotParams,
    HierarchySnapshotResult, McpAddParams, McpAddResult, McpListParams, McpListResult,
    McpRemoveParams, McpRemoveResult, McpToggleParams, McpToggleResult, MemoryAskParams,
    MemoryAskResult, MemoryCommitmentsListParams, MemoryCommitmentsListResult,
    MemoryCommitmentsUpdateParams, MemoryCommitmentsUpdateResult, MemoryDeleteParams,
    MemoryDeleteResult, MemoryGraphParams, MemoryGraphResult, MemoryListParams, MemoryListResult,
    MemoryOrganizeParams, MemoryOrganizeResult, MemoryPinParams, MemoryPinResult, MemorySaveParams,
    MemorySaveResult, MemorySearchParams, MemorySearchResult, MemoryVoiceIngestParams,
    MemoryVoiceIngestResult, PluginInstallParams, PluginInstallResult, PluginListAvailableParams,
    PluginListAvailableResult, PluginListInstalledParams, PluginListInstalledResult,
    PluginRegistrySyncParams, PluginRegistrySyncResult, PluginSetEnabledParams,
    PluginSetEnabledResult, PluginUninstallParams, PluginUninstallResult, ProjectCreateParams,
    ProjectCreateResult, ProjectListParams, ProjectListResult, ProjectView, SessionCreateParams,
    SessionCreateResult, SessionListParams, SessionListResult, SessionView, SwarmRunParams,
    SwarmRunResult, ThreadCreateParams, ThreadCreateResult, ThreadForkParams, ThreadForkResult,
    ThreadInfoParams, ThreadInfoResult, ThreadListParams, ThreadListResult, ThreadResumeParams,
    ThreadResumeResult, ThreadRewindParams, ThreadRewindResult, ThreadSetModelParams,
    ThreadSetModelResult, ThreadSummary, TurnCancelParams, TurnCancelResult, TurnStartParams,
    TurnStartResult,
};
pub use rpc::{
    JSONRPC_VERSION, JsonRpcError, JsonRpcNotification, JsonRpcRequest, JsonRpcResponse,
    RpcMessage, error_codes, methods,
};
