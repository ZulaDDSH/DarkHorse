mod dispatch;
mod execute;
mod types;
mod worktree;

use std::path::{Path, PathBuf};

use agent_core::{ChatMessage, HierarchyStore, ThreadRecord};
use agent_protocol::{
    HarnessEvent, Project, ProjectId, Session, SessionId, SessionStatus, TaskDag, TaskStatus,
    ThreadInfo, ThreadRole, TurnId,
};
use agent_swarm::SwarmCoordinator;
use tokio::sync::broadcast;

use crate::error::ControlError;
use crate::plan::{HeuristicPlanner, TaskPlanner};

pub use types::{ControlConfig, ControlOutcome};

pub struct MasterController {
    store: HierarchyStore,
    coordinator: SwarmCoordinator,
    config: ControlConfig,
    planner: Box<dyn TaskPlanner>,
    workspace_root: PathBuf,
    event_tx: broadcast::Sender<HarnessEvent>,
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

    pub(crate) fn coordinator_clone(&self) -> SwarmCoordinator {
        self.coordinator.clone()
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
        for project in self.store.list_projects(None)? {
            match self.store.load_session(&project.id, session_id) {
                Ok(session) => return Ok(session),
                Err(agent_core::CoreError::HierarchySessionNotFound(_)) => {}
                Err(err) => return Err(err.into()),
            }
        }
        Err(ControlError::SessionNotFound(session_id.clone()))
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

    pub async fn run(
        &self,
        session: Session,
        prompt: Option<&str>,
        plan: Option<TaskDag>,
    ) -> Result<ControlOutcome, ControlError> {
        let mut session = session;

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

        let master = self.ensure_master_thread(&session)?;
        let turn_id = TurnId::new_v4();
        let mut threads = vec![master.clone()];

        session.set_status(SessionStatus::Running);
        self.store.create_session(&session)?;
        self.emit_session(&session);

        self.execute_dag(&mut session, &master, &turn_id, &mut threads)
            .await?;

        let mut gate = None;
        let dispatch_ok = session.task_dag.all_succeeded();

        if dispatch_ok && !self.config.gate.is_empty() {
            session.set_status(SessionStatus::Verifying);
            self.emit_session(&session);

            let report = self.config.gate.run(&self.workspace_root).await;
            let passed = report.passed;
            gate = Some(report);
            if !passed {
                session.set_status(SessionStatus::Failed);
                self.persist_and_emit(&mut session, &master)?;
                return Ok(ControlOutcome {
                    session_id: session.id.clone(),
                    status: session.status,
                    task_dag: session.task_dag.clone(),
                    gate,
                    tokens_used: session.budget.tokens_used,
                    threads,
                });
            }
        }

        if dispatch_ok {
            if self.config.use_worktrees {
                self.merge_worktrees(&mut session).await?;
            }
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

    pub(crate) fn emit_session(&self, session: &Session) {
        let _ = self.event_tx.send(HarnessEvent::SessionUpdated {
            project_id: session.project_id.clone(),
            session_id: session.id.clone(),
            status: session.status,
            task_dag: session.task_dag.clone(),
        });
    }
}

fn detect_rule_files(workspace_root: &Path) -> Vec<String> {
    ["AGENTS.md", "CLAUDE.md"]
        .iter()
        .filter(|name| workspace_root.join(name).is_file())
        .map(|name| (*name).to_owned())
        .collect()
}
