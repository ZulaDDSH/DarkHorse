#![forbid(unsafe_code)]

pub mod coordinator;
pub mod error;
pub mod tools;
pub mod types;

pub use coordinator::{SwarmCoordinator, WriterLocks, derive_child_policy};
pub use error::SwarmError;
pub use tools::{
    SpawnSubagentTool, SpawnTeamTool, SwarmHandle, register_deferred_swarm_tools,
    register_swarm_tools,
};
pub use types::{
    AgentRole, AgentScope, SubAgentResult, SubAgentTask, SwarmBudget, SwarmLimits, SwarmPlan,
    SwarmReport,
};
