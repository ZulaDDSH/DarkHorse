pub mod auto_queue;
mod lifecycle;
mod run_lock;
pub mod scheduler;

pub use auto_queue::{AutoQueueConfig, AutoQueueWorker};
pub use lifecycle::cancel_stored_session;
pub use scheduler::ScheduleRunner;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use agent_core::{ChatMessage, HierarchyStore, ThreadRecord, truncate_head_tail};
use agent_protocol::hierarchy::dag::MAX_TASK_NODES;
use agent_protocol::{
    HarnessEvent, Project, ProjectId, Session, SessionId, SessionStatus, TaskDag, TaskNode,
    TaskNodeId, TaskScope, TaskStatus, ThreadInfo, ThreadRole, TurnId, WorkerRole,
};
use agent_swarm::{AgentRole, AgentScope, SubAgentTask, SwarmBudget, SwarmCoordinator, SwarmPlan};
use tokio::sync::broadcast;
use tokio::task::JoinSet;
use tracing::warn;

use crate::control::run_lock::RunLock;
use crate::error::ControlError;
use crate::lock::DEFAULT_REPO_LOCK_WAIT;
use crate::plan::{HeuristicPlanner, TaskPlanner};
use crate::verification::{GateReport, VerificationGate};
use crate::worktree::WorktreeManager;

const MAX_THREAD_SUMMARY_CHARS: usize = 2_000;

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
    pub repo_lock_wait: Duration,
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
            repo_lock_wait: DEFAULT_REPO_LOCK_WAIT,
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

pub struct MasterController {
    store: HierarchyStore,
    coordinator: SwarmCoordinator,
    config: ControlConfig,
    planner: Box<dyn TaskPlanner>,
    workspace_root: PathBuf,
    event_tx: broadcast::Sender<HarnessEvent>,
    scoped: bool,
}

impl std::fmt::Debug for MasterController {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MasterController")
            .field("config", &self.config)
            .field("workspace_root", &self.workspace_root)
            .field("planner", &self.planner)
            .finish_non_exhaustive()
    }
}

impl MasterController {
    pub fn new(
        store: HierarchyStore,
        coordinator: SwarmCoordinator,
        event_tx: broadcast::Sender<HarnessEvent>,
        workspace_root: PathBuf,
        config: ControlConfig,
    ) -> Self {
        Self {
            store,
            coordinator,
            config,
            planner: Box::new(HeuristicPlanner::new()),
            workspace_root,
            event_tx,
            scoped: false,
        }
    }

    pub fn with_planner<P: TaskPlanner + 'static>(mut self, planner: P) -> Self {
        self.planner = Box::new(planner);
        self
    }

    pub fn store(&self) -> &HierarchyStore {
        &self.store
    }

    pub fn config(&self) -> &ControlConfig {
        &self.config
    }

    pub fn workspace_root(&self) -> &Path {
        &self.workspace_root
    }

    /// Keep reading project hooks from `root` when the workspace is a worker worktree.
    pub fn with_hooks_root(mut self, root: PathBuf) -> Self {
        self.coordinator = self.coordinator.with_hooks_root(root);
        self
    }

    pub fn scoped_for_worktree(
        &self,
        exec_dir: PathBuf,
        budgets: Option<std::sync::Arc<agent_core::ProviderBudgetStore>>,
    ) -> Result<Self, ControlError> {
        let mut config = self.config.clone();
        config.use_worktrees = false;
        let scoped = self.coordinator.with_workspace_root(exec_dir.clone())?;
        let coordinator = match budgets {
            Some(store) => scoped.with_budget_store(store),
            None => scoped,
        };
        Ok(Self {
            store: self.store.clone(),
            coordinator,
            config,
            planner: Box::new(HeuristicPlanner::new()),
            workspace_root: exec_dir,
            event_tx: self.event_tx.clone(),
            scoped: true,
        })
    }

    pub fn ensure_project(
        &self,
        name: &str,
        workspace_root: &Path,
    ) -> Result<Project, ControlError> {
        let canonical = workspace_root
            .canonicalize()
            .unwrap_or_else(|_| workspace_root.to_path_buf());
        let wanted = canonical.to_string_lossy().into_owned();

        for project in self.store.list_projects(None)? {
            if project.workspace_root == wanted {
                return Ok(project);
            }
        }

        let mut project = Project::new(name, wanted);
        project.rules_files = detect_rule_files(&canonical);
        self.store.create_project(&project)?;
        Ok(project)
    }

    pub fn create_session(
        &self,
        project_id: &ProjectId,
        title: &str,
    ) -> Result<Session, ControlError> {
        let project = self
            .store
            .load_project(project_id)
            .map_err(|_| ControlError::ProjectNotFound(project_id.clone()))?;
        let session = Session::new(project.id.clone(), title);
        self.store.create_session(&session)?;
        Ok(session)
    }

    pub fn find_session(&self, session_id: &SessionId) -> Result<Session, ControlError> {
        lifecycle::find_session_in(&self.store, session_id)
    }

    pub fn list_threads(&self, session: &Session) -> Result<Vec<ThreadInfo>, ControlError> {
        Ok(self
            .store
            .list_threads(&session.project_id, &session.id, None)?)
    }

    pub fn plan_session(
        &self,
        session: &mut Session,
        prompt: &str,
    ) -> Result<TaskDag, ControlError> {
        let dag = self.planner.plan(prompt, self.config.max_tasks);
        session.apply_plan(dag.clone())?;
        self.store.create_session(session)?;
        self.emit_session(session);
        Ok(dag)
    }

    #[allow(clippy::too_many_lines)]
    pub async fn run(
        &self,
        session: Session,
        prompt: Option<&str>,
        plan: Option<TaskDag>,
    ) -> Result<ControlOutcome, ControlError> {
        let project = self.session_project(&session)?;
        let _lock = RunLock::acquire(&self.store, &session)?;
        // A copy loaded while another run held the lock is out of date.
        let mut session = self
            .stored_session(&session)?
            .filter(|stored| {
                stored.status == SessionStatus::Cancelled || stored.updated_at > session.updated_at
            })
            .unwrap_or(session);
        if session.status == SessionStatus::Cancelled {
            return Ok(ControlOutcome {
                session_id: session.id.clone(),
                status: session.status,
                task_dag: session.task_dag.clone(),
                gate: None,
                tokens_used: session.budget.tokens_used,
                threads: Vec::new(),
            });
        }
        let coordinator = self.coordinator.with_baseline_sandbox(&project.sandbox)?;
        // Worktrees tracked by an unfinished run still have to be merged.
        let merge_tracked = self.config.use_worktrees || session.status != SessionStatus::Completed;
        session.task_dag.reset_interrupted();

        if let Some(dag) = plan {
            session.apply_plan(dag)?;
        } else if session.task_dag.is_empty() {
            let Some(prompt) = prompt else {
                return Err(ControlError::EmptyPlan(session.id.clone()));
            };
            self.plan_session(&mut session, prompt)?;
        }

        if session.task_dag.is_empty() {
            return Err(ControlError::EmptyPlan(session.id.clone()));
        }

        // Only a node of this plan that has already run has work to merge.
        session.worktrees.retain(|mapping| {
            session
                .task_dag
                .node(&mapping.task_id)
                .is_some_and(|node| node.status != TaskStatus::Pending)
        });

        let master = self.ensure_master_thread(&session)?;
        let turn_id = TurnId::new_v4();
        let mut threads = vec![master.clone()];

        session.set_status(SessionStatus::Running);
        self.store.create_session(&session)?;
        self.emit_session(&session);

        self.execute_dag(&mut session, &coordinator, &master, &turn_id, &mut threads)
            .await?;

        let mut gate = None;
        let mut dispatch_ok = session.task_dag.all_succeeded() && !self.is_cancelled(&session)?;
        let manager = self.worktree_manager();

        let mut integration: Option<(String, String)> = None;
        // Held until the target branch is checked out again.
        let mut repo_lock = None;
        if dispatch_ok && merge_tracked && !session.worktrees.is_empty() {
            match manager.lock_repository().await {
                Ok(lock) => {
                    repo_lock = Some(lock);
                    // The wait can be long; a cancel made meanwhile skips integration.
                    dispatch_ok = !self.is_cancelled(&session)?;
                }
                Err(err) => {
                    warn!(error = %err, "cannot lock the repository for integration");
                    dispatch_ok = false;
                }
            }
        }
        if dispatch_ok && repo_lock.is_some() {
            match manager.begin_integration(session.id.as_ref()).await {
                Ok((original, branch)) => {
                    let mut merge_error = None;
                    for mapping in session.worktrees.clone() {
                        if let Err(err) = manager.merge(&mapping).await {
                            let _ = manager.abort_merge().await;
                            merge_error = Some(err);
                            break;
                        }
                    }
                    if let Some(err) = merge_error {
                        warn!(error = %err, "worktree merge failed; integration aborted");
                        let _ = manager.checkout_branch(&original).await;
                        let _ = manager.delete_branch(&branch).await;
                        dispatch_ok = false;
                    } else {
                        integration = Some((original, branch));
                    }
                }
                Err(err) => {
                    warn!(error = %err, "cannot start worktree integration branch");
                    dispatch_ok = false;
                }
            }
        }

        if dispatch_ok && !self.config.gate.is_empty() {
            session.set_status(SessionStatus::Verifying);
            self.emit_session(&session);

            let report = self.config.gate.run(&self.workspace_root).await;
            if !report.passed {
                dispatch_ok = false;
            }
            gate = Some(report);
        }

        let verified =
            gate.as_ref().is_none_or(|report| report.passed) && !self.is_cancelled(&session)?;
        if let Some((original, branch)) = integration {
            let back_on_original = manager.checkout_branch(&original).await.is_ok();
            let mut integrated = false;
            if verified && back_on_original && manager.fast_forward(&branch).await.is_ok() {
                integrated = true;
            }
            if back_on_original {
                let _ = manager.delete_branch(&branch).await;
            } else {
                warn!(branch = %branch, "repository is still on the integration branch; delete it by hand");
            }
            if integrated {
                for mapping in session.worktrees.clone() {
                    if let Err(err) = manager.remove(&mapping).await {
                        warn!(worktree = %mapping.path, error = %err, "failed to remove merged worktree");
                    }
                }
            } else {
                dispatch_ok = false;
            }
        }

        if self.is_cancelled(&session)? {
            session.set_status(SessionStatus::Cancelled);
        } else if dispatch_ok {
            session.set_status(SessionStatus::Completed);
        } else {
            session.set_status(SessionStatus::Failed);
        }

        self.persist_and_emit(&mut session, &master)?;

        Ok(ControlOutcome {
            session_id: session.id.clone(),
            status: session.status,
            task_dag: session.task_dag.clone(),
            gate,
            tokens_used: session.budget.tokens_used,
            threads,
        })
    }

    #[allow(clippy::too_many_lines)]
    async fn execute_dag(
        &self,
        session: &mut Session,
        coordinator: &SwarmCoordinator,
        master: &ThreadInfo,
        turn_id: &TurnId,
        threads: &mut Vec<ThreadInfo>,
    ) -> Result<(), ControlError> {
        let mut iterations = 0usize;
        let max_iterations = MAX_TASK_NODES.saturating_mul(2);
        let mut repository_blocked = false;

        while !session.task_dag.is_complete() {
            if self.is_cancelled(session)? {
                session.set_status(SessionStatus::Cancelled);
                session.task_dag.skip_pending();
                break;
            }
            // Blocked tasks stay `Pending`: a rerun never resets `Failed` or `Skipped`.
            if repository_blocked {
                break;
            }
            iterations += 1;
            if iterations > max_iterations {
                session.task_dag.skip_pending();
                break;
            }
            if session.budget.is_exhausted() {
                session.task_dag.skip_pending();
                break;
            }

            let ready = session.task_dag.ready_ids();
            if ready.is_empty() {
                session.task_dag.skip_pending();
                break;
            }

            let concurrency = session.budget.max_concurrency.max(1);
            let steps_left =
                usize::try_from(session.budget.remaining_steps()).unwrap_or(usize::MAX);
            let batch: Vec<TaskNodeId> = ready
                .into_iter()
                .take(concurrency.min(steps_left))
                .collect();
            let mut tokens_left = session.budget.remaining_tokens();
            let mut dispatched = Vec::with_capacity(batch.len());

            for id in batch {
                if tokens_left == 0 {
                    break;
                }
                let Some(mut node) = session.task_dag.node(&id).cloned() else {
                    continue;
                };

                if self.config.use_worktrees
                    && node.role == WorkerRole::Coder
                    && matches!(node.scope, TaskScope::Workspace { .. })
                {
                    let manager = self.worktree_manager();
                    match manager.create_for(&session.id, &node.id).await {
                        Ok(mapping) => {
                            node.scope = TaskScope::Worktree {
                                path: mapping.path.clone(),
                                branch: mapping.branch.clone(),
                            };
                            if let Err(err) = session.add_worker_mapping(mapping.clone()) {
                                warn!(task = %node.id, error = %err, "cannot track another worker worktree; failing the task");
                                if let Err(remove_err) = manager.remove(&mapping).await {
                                    warn!(worktree = %mapping.path, error = %remove_err, "failed to remove untracked worktree");
                                }
                                session.task_dag.set_status(&node.id, TaskStatus::Failed);
                                continue;
                            }
                        }
                        Err(
                            err @ (ControlError::RepositoryBusy(_)
                            | ControlError::InterruptedRun { .. }),
                        ) => {
                            warn!(task = %node.id, error = %err, "repository unavailable; leaving the task pending for a rerun");
                            repository_blocked = true;
                            break;
                        }
                        Err(err) => {
                            warn!(task = %node.id, error = %err, "worktree creation failed; failing the task instead of falling back to the primary workspace");
                            session.task_dag.set_status(&node.id, TaskStatus::Failed);
                            continue;
                        }
                    }
                }

                let worker = ThreadInfo::new(
                    session.project_id.clone(),
                    session.id.clone(),
                    ThreadRole::Worker,
                    format!("{}: {}", node.role.as_str(), node.title),
                )
                .for_task(node.id.clone());
                self.store.create_thread(&worker)?;
                self.store.append(
                    &worker,
                    &ThreadRecord::Message(ChatMessage::user(node.objective.clone())),
                )?;
                threads.push(worker);

                session.task_dag.set_status(&node.id, TaskStatus::Running);
                node.token_budget = node.token_budget.max(1).min(tokens_left);
                tokens_left -= node.token_budget;
                dispatched.push(node);
            }

            if dispatched.is_empty() && repository_blocked {
                continue;
            }
            if dispatched.is_empty() || self.save_progress(session)? {
                session.task_dag.skip_pending();
                break;
            }
            self.emit_session(session);

            let mut join: JoinSet<(TaskNodeId, Result<WorkerOutcome, String>, u64)> =
                JoinSet::new();
            for node in dispatched {
                let coordinator = coordinator.clone();
                let master_id = master.id.clone();
                let turn = turn_id.clone();
                let model = self.config.default_model.clone();
                let steps = self.config.max_steps_per_task;
                let timeout_ms = self.config.task_timeout_ms;
                let retries = self.config.max_retries;

                join.spawn(async move {
                    let mut node = node;
                    let allowance = node.token_budget;
                    let mut attempt = 0usize;
                    let mut spent = 0u64;
                    loop {
                        node.token_budget = allowance.saturating_sub(spent);
                        let attempt_tokens = Arc::new(AtomicU64::new(0));
                        let outcome = dispatch_node(
                            &coordinator,
                            &node,
                            &master_id,
                            &turn,
                            model.clone(),
                            steps,
                            timeout_ms,
                            Arc::clone(&attempt_tokens),
                        )
                        .await;
                        spent = spent.saturating_add(attempt_tokens.load(Ordering::Relaxed));
                        match outcome {
                            Ok(ok) => return (node.id.clone(), Ok(ok), spent),
                            Err(err) if attempt < retries && spent < allowance => {
                                attempt += 1;
                                warn!(task = %node.id, error = %err, "retrying worker task");
                            }
                            Err(err) => return (node.id.clone(), Err(err.to_string()), spent),
                        }
                    }
                });
            }

            while let Some(joined) = join.join_next().await {
                match joined {
                    Ok((id, Ok(outcome), spent)) => {
                        let status = if outcome.succeeded {
                            TaskStatus::Succeeded
                        } else {
                            TaskStatus::Failed
                        };
                        session.task_dag.set_status(&id, status);
                        session.budget.charge(1, spent);
                        if let Err(err) = self.commit_worktree(session, &id).await {
                            warn!(task = %id, error = %err, "failed to commit worker worktree; failing the task");
                            session.task_dag.set_status(&id, TaskStatus::Failed);
                        }

                        if let Some(worker) =
                            threads.iter().find(|t| t.task_id.as_ref() == Some(&id))
                        {
                            let reply =
                                truncate_head_tail(&outcome.summary, MAX_THREAD_SUMMARY_CHARS, 40);
                            self.store.append(
                                worker,
                                &ThreadRecord::Message(ChatMessage::assistant(reply.content)),
                            )?;
                            let mut updated = worker.clone();
                            updated.turn_count = updated.turn_count.saturating_add(1);
                            updated.updated_at = chrono::Utc::now();
                            self.store.touch_thread(&updated)?;
                        }
                    }
                    Ok((id, Err(reason), spent)) => {
                        session.task_dag.set_status(&id, TaskStatus::Failed);
                        session.budget.charge(1, spent);
                        warn!(task = %id, error = %reason, "worker task failed");
                    }
                    Err(join_err) => {
                        warn!(error = %join_err, "worker task join error");
                        session.task_dag.skip_pending();
                    }
                }
                self.save_progress(session)?;
                self.emit_session(session);
            }
        }

        Ok(())
    }

    async fn commit_worktree(
        &self,
        session: &Session,
        task_id: &TaskNodeId,
    ) -> Result<(), ControlError> {
        let Some(mapping) = session
            .worktrees
            .iter()
            .find(|mapping| &mapping.task_id == task_id)
            .cloned()
        else {
            return Ok(());
        };
        let manager = self.worktree_manager();
        let message = format!("darkhorse worker {}", mapping.task_id);
        manager.commit_all(&mapping, &message).await?;
        Ok(())
    }

    fn worktree_manager(&self) -> WorktreeManager {
        WorktreeManager::new(
            self.workspace_root.clone(),
            self.config.worktree_root.clone(),
        )
        .with_lock_wait(self.config.repo_lock_wait)
    }

    fn ensure_master_thread(&self, session: &Session) -> Result<ThreadInfo, ControlError> {
        let existing = self
            .store
            .list_threads(&session.project_id, &session.id, None)?;
        if let Some(master) = existing
            .into_iter()
            .find(|thread| matches!(thread.role, ThreadRole::Master))
        {
            return Ok(master);
        }

        let master = ThreadInfo::new(
            session.project_id.clone(),
            session.id.clone(),
            ThreadRole::Master,
            session.title.clone(),
        );
        self.store.create_thread(&master)?;
        Ok(master)
    }

    fn persist_and_emit(
        &self,
        session: &mut Session,
        master: &ThreadInfo,
    ) -> Result<(), ControlError> {
        let summary = format!(
            "Session {} {} — tokens {}/{}, tasks {}/{}",
            session.id,
            session.status.as_str(),
            session.budget.tokens_used,
            session.budget.max_total_tokens,
            session
                .task_dag
                .nodes
                .iter()
                .filter(|node| node.status == TaskStatus::Succeeded)
                .count(),
            session.task_dag.nodes.len()
        );

        self.store.append(
            master,
            &ThreadRecord::Message(ChatMessage::assistant(summary)),
        )?;
        let mut updated = master.clone();
        updated.turn_count = updated.turn_count.saturating_add(1);
        updated.updated_at = chrono::Utc::now();
        self.store.touch_thread(&updated)?;

        self.store.create_session(session)?;
        self.emit_session(session);
        Ok(())
    }

    fn emit_session(&self, session: &Session) {
        let _ = self.event_tx.send(HarnessEvent::SessionUpdated {
            project_id: session.project_id.clone(),
            session_id: session.id.clone(),
            status: session.status,
            task_dag: session.task_dag.clone(),
        });
    }
}

#[derive(Debug, Clone)]
struct WorkerOutcome {
    succeeded: bool,
    summary: String,
}

#[allow(clippy::too_many_arguments)]
async fn dispatch_node(
    coordinator: &SwarmCoordinator,
    node: &TaskNode,
    thread_id: &agent_protocol::ThreadId,
    turn_id: &TurnId,
    model: String,
    steps: usize,
    timeout_ms: u64,
    tokens: Arc<AtomicU64>,
) -> Result<WorkerOutcome, ControlError> {
    let role = match node.role {
        WorkerRole::Scout => AgentRole::Explorer,
        WorkerRole::Coder => AgentRole::Implementer,
        WorkerRole::Verifier => AgentRole::Verifier,
        _ => {
            return Err(ControlError::InvalidConfig(format!(
                "unsupported worker role `{}`",
                node.role.as_str()
            )));
        }
    };

    let scope = match &node.scope {
        TaskScope::ReadOnly { allowed_paths } => AgentScope::ReadOnlySlice {
            allowed_paths: allowed_paths.iter().map(PathBuf::from).collect(),
        },
        TaskScope::Workspace { root } => AgentScope::WorkspaceScoped {
            root: PathBuf::from(root),
        },
        TaskScope::Worktree { path, .. } => AgentScope::GitWorktree {
            path: PathBuf::from(path),
        },
        _ => return Err(ControlError::InvalidConfig("unknown task scope".to_owned())),
    };

    let task = SubAgentTask {
        model: Some(model),
        ..SubAgentTask::new(role, node.objective.clone(), scope)
    };
    let budget = SwarmBudget {
        max_concurrency: 1,
        max_steps_per_agent: steps.max(1),
        max_total_tokens: node.token_budget.max(1),
        timeout_ms: timeout_ms.max(1),
    };
    let objective = node.title.clone();

    let plan = match role {
        AgentRole::Implementer => SwarmPlan {
            objective,
            explorers: Vec::new(),
            implementer: Some(task),
            verifier: None,
            budget,
        },
        AgentRole::Verifier => SwarmPlan {
            objective,
            explorers: Vec::new(),
            implementer: None,
            verifier: Some(task),
            budget,
        },
        _ => SwarmPlan {
            objective,
            explorers: vec![task],
            implementer: None,
            verifier: None,
            budget,
        },
    };

    let report = coordinator
        .run_plan_metered(thread_id, turn_id, plan, tokens)
        .await?;
    let summary = report
        .implementer_result
        .as_ref()
        .map(|result| result.summary.clone())
        .or_else(|| report.verifier_result.as_ref().map(|r| r.summary.clone()))
        .or_else(|| report.explorer_results.first().map(|r| r.summary.clone()))
        .unwrap_or_default();

    Ok(WorkerOutcome {
        succeeded: report.succeeded,
        summary,
    })
}

fn detect_rule_files(workspace_root: &Path) -> Vec<String> {
    ["AGENTS.md", "CLAUDE.md"]
        .iter()
        .filter(|name| workspace_root.join(name).is_file())
        .map(|name| (*name).to_owned())
        .collect()
}
