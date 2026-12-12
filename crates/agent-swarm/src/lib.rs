#![forbid(unsafe_code)]

pub mod coordinator;
pub mod error;
pub mod types;

pub use coordinator::{SwarmCoordinator, derive_child_policy};
pub use error::SwarmError;
pub use types::{
    AgentRole, AgentScope, SubAgentResult, SubAgentTask, SwarmBudget, SwarmPlan, SwarmReport,
};
