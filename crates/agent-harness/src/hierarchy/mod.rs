use agent_core::HierarchyStore;
use agent_core::session::copy_jsonl_frames_byte_for_byte;
use agent_protocol::{
    ControlStatusResult, HierarchySnapshotResult, Project, ProjectCreateParams, ProjectView,
    Session, SessionCreateParams, SessionId, SessionView, ThreadId, ThreadInfo,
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
}
