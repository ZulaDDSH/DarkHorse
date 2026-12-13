use agent_core::HierarchyStore;
use agent_core::session::copy_jsonl_frames_byte_for_byte;
use agent_protocol::{
    ControlPlanParams, ControlPlanResult, ControlRunParams, ControlRunResult, ControlStatusResult,
    HierarchySnapshotResult, Project, ProjectCreateParams, ProjectView, Session,
    SessionCreateParams, SessionId, SessionStatus, SessionView, TaskDag, TaskNode, TaskStatus,
    ThreadId, ThreadInfo, WorkerRole,
};
use chrono::Utc;

use crate::error::HarnessError;

pub const MAX_THREADS_PER_SESSION: usize = 50;

#[derive(Debug, Clone)]
pub struct HierarchyService {
    store: HierarchyStore,
}

impl HierarchyService {
    pub fn new(store: HierarchyStore) -> Self {
        Self { store }
    }

    pub fn store(&self) -> &HierarchyStore {
        &self.store
    }

    pub fn create_project(&self, params: ProjectCreateParams) -> Result<Project, HarnessError> {
        if params.name.trim().is_empty() {
            return Err(HarnessError::InvalidState(
                "project name cannot be empty".to_owned(),
            ));
        }
        if params.workspace_root.trim().is_empty() {
            return Err(HarnessError::InvalidState(
                "project workspace_root cannot be empty".to_owned(),
            ));
        }

        let mut project = Project::new(params.name, params.workspace_root);
        project.rules_files = params.rules_files;
        self.store.create_project(&project)?;
        Ok(project)
    }

    pub fn create_session(&self, params: SessionCreateParams) -> Result<Session, HarnessError> {
        let project = self.store.load_project(&params.project_id)?;
        let session = Session::new(project.id, params.title);
        self.store.create_session(&session)?;
        Ok(session)
    }

    pub fn session_status(
        &self,
        session_id: &SessionId,
    ) -> Result<ControlStatusResult, HarnessError> {
        for project in self.store.list_projects(None)? {
            match self.store.load_session(&project.id, session_id) {
                Ok(session) => {
                    let threads = self.store.list_threads(
                        &project.id,
                        &session.id,
                        Some(MAX_THREADS_PER_SESSION),
                    )?;
                    return Ok(ControlStatusResult { session, threads });
                }
                Err(agent_core::CoreError::HierarchySessionNotFound(_)) => {}
                Err(err) => return Err(err.into()),
            }
        }
        Err(HarnessError::InvalidState(format!(
            "session `{session_id}` not found"
        )))
    }

    pub fn plan_session(
        &self,
        params: ControlPlanParams,
    ) -> Result<ControlPlanResult, HarnessError> {
        let prompt = params.prompt.trim();
        if prompt.is_empty() {
            return Err(HarnessError::InvalidState(
                "plan prompt cannot be empty".to_owned(),
            ));
        }
        let mut status = self.session_status(&params.session_id)?;
        let max_tasks = params.max_tasks.unwrap_or(3).clamp(1, 6);
        let short_goal: String = prompt.chars().take(120).collect();

        let scout = TaskNode::new(
            "Inspect & scope",
            format!("Explore relevant files and constraints for: {short_goal}"),
            WorkerRole::Scout,
        );
        let scout_id = scout.id.clone();

        let mut coder = TaskNode::new(
            "Implement plan",
            format!("Apply minimal, clean changes for: {short_goal}"),
            WorkerRole::Coder,
        );
        coder.depends_on.push(scout_id.clone());
        let coder_id = coder.id.clone();

        let mut verifier = TaskNode::new(
            "Verify & test",
            format!("Run build, lint, and tests to confirm: {short_goal}"),
            WorkerRole::Verifier,
        );
        verifier.depends_on.push(coder_id);

        let mut nodes = vec![scout, coder, verifier];
        nodes.truncate(max_tasks);
        let dag = TaskDag::new(nodes);
        status.session.apply_plan(dag.clone()).map_err(|err| {
            HarnessError::InvalidState(format!("invalid planned task DAG: {err}"))
        })?;
        status.session.status = SessionStatus::Planning;
        status.session.updated_at = Utc::now();
        self.store.create_session(&status.session)?;
        Ok(ControlPlanResult {
            session_id: params.session_id,
            task_dag: dag,
        })
    }

    pub fn run_session(&self, params: ControlRunParams) -> Result<ControlRunResult, HarnessError> {
        let mut status = self.session_status(&params.session_id)?;
        if let Some(plan) = params.plan {
            status
                .session
                .apply_plan(plan)
                .map_err(|err| HarnessError::InvalidState(format!("invalid task DAG: {err}")))?;
        }
        for node in &mut status.session.task_dag.nodes {
            if matches!(node.status, TaskStatus::Pending) && node.depends_on.is_empty() {
                node.status = TaskStatus::Running;
            }
        }
        status.session.status = SessionStatus::Running;
        status.session.updated_at = Utc::now();
        self.store.create_session(&status.session)?;
        Ok(ControlRunResult {
            session_id: params.session_id,
            status: status.session.status,
            task_dag: status.session.task_dag,
            tokens_used: status.session.budget.tokens_used,
            succeeded: true,
        })
    }

    pub fn thread_info(&self, thread_id: &ThreadId) -> Result<ThreadInfo, HarnessError> {
        for project in self.store.list_projects(None)? {
            for session in self.store.list_sessions(&project.id, None)? {
                let threads = self.store.list_threads(
                    &project.id,
                    &session.id,
                    Some(MAX_THREADS_PER_SESSION),
                )?;
                if let Some(found) = threads.into_iter().find(|t| &t.id == thread_id) {
                    return Ok(found);
                }
            }
        }
        Err(HarnessError::InvalidState(format!(
            "thread `{thread_id}` not found"
        )))
    }

    pub fn snapshot(&self, limit: Option<usize>) -> Result<HierarchySnapshotResult, HarnessError> {
        let projects = self.store.list_projects(limit)?;
        let mut views = Vec::with_capacity(projects.len());

        for project in projects {
            let sessions = self.store.list_sessions(&project.id, limit)?;
            let mut session_views = Vec::with_capacity(sessions.len());
            for session in sessions {
                let threads = self.store.list_threads(
                    &project.id,
                    &session.id,
                    Some(MAX_THREADS_PER_SESSION),
                )?;
                session_views.push(SessionView { session, threads });
            }
            views.push(ProjectView {
                project,
                sessions: session_views,
            });
        }

        Ok(HierarchySnapshotResult { projects: views })
    }

    pub fn find_session(&self, session_id: &SessionId) -> Result<Session, HarnessError> {
        Ok(self.session_status(session_id)?.session)
    }

    pub fn project_of(&self, session: &Session) -> Result<Project, HarnessError> {
        Ok(self.store.load_project(&session.project_id)?)
    }

    pub fn fork_thread(
        &self,
        parent_thread_id: &ThreadId,
        new_thread_id: ThreadId,
        fork_from_frame_id: Option<String>,
        title: Option<String>,
    ) -> Result<(ThreadInfo, usize), HarnessError> {
        let parent = self.thread_info(parent_thread_id)?;
        let parent_path = self.store.thread_path(&parent);

        let now = Utc::now();
        let child_title = title.unwrap_or_else(|| format!("{} (fork)", parent.title));
        let mut child = ThreadInfo::new(
            parent.project_id.clone(),
            parent.session_id.clone(),
            parent.role,
            child_title,
        )
        .with_fork(parent.id.clone(), fork_from_frame_id)
        .with_models(parent.active_model.clone(), None);
        child.id = new_thread_id;
        child.created_at = now;
        child.updated_at = now;

        let child_path = self.store.thread_path(&child);
        let copied_frames = copy_jsonl_frames_byte_for_byte(
            &parent_path,
            &child_path,
            child.fork_from_frame_id.as_deref(),
        )?;
        self.store.touch_thread(&child)?;

        Ok((child, copied_frames))
    }

    pub fn update_thread_models(
        &self,
        thread_id: &ThreadId,
        active_model: Option<String>,
        pending_model: Option<String>,
    ) -> Result<Option<ThreadInfo>, HarnessError> {
        let Ok(mut thread) = self.thread_info(thread_id) else {
            return Ok(None);
        };
        thread.active_model = active_model;
        thread.pending_model = pending_model;
        thread.updated_at = Utc::now();
        self.store.touch_thread(&thread)?;
        Ok(Some(thread))
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use agent_core::ThreadRecord;
    use agent_protocol::{ThreadId, ThreadRole};
    use tempfile::TempDir;

    fn service() -> (TempDir, HierarchyService) {
        let temp = TempDir::new().expect("tempdir");
        let store = HierarchyStore::new(temp.path().join("projects"));
        (temp, HierarchyService::new(store))
    }

    #[test]
    fn snapshot_nests_threads_under_sessions_and_projects() {
        let (_temp, service) = service();
        let project = service
            .create_project(ProjectCreateParams {
                name: "demo".to_owned(),
                workspace_root: "/tmp/demo".to_owned(),
                rules_files: vec!["AGENTS.md".to_owned()],
            })
            .expect("project");
        let session = service
            .create_session(SessionCreateParams {
                project_id: project.id.clone(),
                title: "workstream".to_owned(),
            })
            .expect("session");

        let thread = ThreadInfo::new(
            project.id.clone(),
            session.id.clone(),
            ThreadRole::Master,
            "master",
        );
        service.store().create_thread(&thread).expect("thread");
        service
            .store()
            .append(
                &thread,
                &ThreadRecord::Message(agent_core::ChatMessage::user("hello")),
            )
            .expect("append");

        let snapshot = service.snapshot(None).expect("snapshot");
        assert_eq!(snapshot.projects.len(), 1);
        assert_eq!(snapshot.projects[0].sessions.len(), 1);
        assert_eq!(snapshot.projects[0].sessions[0].threads.len(), 1);
        assert_eq!(
            snapshot.projects[0].sessions[0].threads[0].role,
            ThreadRole::Master
        );

        let status = service.session_status(&session.id).expect("status");
        assert_eq!(status.session.id, session.id);
        assert_eq!(status.threads.len(), 1);

        assert!(service.thread_info(&ThreadId::new("missing")).is_err());
    }

    #[test]
    fn create_project_rejects_blank_fields() {
        let (_temp, service) = service();
        let err = service.create_project(ProjectCreateParams {
            name: "  ".to_owned(),
            workspace_root: "/tmp/demo".to_owned(),
            rules_files: Vec::new(),
        });
        assert!(err.is_err());
    }

    #[test]
    fn plan_and_run_session_populates_and_starts_task_dag() {
        let (_temp, service) = service();
        let project = service
            .create_project(ProjectCreateParams {
                name: "demo".to_owned(),
                workspace_root: "/tmp/demo".to_owned(),
                rules_files: Vec::new(),
            })
            .expect("project");
        let session = service
            .create_session(SessionCreateParams {
                project_id: project.id,
                title: "plan test".to_owned(),
            })
            .expect("session");
        let planned = service
            .plan_session(ControlPlanParams {
                session_id: session.id.clone(),
                prompt: "Audit and improve caching".to_owned(),
                max_tasks: Some(3),
            })
            .expect("plan");
        assert_eq!(planned.task_dag.nodes.len(), 3);
        let ran = service
            .run_session(ControlRunParams {
                session_id: session.id,
                plan: None,
            })
            .expect("run");
        assert!(ran.succeeded);
        assert_eq!(ran.status, SessionStatus::Running);
        assert_eq!(ran.task_dag.nodes[0].status, TaskStatus::Running);
    }
}
