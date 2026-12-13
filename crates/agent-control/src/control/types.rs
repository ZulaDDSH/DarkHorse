use std::path::{Path, PathBuf};

use agent_protocol::{SessionId, SessionStatus, TaskDag, ThreadInfo};

use crate::verification::{GateReport, VerificationGate};

#[derive(Debug, Clone)]
pub struct ControlConfig {
    pub default_model: String,
    pub max_tasks: usize,
    pub max_steps_per_task: usize,
    pub task_timeout_ms: u64,
    pub max_retries: usize,
    pub gate: VerificationGate,
    pub use_worktrees: bool,
    pub worktree_root: PathBuf,
}

impl ControlConfig {
    pub fn new(default_model: impl Into<String>, workspace: &Path) -> Self {
        Self {
            default_model: default_model.into(),
            max_tasks: 3,
            max_steps_per_task: 6,
            task_timeout_ms: 120_000,
            max_retries: 1,
            gate: VerificationGate::workspace_defaults(),
            use_worktrees: false,
            worktree_root: workspace.join(".darkhorse").join("worktrees"),
        }
    }

    pub fn without_gate(mut self) -> Self {
        self.gate = VerificationGate::default();
        self
    }

    pub fn with_worktrees(mut self) -> Self {
        self.use_worktrees = true;
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControlOutcome {
    pub session_id: SessionId,
    pub status: SessionStatus,
    pub task_dag: TaskDag,
    pub gate: Option<GateReport>,
    pub tokens_used: u64,
    pub threads: Vec<ThreadInfo>,
}

impl ControlOutcome {
    pub const fn succeeded(&self) -> bool {
        matches!(self.status, SessionStatus::Completed)
    }
}
