#![forbid(unsafe_code)]

pub mod approval;
pub mod error;
pub mod hierarchy;
pub mod hooks;
pub mod policy;
pub mod runtime;
pub mod server;

pub use approval::ApprovalBroker;
pub use error::HarnessError;
pub use hierarchy::HierarchyService;
pub use hooks::{
    HookCall, HookGate, HookInputContext, HookJournal, HookRunOutcome, ProjectHookApprovals,
    run_lifecycle_hooks,
};
pub use policy::{PolicyDecision, PolicyEngine, SandboxPolicy, evaluate_tool_policy};
pub use runtime::{
    HarnessConfig, HarnessRuntime, SPAWN_SUBAGENT_TOOL_NAME, SPAWN_TEAM_TOOL_NAME, SttConfig,
};
pub use server::{StdioServer, WsServer, dispatch_request, dispatch_request_async};
