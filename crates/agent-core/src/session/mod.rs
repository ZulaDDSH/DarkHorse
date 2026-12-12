use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use agent_protocol::{HarnessEvent, ThreadId, ThreadSummary};
use serde::{Deserialize, Serialize};
use tracing::warn;

use crate::error::CoreError;
use crate::provider::ChatMessage;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "record", rename_all = "snake_case")]
#[non_exhaustive]
pub enum SessionRecord {
    Header(ThreadSummary),
    Message(ChatMessage),
    Event(HarnessEvent),
}

#[derive(Debug, Clone)]
pub struct JsonlSessionStore {
    root_dir: PathBuf,
}

impl JsonlSessionStore {
    pub fn new(root_dir: PathBuf) -> Self {
        Self { root_dir }
    }

    pub fn root_dir(&self) -> &Path {
        &self.root_dir
    }

    pub fn thread_path(&self, thread_id: &ThreadId) -> PathBuf {
        let safe: String = thread_id
            .as_str()
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        self.root_dir.join(format!("{safe}.jsonl"))
    }

    pub fn create_thread(&self, summary: ThreadSummary) -> Result<(), CoreError> {
        fs::create_dir_all(&self.root_dir)?;
        let thread_id = summary.thread_id.clone();
        self.append(&thread_id, &SessionRecord::Header(summary))
    }

    pub fn append(&self, thread_id: &ThreadId, record: &SessionRecord) -> Result<(), CoreError> {
        fs::create_dir_all(&self.root_dir)?;
        let path = self.thread_path(thread_id);
        let mut line = serde_json::to_string(record)?;
        line.push('\n');

        let mut file = OpenOptions::new().create(true).append(true).open(&path)?;
        file.write_all(line.as_bytes())?;
        file.flush()?;
        Ok(())
    }

    pub fn load(&self, thread_id: &ThreadId) -> Result<Vec<SessionRecord>, CoreError> {
        let path = self.thread_path(thread_id);
        if !path.is_file() {
            return Err(CoreError::SessionNotFound(thread_id.clone()));
        }
        Self::load_from_path(&path)
    }

    pub fn resume_thread(
        &self,
        thread_id: &ThreadId,
    ) -> Result<(ThreadSummary, Vec<SessionRecord>), CoreError> {
        let records = self.load(thread_id)?;
        let header = records
            .iter()
            .rev()
            .find_map(|rec| match rec {
                SessionRecord::Header(summary) => Some(summary.clone()),
                _ => None,
            })
            .ok_or_else(|| CoreError::SessionCorrupted {
                path: self.thread_path(thread_id),
                line: 1,
                reason: "missing session header record".to_owned(),
            })?;
        Ok((header, records))
    }

    pub fn list_threads(&self) -> Result<Vec<ThreadSummary>, CoreError> {
        if !self.root_dir.exists() {
            return Ok(Vec::new());
        }

        let mut summaries = Vec::new();
        for entry in fs::read_dir(&self.root_dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                continue;
            }
            let records = Self::load_from_path(&path)?;
            if let Some(summary) = records.into_iter().rev().find_map(|rec| match rec {
                SessionRecord::Header(summary) => Some(summary),
                _ => None,
            }) {
                summaries.push(summary);
            }
        }

        summaries.sort_by_key(|a| std::cmp::Reverse(a.updated_at));
        Ok(summaries)
    }

    fn load_from_path(path: &Path) -> Result<Vec<SessionRecord>, CoreError> {
        let content = fs::read_to_string(path)?;
        let raw_lines: Vec<&str> = content.lines().collect();
        let last_non_empty = raw_lines
            .iter()
            .enumerate()
            .rev()
            .find(|(_, line)| !line.trim().is_empty())
            .map(|(idx, _)| idx);

        let mut records = Vec::new();
        for (idx, line) in raw_lines.iter().enumerate() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            match serde_json::from_str::<SessionRecord>(trimmed) {
                Ok(record) => records.push(record),
                Err(err) => {
                    if Some(idx) == last_non_empty {
                        warn!(
                            path = %path.display(),
                            line = idx + 1,
                            error = %err,
                            "discarding incomplete trailing JSONL session frame"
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
