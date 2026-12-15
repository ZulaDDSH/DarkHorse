#![forbid(unsafe_code)]

pub mod approval;
pub mod board;
pub mod budget;
pub mod checkpoint;
pub mod codec;
pub mod connectors;
pub mod error;
pub mod events;
pub mod hierarchy;
pub mod hooks;
pub mod ids;
pub mod memory;
pub mod plugins;
pub mod recovery;
pub mod rpc;
pub mod scheduler;
pub mod skills;

pub use approval::{AccessMode, ApprovalDecision, ApprovalKind, ApprovalRequest};
pub use board::{BoardCard, BoardColumn, ImplementationSummary, VerificationGateResult};
pub use budget::{
    BudgetEnforcementMode, DEFAULT_BUDGET_WARN_PCT, ProviderBudgetLimit, ProviderQuotaSnapshot,
};
pub use checkpoint::{CheckpointInfo, CheckpointStorageKind};
pub use codec::{DEFAULT_MAX_LINE_BYTES, StdioCodec};
pub use connectors::{
    AuthMode, ConnectorAccountSummary, ConnectorCliPackageStatus, ConnectorStatus,
    ConnectorUsageSummary, McpServerConfig, McpTransport, ProviderKind,
};
pub use error::ProtocolError;
pub use events::{HarnessEvent, ToolOutputEnvelope};
pub use hierarchy::{
    BaselineSandbox, HierarchyError, Project, Session, SessionBudget, SessionStatus, TaskDag,
    TaskNode, TaskScope, TaskStatus, ThreadInfo, ThreadRole, WorkerMapping, WorkerRole,
};
pub use hooks::{
    DEFAULT_HOOK_TIMEOUT_MS, HookDefinition, HookEvent, HookExecutionRecord, HookFailurePolicy,
    HookVerdictKind,
};
pub use ids::{
    ApprovalId, CardId, ItemId, ProjectId, RequestId, SessionId, SubAgentId, TaskNodeId, ThreadId,
    TurnId,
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
    ApprovalRespondParams, ApprovalRespondResult, BoardCardApproveMergeParams,
    BoardCardApproveMergeResult, BoardCardCreateParams, BoardCardCreateResult, BoardCardMoveParams,
    BoardCardMoveResult, BoardCardRejectParams, BoardCardRejectResult, BoardListParams,
    BoardListResult, BudgetAcknowledgeParams, BudgetAcknowledgeResult, BudgetResetParams,
    BudgetResetResult, BudgetSetLimitParams, BudgetSetLimitResult, BudgetStatusParams,
    BudgetStatusResult, ConnectorConfigureParams, ConnectorConfigureResult, ConnectorLogoutParams,
    ConnectorLogoutResult, ConnectorOAuthStartParams, ConnectorOAuthStartResult,
    ConnectorStatusParams, ConnectorStatusResult, ConnectorSwitchAccountParams,
    ConnectorSwitchAccountResult, ConnectorUpdateCliParams, ConnectorUpdateCliResult,
    ControlPlanParams, ControlPlanResult, ControlRunParams, ControlRunResult, ControlStatusParams,
    ControlStatusResult, GoalStartParams, GoalStartResult, GoalStopParams, GoalStopResult,
    HierarchySnapshotParams, HierarchySnapshotResult, ImportedChatMessage, McpAddParams,
    McpAddResult, McpListParams, McpListResult, McpRemoveParams, McpRemoveResult, McpToggleParams,
    McpToggleResult, MemoryAskParams, MemoryAskResult, MemoryCommitmentsListParams,
    MemoryCommitmentsListResult, MemoryCommitmentsUpdateParams, MemoryCommitmentsUpdateResult,
    MemoryDeleteParams, MemoryDeleteResult, MemoryGraphParams, MemoryGraphResult, MemoryListParams,
    MemoryListResult, MemoryOrganizeParams, MemoryOrganizeResult, MemoryPinParams, MemoryPinResult,
    MemorySaveParams, MemorySaveResult, MemorySearchParams, MemorySearchResult,
    MemoryVoiceIngestParams, MemoryVoiceIngestResult, PluginInstallParams, PluginInstallResult,
    PluginListAvailableParams, PluginListAvailableResult, PluginListInstalledParams,
    PluginListInstalledResult, PluginRegistrySyncParams, PluginRegistrySyncResult,
    PluginSetEnabledParams, PluginSetEnabledResult, PluginUninstallParams, PluginUninstallResult,
    PolicySetAccessModeParams, PolicySetAccessModeResult, ProjectCreateParams, ProjectCreateResult,
    ProjectListParams, ProjectListResult, ProjectView, PromptEnhanceParams, PromptEnhanceResult,
    ScheduleAddParams, ScheduleAddResult, ScheduleListParams, ScheduleListResult,
    ScheduleRemoveParams, ScheduleRemoveResult, ScheduleRunNowParams, ScheduleRunNowResult,
    ScheduleSetEnabledParams, ScheduleSetEnabledResult, SessionCreateParams, SessionCreateResult,
    SessionListParams, SessionListResult, SessionView, SkillDraftFromThreadParams,
    SkillDraftFromThreadResult, SkillListParams, SkillListResult, SkillReadParams, SkillReadResult,
    SkillSaveParams, SkillSaveResult, SkillSetEnabledParams, SkillSetEnabledResult, SwarmRunParams,
    SwarmRunResult, SwarmSetConfigParams, SwarmSetConfigResult, ThreadCompactParams,
    ThreadCompactResult, ThreadCreateParams, ThreadCreateResult, ThreadForkParams,
    ThreadForkResult, ThreadImportMessagesParams, ThreadImportMessagesResult, ThreadInfoParams,
    ThreadInfoResult, ThreadListParams, ThreadListResult, ThreadResumeParams, ThreadResumeResult,
    ThreadRewindParams, ThreadRewindResult, ThreadSetModelParams, ThreadSetModelResult,
    ThreadSetTeamModeParams, ThreadSetTeamModeResult, ThreadSummary, TurnCancelParams,
    TurnCancelResult, TurnStartParams, TurnStartResult,
};
pub use rpc::{
    JSONRPC_VERSION, JsonRpcError, JsonRpcNotification, JsonRpcRequest, JsonRpcResponse,
    RpcMessage, error_codes, methods,
};
pub use scheduler::{ExecutionBackendConfig, ScheduleTarget, ScheduledJob};
pub use skills::{SkillDraft, SkillScope, SkillSummary};
