use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use agent_protocol::{
    HarnessEvent, Project, ProjectId, Session, SessionId, StdioCodec, ThreadInfo,
};
use serde::{Deserialize, Serialize};
use tracing::warn;

use crate::error::CoreError;
use crate::provider::ChatMessage;

pub const MAX_LIST_LIMIT: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "record", rename_all = "snake_case")]
#[non_exhaustive]
pub enum ThreadRecord {
    Header(ThreadInfo),
    Message(ChatMessage),
    Event(HarnessEvent),
}

#[derive(Debug, Clone)]
pub struct HierarchyStore {
    root_dir: PathBuf,
    codec: StdioCodec,
}

impl HierarchyStore {
    pub fn new(root_dir: PathBuf) -> Self {
        Self {
            root_dir,
            codec: StdioCodec::default(),
        }
    }

    pub fn root_dir(&self) -> &Path {
        &self.root_dir
    }

    pub fn project_dir(&self, project_id: &ProjectId) -> PathBuf {
        self.root_dir.join(sanitize(project_id.as_str()))
    }

    pub fn session_dir(&self, project_id: &ProjectId, session_id: &SessionId) -> PathBuf {
        self.project_dir(project_id)
            .join("sessions")
            .join(sanitize(session_id.as_str()))
    }

    pub fn thread_path(&self, thread: &ThreadInfo) -> PathBuf {
        self.session_dir(&thread.project_id, &thread.session_id)
            .join("threads")
            .join(format!("{}.jsonl", sanitize(thread.id.as_str())))
    }

    pub fn create_project(&self, project: &Project) -> Result<(), CoreError> {
        let dir = self.project_dir(&project.id);
        fs::create_dir_all(&dir)?;
        write_json_atomic(&dir.join("project.json"), project)
    }

    pub fn load_project(&self, project_id: &ProjectId) -> Result<Project, CoreError> {
        let path = self.project_dir(project_id).join("project.json");
        if !path.is_file() {
            return Err(CoreError::ProjectNotFound(project_id.clone()));
        }
        let raw = fs::read_to_string(&path)?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub fn list_projects(&self, limit: Option<usize>) -> Result<Vec<Project>, CoreError> {
        if !self.root_dir.exists() {
            return Ok(Vec::new());
        }

        let mut projects = Vec::new();
        for entry in fs::read_dir(&self.root_dir)? {
            let entry = entry?;
            let path = entry.path().join("project.json");
            if !path.is_file() {
                continue;
            }
            match fs::read_to_string(&path)
                .map_err(CoreError::from)
                .and_then(|raw| serde_json::from_str::<Project>(&raw).map_err(CoreError::from))
            {
                Ok(project) => projects.push(project),
                Err(err) => {
                    warn!(path = %path.display(), error = %err, "skipping unreadable project");
                }
            }
        }

        projects.sort_by_key(|a| std::cmp::Reverse(a.updated_at));
        projects.truncate(bound(limit));
        Ok(projects)
    }

    pub fn create_session(&self, session: &Session) -> Result<(), CoreError> {
        let dir = self.session_dir(&session.project_id, &session.id);
        fs::create_dir_all(&dir)?;
        write_json_atomic(&dir.join("session.json"), session)
    }

    pub fn load_session(
        &self,
        project_id: &ProjectId,
        session_id: &SessionId,
    ) -> Result<Session, CoreError> {
        let path = self
            .session_dir(project_id, session_id)
            .join("session.json");
        if !path.is_file() {
            return Err(CoreError::HierarchySessionNotFound(session_id.clone()));
        }
        let raw = fs::read_to_string(&path)?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub fn list_sessions(
        &self,
        project_id: &ProjectId,
        limit: Option<usize>,
    ) -> Result<Vec<Session>, CoreError> {
        let sessions_dir = self.project_dir(project_id).join("sessions");
        if !sessions_dir.exists() {
            return Ok(Vec::new());
        }

        let mut sessions = Vec::new();
        for entry in fs::read_dir(&sessions_dir)? {
            let path = entry?.path().join("session.json");
            if !path.is_file() {
                continue;
            }
            match fs::read_to_string(&path)
                .map_err(CoreError::from)
                .and_then(|raw| serde_json::from_str::<Session>(&raw).map_err(CoreError::from))
            {
                Ok(session) => sessions.push(session),
                Err(err) => {
                    warn!(path = %path.display(), error = %err, "skipping unreadable session");
                }
            }
        }

        sessions.sort_by_key(|a| std::cmp::Reverse(a.updated_at));
        sessions.truncate(bound(limit));
        Ok(sessions)
    }

    pub fn create_thread(&self, thread: &ThreadInfo) -> Result<(), CoreError> {
        if let Some(parent) = self.thread_path(thread).parent() {
            fs::create_dir_all(parent)?;
        }
        let path = self.thread_path(thread);
        let line = self
            .codec
            .encode_line(&ThreadRecord::Header(thread.clone()))?;
        fs::write(path, line)?;
        Ok(())
    }

    pub fn append(&self, thread: &ThreadInfo, record: &ThreadRecord) -> Result<(), CoreError> {
        if let Some(parent) = self.thread_path(thread).parent() {
            fs::create_dir_all(parent)?;
        }
        let path = self.thread_path(thread);
        let line = self.codec.encode_line(record)?;
        let mut file = OpenOptions::new().create(true).append(true).open(&path)?;
        file.write_all(line.as_bytes())?;
        file.flush()?;
        Ok(())
    }

    pub fn touch_thread(&self, thread: &ThreadInfo) -> Result<(), CoreError> {
        self.append(thread, &ThreadRecord::Header(thread.clone()))
    }

    pub fn load_thread(&self, thread: &ThreadInfo) -> Result<Vec<ThreadRecord>, CoreError> {
        let path = self.thread_path(thread);
        if !path.is_file() {
            return Err(CoreError::ThreadNotFound(thread.id.clone()));
        }
        self.load_thread_from_path(&path)
    }

    pub fn list_threads(
        &self,
        project_id: &ProjectId,
        session_id: &SessionId,
        limit: Option<usize>,
    ) -> Result<Vec<ThreadInfo>, CoreError> {
        let dir = self.session_dir(project_id, session_id).join("threads");
        if !dir.exists() {
            return Ok(Vec::new());
        }

        let mut threads = Vec::new();
        for entry in fs::read_dir(&dir)? {
            let path = entry?.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("jsonl") {
                continue;
            }
            match self.load_thread_from_path(&path) {
                Ok(records) => {
                    if let Some(header) = latest_header(&records) {
                        threads.push(header);
                    }
                }
                Err(err) => {
                    warn!(path = %path.display(), error = %err, "skipping unreadable thread");
                }
            }
        }

        threads.sort_by_key(|a| std::cmp::Reverse(a.updated_at));
        threads.truncate(bound(limit));
        Ok(threads)
    }

    pub fn replay_messages(&self, thread: &ThreadInfo) -> Result<Vec<ChatMessage>, CoreError> {
        let records = self.load_thread(thread)?;
        Ok(records
            .into_iter()
            .filter_map(|record| match record {
                ThreadRecord::Message(message) => Some(message),
                _ => None,
            })
            .collect())
    }

    pub fn load_thread_from_path_pub(&self, path: &Path) -> Result<Vec<ThreadRecord>, CoreError> {
        self.load_thread_from_path(path)
    }

    fn load_thread_from_path(&self, path: &Path) -> Result<Vec<ThreadRecord>, CoreError> {
        let content = fs::read_to_string(path)?;
        let lines: Vec<&str> = content.lines().collect();
        let last_non_empty = lines
            .iter()
            .enumerate()
            .rev()
            .find(|(_, line)| !line.trim().is_empty())
            .map(|(idx, _)| idx);

        let mut records = Vec::new();
        for (idx, line) in lines.iter().enumerate() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            match self.codec.decode_line::<ThreadRecord>(trimmed) {
                Ok(record) => records.push(record),
                Err(err) => {
                    if Some(idx) == last_non_empty {
                        warn!(
                            path = %path.display(),
                            line = idx + 1,
                            error = %err,
                            "discarding incomplete trailing thread frame"
                        );
                    } else {
                        return Err(CoreError::SessionCorrupted {
                            path: path.to_path_buf(),
                            line: idx + 1,
                            reason: err.to_string(),
                        });
                    }
                }
            }
        }
        Ok(records)
    }
}

impl ThreadRecord {
    pub fn into_header(self) -> Option<ThreadInfo> {
        match self {
            Self::Header(info) => Some(info),
            _ => None,
        }
    }
}

fn latest_header(records: &[ThreadRecord]) -> Option<ThreadInfo> {
    records.iter().rev().find_map(|record| match record {
        ThreadRecord::Header(info) => Some(info.clone()),
        _ => None,
    })
}

fn bound(limit: Option<usize>) -> usize {
    limit.map_or(MAX_LIST_LIMIT, |value| value.clamp(1, MAX_LIST_LIMIT))
}

fn sanitize(id: &str) -> String {
    id.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> Result<(), CoreError> {
    let serialized = serde_json::to_string_pretty(value)?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, serialized)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use agent_protocol::{ProjectId, SessionId, ThreadRole};
    use tempfile::TempDir;

    fn store() -> (TempDir, HierarchyStore) {
        let temp = TempDir::new().expect("tempdir");
        let store = HierarchyStore::new(temp.path().join("projects"));
        (temp, store)
    }

    #[test]
    fn persists_and_replays_the_full_hierarchy() {
        let (temp, store) = store();
        let project = Project::new("demo", "/tmp/demo");
        store.create_project(&project).expect("project");
        assert_eq!(store.load_project(&project.id).expect("load").name, "demo");
        assert_eq!(store.list_projects(None).expect("projects").len(), 1);

        let session = Session::new(project.id.clone(), "workstream");
        store.create_session(&session).expect("session");
        assert_eq!(
            store
                .list_sessions(&project.id, None)
                .expect("sessions")
                .len(),
            1
        );

        let thread = ThreadInfo::new(
            project.id.clone(),
            session.id.clone(),
            ThreadRole::Worker,
            "worker thread",
        );
        store.create_thread(&thread).expect("thread");
        store
            .append(
                &thread,
                &ThreadRecord::Message(ChatMessage::user("inspect the crate")),
            )
            .expect("append user");
        store
            .append(
                &thread,
                &ThreadRecord::Message(ChatMessage::assistant("done")),
            )
            .expect("append assistant");

        let messages = store.replay_messages(&thread).expect("replay");
        assert_eq!(messages.len(), 2);
        assert!(store.thread_path(&thread).starts_with(temp.path()));

        let threads = store
            .list_threads(&project.id, &session.id, None)
            .expect("list threads");
        assert_eq!(threads.len(), 1);
        assert_eq!(threads[0].role, ThreadRole::Worker);
    }

    #[test]
    fn discards_trailing_partial_frame_and_reports_missing_records() {
        let (_temp, store) = store();
        let project = Project::new("demo", "/tmp/demo");
        store.create_project(&project).expect("project");
        let session = Session::new(project.id.clone(), "workstream");
        store.create_session(&session).expect("session");
        let thread = ThreadInfo::new(
            project.id.clone(),
            session.id.clone(),
            ThreadRole::Master,
            "master thread",
        );
        store.create_thread(&thread).expect("thread");

        let path = store.thread_path(&thread);
        let mut file = OpenOptions::new()
            .append(true)
            .open(&path)
            .expect("open log");
        file.write_all(b"{\"record\":\"message\",\"partial\":")
            .expect("write partial frame");

        let records = store.load_thread(&thread).expect("load thread");
        assert_eq!(records.len(), 1);

        assert!(store.load_project(&ProjectId::new("missing")).is_err());
        assert!(
            store
                .load_session(&project.id, &SessionId::new("missing"))
                .is_err()
        );
        let missing_thread =
            ThreadInfo::new(project.id, session.id, ThreadRole::Worker, "missing thread");
        assert!(store.load_thread(&missing_thread).is_err());
    }
}
