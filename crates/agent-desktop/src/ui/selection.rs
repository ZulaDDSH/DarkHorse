use agent_protocol::{Project, ProjectId, Session, SessionId, ThreadId, ThreadInfo};

use crate::state::{StudioSnapshot, ThreadView};

#[derive(Debug, Default, Clone)]
pub struct Selection {
    pub project: Option<ProjectId>,
    pub session: Option<SessionId>,
    pub thread: Option<ThreadId>,
}

impl Selection {
    pub fn project<'a>(&self, snapshot: &'a StudioSnapshot) -> Option<&'a Project> {
        let id = self.project.as_ref()?;
        snapshot
            .hierarchy
            .projects
            .iter()
            .map(|view| &view.project)
            .find(|project| &project.id == id)
    }

    pub fn session<'a>(&self, snapshot: &'a StudioSnapshot) -> Option<&'a Session> {
        let id = self.session.as_ref()?;
        snapshot
            .hierarchy
            .projects
            .iter()
            .flat_map(|view| view.sessions.iter())
            .map(|view| &view.session)
            .find(|session| &session.id == id)
    }

    pub fn session_view<'a>(
        &self,
        snapshot: &'a StudioSnapshot,
    ) -> Option<&'a agent_protocol::SessionView> {
        let id = self.session.as_ref()?;
        snapshot
            .hierarchy
            .projects
            .iter()
            .flat_map(|view| view.sessions.iter())
            .find(|view| &view.session.id == id)
    }

    pub fn thread_view<'a>(&self, snapshot: &'a StudioSnapshot) -> Option<&'a ThreadView> {
        let id = self.thread.as_ref()?;
        snapshot
            .threads
            .iter()
            .find(|view| &view.summary.thread_id == id)
    }

    pub fn thread_info<'a>(&self, snapshot: &'a StudioSnapshot) -> Option<&'a ThreadInfo> {
        let id = self.thread.as_ref()?;
        snapshot
            .hierarchy
            .projects
            .iter()
            .flat_map(|view| view.sessions.iter())
            .flat_map(|view| view.threads.iter())
            .find(|info| &info.id == id)
    }

    pub fn label(&self, snapshot: &StudioSnapshot) -> String {
        let mut parts = Vec::new();
        if let Some(project) = self.project(snapshot) {
            parts.push(project.name.clone());
        }
        if let Some(session) = self.session(snapshot) {
            parts.push(session.title.clone());
        }
        if let Some(view) = self.thread_view(snapshot) {
            parts.push(thread_title(view));
        } else if let Some(info) = self.thread_info(snapshot) {
            parts.push(info.title.clone());
        }
        if parts.is_empty() {
            "no active project".to_owned()
        } else {
            parts.join("  /  ")
        }
    }
}

pub fn thread_title(view: &ThreadView) -> String {
    view.summary
        .title
        .clone()
        .unwrap_or_else(|| view.summary.thread_id.as_str().to_owned())
}
