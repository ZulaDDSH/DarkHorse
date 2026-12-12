use agent_core::CoreError;
use agent_harness::HarnessError;
use thiserror::Error;

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum SwarmError {
    #[error("swarm budget exceeded ({kind}): observed {observed}, limit {limit}")]
    BudgetExceeded {
        kind: String,
        limit: u64,
        observed: u64,
    },

    #[error("invalid concurrency limit: {max_concurrency}")]
    ConcurrencyLimit { max_concurrency: usize },

    #[error("swarm run timed out after {timeout_ms} ms")]
    Timeout { timeout_ms: u64 },

    #[error("policy violation for `{role}`: {reason}")]
    PolicyViolation { role: String, reason: String },

    #[error("harness error: {0}")]
    Harness(#[from] HarnessError),

    #[error("core error: {0}")]
    Core(#[from] CoreError),

    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),

    #[error("invalid swarm plan: {0}")]
    InvalidPlan(String),

    #[error("sub-agent task join error: {0}")]
    TaskJoin(String),
}
