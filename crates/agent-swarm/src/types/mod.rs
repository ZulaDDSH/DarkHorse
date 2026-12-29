use std::path::PathBuf;

use agent_protocol::SubAgentId;
use serde::{Deserialize, Serialize};

use crate::error::SwarmError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum AgentRole {
    Explorer,
    Implementer,
    Verifier,
}

impl AgentRole {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Explorer => "explorer",
            Self::Implementer => "implementer",
            Self::Verifier => "verifier",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SwarmBudget {
    pub max_concurrency: usize,
    pub max_steps_per_agent: usize,
    pub max_total_tokens: u64,
    pub timeout_ms: u64,
}

impl Default for SwarmBudget {
    fn default() -> Self {
        Self {
            max_concurrency: 4,
            max_steps_per_agent: 32,
            max_total_tokens: 400_000,
            timeout_ms: 600_000,
        }
    }
}

impl SwarmBudget {
    pub fn validate(&self) -> Result<(), SwarmError> {
        if self.max_concurrency == 0 {
            return Err(SwarmError::ConcurrencyLimit { max_concurrency: 0 });
        }
        if self.max_steps_per_agent == 0 {
            return Err(SwarmError::InvalidPlan(
                "max_steps_per_agent must be at least 1".to_owned(),
            ));
        }
        if self.max_total_tokens == 0 {
            return Err(SwarmError::InvalidPlan(
                "max_total_tokens must be at least 1".to_owned(),
            ));
        }
        if self.timeout_ms == 0 {
            return Err(SwarmError::InvalidPlan(
                "timeout_ms must be at least 1".to_owned(),
            ));
        }
        Ok(())
    }
}

/// Caps that sit on top of [`SwarmBudget`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SwarmLimits {
    pub max_tokens_per_agent: Option<u64>,
    /// Model steps across all agents counted against one budget.
    pub max_total_steps: Option<usize>,
}

impl Default for SwarmLimits {
    fn default() -> Self {
        Self {
            max_tokens_per_agent: None,
            max_total_steps: Some(512),
        }
    }
}

impl SwarmLimits {
    pub fn validate(&self) -> Result<(), SwarmError> {
        if self.max_tokens_per_agent == Some(0) {
            return Err(SwarmError::InvalidPlan(
                "max_tokens_per_agent must be at least 1".to_owned(),
            ));
        }
        if self.max_total_steps == Some(0) {
            return Err(SwarmError::InvalidPlan(
                "max_total_steps must be at least 1".to_owned(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "scope", rename_all = "snake_case")]
#[non_exhaustive]
pub enum AgentScope {
    ReadOnlySlice {
        allowed_paths: Vec<PathBuf>,
    },
    WorkspaceScoped {
        root: PathBuf,
    },
    GitWorktree {
        path: PathBuf,
    },
    /// Like [`Self::WorkspaceScoped`], but writes are confined to `allowed_paths`.
    WriteSlice {
        root: PathBuf,
        allowed_paths: Vec<PathBuf>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubAgentTask {
    pub id: SubAgentId,
    pub role: AgentRole,
    pub objective: String,
    pub scope: AgentScope,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

impl SubAgentTask {
    pub fn new(role: AgentRole, objective: impl Into<String>, scope: AgentScope) -> Self {
        Self {
            id: SubAgentId::new_v4(),
            role,
            objective: objective.into(),
            scope,
            model: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubAgentResult {
    pub id: SubAgentId,
    pub role: AgentRole,
    pub summary: String,
    pub steps_used: usize,
    pub tokens_used: u64,
    pub succeeded: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SwarmPlan {
    pub objective: String,
    #[serde(default)]
    pub explorers: Vec<SubAgentTask>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub implementer: Option<SubAgentTask>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verifier: Option<SubAgentTask>,
    #[serde(default)]
    pub budget: SwarmBudget,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SwarmReport {
    pub objective: String,
    pub explorer_results: Vec<SubAgentResult>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub implementer_result: Option<SubAgentResult>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verifier_result: Option<SubAgentResult>,
    pub total_tokens: u64,
    pub succeeded: bool,
}
