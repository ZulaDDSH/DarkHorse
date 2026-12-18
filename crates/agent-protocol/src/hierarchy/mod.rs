pub mod dag;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::connectors::McpServerConfig;
use crate::ids::{ProjectId, SessionId, TaskNodeId, ThreadId};

pub use dag::{HierarchyError, TaskDag};

pub const MAX_WORKER_MAPPINGS: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ThreadRole {
    Master,
    Worker,
}

impl ThreadRole {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Master => "master",
            Self::Worker => "worker",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BaselineSandbox {
    pub workspace_root: String,
    #[serde(default)]
    pub read_only: bool,
    #[serde(default)]
    pub allow_network: bool,
    #[serde(default)]
    pub allowed_commands: Vec<String>,
    #[serde(default)]
    pub denied_commands: Vec<String>,
}

impl BaselineSandbox {
    pub fn new(workspace_root: impl Into<String>) -> Self {
        Self {
            workspace_root: workspace_root.into(),
            read_only: false,
            allow_network: false,
            allowed_commands: Vec::new(),
            denied_commands: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    pub id: ProjectId,
    pub name: String,
    pub workspace_root: String,
    #[serde(default)]
    pub rules_files: Vec<String>,
    #[serde(default)]
    pub mcp_servers: Vec<McpServerConfig>,
    pub sandbox: BaselineSandbox,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl Project {
    pub fn new(name: impl Into<String>, workspace_root: impl Into<String>) -> Self {
        let workspace_root = workspace_root.into();
        let now = Utc::now();
        Self {
            id: ProjectId::new_v4(),
            name: name.into(),
            sandbox: BaselineSandbox::new(&workspace_root),
            workspace_root,
            rules_files: Vec::new(),
            mcp_servers: Vec::new(),
            created_at: now,
            updated_at: now,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum SessionStatus {
    Planning,
    Running,
    Verifying,
    Completed,
    Failed,
    Cancelled,
}

impl SessionStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Planning => "planning",
            Self::Running => "running",
            Self::Verifying => "verifying",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    pub const fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Cancelled)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum WorkerRole {
    Scout,
    Coder,
    Verifier,
}

impl WorkerRole {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Scout => "scout",
            Self::Coder => "coder",
            Self::Verifier => "verifier",
        }
    }

    pub const fn is_read_only(self) -> bool {
        matches!(self, Self::Scout | Self::Verifier)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum TaskStatus {
    Pending,
    Running,
    Succeeded,
    Failed,
    Skipped,
}

impl TaskStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Skipped => "skipped",
        }
    }

    pub const fn is_terminal(self) -> bool {
        matches!(self, Self::Succeeded | Self::Failed | Self::Skipped)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "scope", rename_all = "snake_case")]
#[non_exhaustive]
pub enum TaskScope {
    ReadOnly { allowed_paths: Vec<String> },
    Workspace { root: String },
    Worktree { path: String, branch: String },
}

impl TaskScope {
    pub const fn is_read_only(&self) -> bool {
        matches!(self, Self::ReadOnly { .. })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskNode {
    pub id: TaskNodeId,
    pub title: String,
    pub objective: String,
    pub role: WorkerRole,
    pub scope: TaskScope,
    #[serde(default)]
    pub depends_on: Vec<TaskNodeId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    pub token_budget: u64,
    pub status: TaskStatus,
}

impl TaskNode {
    pub fn new(title: impl Into<String>, objective: impl Into<String>, role: WorkerRole) -> Self {
        let scope = match role {
            WorkerRole::Coder => TaskScope::Workspace {
                root: ".".to_owned(),
            },
            _ => TaskScope::ReadOnly {
                allowed_paths: vec![".".to_owned()],
            },
        };
        Self {
            id: TaskNodeId::new_v4(),
            title: title.into(),
            objective: objective.into(),
            role,
            scope,
            depends_on: Vec::new(),
            target: None,
            token_budget: 32_000,
            status: TaskStatus::Pending,
        }
    }

    pub fn with_scope(mut self, scope: TaskScope) -> Self {
        self.scope = scope;
        self
    }

    pub fn with_target(mut self, target: impl Into<String>) -> Self {
        self.target = Some(target.into());
        self
    }

    pub fn with_token_budget(mut self, token_budget: u64) -> Self {
        self.token_budget = token_budget;
        self
    }

    pub fn depends_on(mut self, deps: impl IntoIterator<Item = TaskNodeId>) -> Self {
        self.depends_on.extend(deps);
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionBudget {
    pub max_total_tokens: u64,
    pub tokens_used: u64,
    pub max_steps: u64,
    pub steps_used: u64,
    pub max_concurrency: usize,
}

impl Default for SessionBudget {
    fn default() -> Self {
        Self {
            max_total_tokens: 200_000,
            tokens_used: 0,
            max_steps: 64,
            steps_used: 0,
            max_concurrency: 4,
        }
    }
}

impl SessionBudget {
    pub const fn remaining_tokens(&self) -> u64 {
        self.max_total_tokens.saturating_sub(self.tokens_used)
    }

    pub const fn remaining_steps(&self) -> u64 {
        self.max_steps.saturating_sub(self.steps_used)
    }

    pub const fn is_exhausted(&self) -> bool {
        self.remaining_tokens() == 0 || self.remaining_steps() == 0
    }

    pub fn charge(&mut self, steps: u64, tokens: u64) -> bool {
        self.steps_used = self.steps_used.saturating_add(steps);
        self.tokens_used = self.tokens_used.saturating_add(tokens);
        !self.is_exhausted()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkerMapping {
    pub task_id: TaskNodeId,
    pub path: String,
    pub branch: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    pub id: SessionId,
    pub project_id: ProjectId,
    pub title: String,
    pub workstream: String,
    pub status: SessionStatus,
    #[serde(default)]
    pub task_dag: TaskDag,
    #[serde(default)]
    pub worktrees: Vec<WorkerMapping>,
    #[serde(default)]
    pub budget: SessionBudget,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl Session {
    pub fn new(project_id: ProjectId, title: impl Into<String>) -> Self {
        let title = title.into();
        let now = Utc::now();
        Self {
            id: SessionId::new_v4(),
            project_id,
            workstream: title.clone(),
            status: SessionStatus::Planning,
            task_dag: TaskDag::default(),
            worktrees: Vec::new(),
            budget: SessionBudget::default(),
            title,
            created_at: now,
            updated_at: now,
        }
    }

    pub fn apply_plan(&mut self, dag: TaskDag) -> Result<(), HierarchyError> {
        dag.validate()?;
        self.task_dag = dag;
        self.status = SessionStatus::Running;
        self.updated_at = Utc::now();
        Ok(())
    }

    /// Tracks a worker worktree. Mappings are never evicted: every tracked
    /// worktree still has to be merged or kept, so a full session rejects
    /// new mappings instead.
    pub fn add_worker_mapping(&mut self, mapping: WorkerMapping) -> Result<(), HierarchyError> {
        if self.worktrees.len() >= MAX_WORKER_MAPPINGS {
            return Err(HierarchyError::TooManyWorktrees {
                max: MAX_WORKER_MAPPINGS,
            });
        }
        self.worktrees.push(mapping);
        self.updated_at = Utc::now();
        Ok(())
    }

    pub fn set_status(&mut self, status: SessionStatus) {
        self.status = status;
        self.updated_at = Utc::now();
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadInfo {
    pub id: ThreadId,
    pub project_id: ProjectId,
    pub session_id: SessionId,
    pub role: ThreadRole,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<TaskNodeId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_thread_id: Option<ThreadId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fork_from_frame_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_model: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub turn_count: u64,
}

impl ThreadInfo {
    pub fn new(
        project_id: ProjectId,
        session_id: SessionId,
        role: ThreadRole,
        title: impl Into<String>,
    ) -> Self {
        let now = Utc::now();
        Self {
            id: ThreadId::new_v4(),
            project_id,
            session_id,
            role,
            title: title.into(),
            task_id: None,
            parent_thread_id: None,
            fork_from_frame_id: None,
            active_model: None,
            pending_model: None,
            created_at: now,
            updated_at: now,
            turn_count: 0,
        }
    }

    pub fn for_task(mut self, task_id: TaskNodeId) -> Self {
        self.task_id = Some(task_id);
        self
    }

    pub fn with_fork(
        mut self,
        parent_thread_id: ThreadId,
        fork_from_frame_id: Option<String>,
    ) -> Self {
        self.parent_thread_id = Some(parent_thread_id);
        self.fork_from_frame_id = fork_from_frame_id;
        self
    }

    pub fn with_models(
        mut self,
        active_model: Option<String>,
        pending_model: Option<String>,
    ) -> Self {
        self.active_model = active_model;
        self.pending_model = pending_model;
        self
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn session_applies_plan_and_rejects_invalid_dag() {
        let project = Project::new("demo", "/tmp/demo");
        let mut session = Session::new(project.id.clone(), "workstream");
        assert_eq!(session.status, SessionStatus::Planning);

        let a = TaskNode::new("scout", "scout", WorkerRole::Scout);
        let b =
            TaskNode::new("implement", "implement", WorkerRole::Coder).depends_on([a.id.clone()]);
        session
            .apply_plan(TaskDag::new(vec![a, b]))
            .expect("valid plan");
        assert_eq!(session.status, SessionStatus::Running);

        let cyclic = TaskNode::new("x", "x", WorkerRole::Coder);
        let cyclic_id = cyclic.id.clone();
        let cyclic = cyclic.depends_on([cyclic_id]);
        assert!(session.apply_plan(TaskDag::new(vec![cyclic])).is_err());
    }

    #[test]
    fn worker_mappings_are_never_evicted() {
        let mut session = Session::new(ProjectId::new_v4(), "full");
        for idx in 0..MAX_WORKER_MAPPINGS {
            session
                .add_worker_mapping(WorkerMapping {
                    task_id: TaskNodeId::new(format!("t{idx}")),
                    path: format!("/wt/t{idx}"),
                    branch: format!("darkhorse/t{idx}"),
                })
                .expect("within cap");
        }
        let overflow = session.add_worker_mapping(WorkerMapping {
            task_id: TaskNodeId::new("extra"),
            path: "/wt/extra".to_owned(),
            branch: "darkhorse/extra".to_owned(),
        });
        assert!(matches!(
            overflow,
            Err(HierarchyError::TooManyWorktrees { .. })
        ));
        assert_eq!(session.worktrees.len(), MAX_WORKER_MAPPINGS);
        assert_eq!(session.worktrees[0].task_id.as_str(), "t0");
    }

    #[test]
    fn budget_charges_until_exhausted() {
        let mut budget = SessionBudget {
            max_total_tokens: 100,
            max_steps: 2,
            ..SessionBudget::default()
        };
        assert!(budget.charge(1, 60));
        assert!(!budget.charge(1, 60));
        assert!(budget.is_exhausted());
    }

    #[test]
    fn thread_info_serializes_role() {
        let project = Project::new("demo", "/tmp/demo");
        let session = Session::new(project.id.clone(), "ws");
        let thread = ThreadInfo::new(project.id, session.id, ThreadRole::Master, "master thread");
        let json = serde_json::to_value(&thread).expect("serialize");
        assert_eq!(json["role"], "master");
        let round_trip: ThreadInfo = serde_json::from_value(json).expect("deserialize");
        assert_eq!(round_trip, thread);
    }
}
