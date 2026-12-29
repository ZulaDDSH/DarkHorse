pub mod checkpoint;
mod confined;
pub mod fork;
pub mod recovery;

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use agent_protocol::{HarnessEvent, ThreadId, ThreadSummary};
use serde::{Deserialize, Serialize};
use tracing::warn;

use crate::error::CoreError;
use crate::provider::ChatMessage;

pub use checkpoint::{
    CheckpointStore, MAX_CHECKPOINT_FILE_BYTES, MAX_CHECKPOINT_FILES, RewindOutcome,
};
pub use fork::{ForkResult, MAX_FORK_BYTES, copy_jsonl_frames_byte_for_byte};
pub use recovery::{
    InFlightToolRecord, IncompleteTurnKind, IncompleteTurnScan, PendingApprovalRecord,
    scan_records_for_incomplete_turn,
};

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
            if let Some(summary) = Self::read_latest_header(&path)? {
                summaries.push(summary);
            }
        }

        summaries.sort_by_key(|a| std::cmp::Reverse(a.updated_at));
        Ok(summaries)
    }

    pub fn rewrite_messages(
        &self,
        thread_id: &ThreadId,
        header: &ThreadSummary,
        messages: &[ChatMessage],
    ) -> Result<(), CoreError> {
        fs::create_dir_all(&self.root_dir)?;
        let path = self.thread_path(thread_id);
        if path.is_file() {
            let backup = path.with_extension("jsonl.bak");
            fs::copy(&path, &backup)?;
        }

        let mut out = String::new();
        out.push_str(&serde_json::to_string(&SessionRecord::Header(
            header.clone(),
        ))?);
        out.push('\n');
        for message in messages {
            out.push_str(&serde_json::to_string(&SessionRecord::Message(
                message.clone(),
            ))?);
            out.push('\n');
        }
        write_file_atomic(&path, out.as_bytes())
    }

    pub fn frame_count(&self, thread_id: &ThreadId) -> Result<u64, CoreError> {
        let path = self.thread_path(thread_id);
        if !path.is_file() {
            return Err(CoreError::SessionNotFound(thread_id.clone()));
        }
        let content = fs::read_to_string(&path)?;
        let count = content
            .lines()
            .filter(|line| !line.trim().is_empty())
            .count();
        Ok(count as u64)
    }

    pub fn validate_frame_range(
        &self,
        thread_id: &ThreadId,
        frame_id: u64,
    ) -> Result<u64, CoreError> {
        let path = self.thread_path(thread_id);
        if !path.is_file() {
            return Err(CoreError::SessionNotFound(thread_id.clone()));
        }
        let raw = fs::read(&path)?;
        let mut frame_index = 0u64;
        for line_bytes in raw.split_inclusive(|&b| b == b'\n') {
            if line_bytes.iter().any(|b| !b.is_ascii_whitespace()) {
                frame_index = frame_index.saturating_add(1);
            }
        }
        if frame_id >= frame_index {
            return Err(CoreError::InvalidConfig(format!(
                "frame_id {frame_id} out of range for thread `{thread_id}` (total frames: {frame_index})"
            )));
        }
        Ok(frame_index)
    }

    pub fn truncate_after_frame(
        &self,
        thread_id: &ThreadId,
        frame_id: u64,
    ) -> Result<usize, CoreError> {
        let path = self.thread_path(thread_id);
        if !path.is_file() {
            return Err(CoreError::SessionNotFound(thread_id.clone()));
        }
        let raw = fs::read(&path)?;
        let raw_lines: Vec<&[u8]> = raw.split_inclusive(|&b| b == b'\n').collect();

        let mut kept = Vec::with_capacity(raw.len());
        let mut frame_index = 0u64;
        let mut truncated = 0usize;
        let mut found_target = false;

        for line_bytes in raw_lines {
            let is_non_empty = line_bytes.iter().any(|b| !b.is_ascii_whitespace());
            if !is_non_empty {
                if !found_target {
                    kept.extend_from_slice(line_bytes);
                }
                continue;
            }

            if frame_index <= frame_id {
                kept.extend_from_slice(line_bytes);
                if frame_index == frame_id {
                    found_target = true;
                }
            } else {
                truncated = truncated.saturating_add(1);
            }
            frame_index = frame_index.saturating_add(1);
        }

        if !found_target {
            return Err(CoreError::InvalidConfig(format!(
                "frame_id {frame_id} out of range for thread `{thread_id}` (total frames: {frame_index})"
            )));
        }

        if !kept.is_empty() && !kept.ends_with(b"\n") {
            kept.push(b'\n');
        }
        write_file_atomic(&path, &kept)?;
        Ok(truncated)
    }

    pub(crate) fn load_path(path: &Path) -> Result<Vec<SessionRecord>, CoreError> {
        Self::load_from_path(path)
    }

    fn read_latest_header(path: &Path) -> Result<Option<ThreadSummary>, CoreError> {
        use std::io::{Read, Seek, SeekFrom};

        const CHUNK_BYTES: u64 = 64 * 1024;

        let mut file = fs::File::open(path)?;
        let len = file.metadata()?.len();
        let mut head = Vec::new();
        (&mut file).take(CHUNK_BYTES).read_to_end(&mut head)?;
        let mut best = Self::newest_header_in(&String::from_utf8_lossy(&head));

        if len > CHUNK_BYTES {
            file.seek(SeekFrom::Start(len.saturating_sub(CHUNK_BYTES)))?;
            let mut tail = Vec::new();
            file.read_to_end(&mut tail)?;
            if let Some(tail_header) = Self::newest_header_in(&String::from_utf8_lossy(&tail)) {
                best = match best {
                    Some(head_header) if head_header.updated_at >= tail_header.updated_at => {
                        Some(head_header)
                    }
                    _ => Some(tail_header),
                };
            }
        }

        if best.is_none() {
            let records = Self::load_from_path(path)?;
            return Ok(records.into_iter().rev().find_map(|rec| match rec {
                SessionRecord::Header(summary) => Some(summary),
                _ => None,
            }));
        }
        Ok(best)
    }

    fn newest_header_in(text: &str) -> Option<ThreadSummary> {
        text.lines()
            .filter_map(|line| serde_json::from_str::<SessionRecord>(line.trim()).ok())
            .filter_map(|record| match record {
                SessionRecord::Header(summary) => Some(summary),
                _ => None,
            })
            .max_by_key(|summary| summary.updated_at)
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

pub(crate) fn write_file_atomic(path: &Path, bytes: &[u8]) -> Result<(), CoreError> {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(
        ".{}.tmp-{}",
        path.file_name()
            .map_or_else(|| "frame".to_owned(), |n| n.to_string_lossy().into_owned()),
        uuid::Uuid::new_v4()
    ));
    let write_result = (|| -> Result<(), CoreError> {
        let mut file = OpenOptions::new().create_new(true).write(true).open(&tmp)?;
        file.write_all(bytes)?;
        file.flush()?;
        drop(file);
        fs::rename(&tmp, path)?;
        Ok(())
    })();
    if write_result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    write_result
}
