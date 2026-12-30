pub mod checkpoint;
mod confined;
pub mod fork;
pub mod recovery;
mod replay;

use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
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
pub use replay::{CompactionRecord, FramedRecord};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "record", rename_all = "snake_case")]
#[non_exhaustive]
pub enum SessionRecord {
    Header(ThreadSummary),
    Message(ChatMessage),
    Event(HarnessEvent),
    /// Replaces the messages before it on replay; the records it replaces stay on disk.
    Compaction(CompactionRecord),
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

        if Self::repair_torn_tail(&path)? {
            line.insert(0, '\n');
        }
        let mut file = OpenOptions::new().create(true).append(true).open(&path)?;
        file.write_all(line.as_bytes())?;
        file.sync_all()?;
        Ok(())
    }

    /// A crash mid-append can leave a final line without its trailing newline.
    /// Appending after it would glue the next record onto the torn bytes and
    /// make the file unloadable, so drop the torn tail first. Returns `true`
    /// if the tail is a complete record that the next append must terminate.
    fn repair_torn_tail(path: &Path) -> Result<bool, CoreError> {
        const BLOCK: u64 = 64 * 1024;
        // Not an append handle: Windows denies `set_len` without FILE_WRITE_DATA.
        let mut file = match OpenOptions::new().read(true).write(true).open(path) {
            Ok(file) => file,
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(false),
            Err(err) => return Err(err.into()),
        };
        let len = file.metadata()?.len();
        if len == 0 {
            return Ok(false);
        }
        let mut last = [0u8; 1];
        file.seek(SeekFrom::Start(len - 1))?;
        file.read_exact(&mut last)?;
        if last[0] == b'\n' {
            return Ok(false);
        }

        let mut tail: Vec<u8> = Vec::new();
        let mut end = len;
        let mut line_start = 0u64;
        while end > 0 {
            let start = end.saturating_sub(BLOCK);
            let mut block = vec![0u8; usize::try_from(end - start).unwrap_or(0)];
            file.seek(SeekFrom::Start(start))?;
            file.read_exact(&mut block)?;
            if let Some(pos) = block.iter().rposition(|&b| b == b'\n') {
                line_start = start + pos as u64 + 1;
                block.drain(..=pos);
                block.extend_from_slice(&tail);
                tail = block;
                break;
            }
            block.extend_from_slice(&tail);
            tail = block;
            end = start;
        }

        let complete = std::str::from_utf8(&tail)
            .is_ok_and(|text| serde_json::from_str::<SessionRecord>(text.trim()).is_ok());
        if !complete {
            warn!(
                path = %path.display(),
                bytes = tail.len(),
                "dropping torn trailing JSONL session frame before append"
            );
            file.set_len(line_start)?;
        }
        Ok(complete)
    }

    /// Returns the compacted view: records replaced by a compaction are not included.
    pub fn load(&self, thread_id: &ThreadId) -> Result<Vec<SessionRecord>, CoreError> {
        self.load_with_frames(thread_id)
            .map(|frames| frames.into_iter().map(|(_, record)| record).collect())
    }

    /// Returns the compacted view with each record's raw frame ordinal.
    /// A preserved message keeps the frame of the record it came from; a synthetic
    /// compaction summary is anchored at its compaction record's frame.
    pub fn load_with_frames(&self, thread_id: &ThreadId) -> Result<Vec<FramedRecord>, CoreError> {
        let path = self.thread_path(thread_id);
        if !path.is_file() {
            return Err(CoreError::SessionNotFound(thread_id.clone()));
        }
        Ok(replay::replay_compacted_frames(
            Self::load_frames_from_path(&path)?,
        ))
    }

    /// Returns every record on disk, including history replaced by compaction.
    pub fn load_full_history(&self, thread_id: &ThreadId) -> Result<Vec<SessionRecord>, CoreError> {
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
        self.resume_thread_with_frames(thread_id)
            .map(|(header, frames)| {
                (
                    header,
                    frames.into_iter().map(|(_, record)| record).collect(),
                )
            })
    }

    pub fn resume_thread_with_frames(
        &self,
        thread_id: &ThreadId,
    ) -> Result<(ThreadSummary, Vec<FramedRecord>), CoreError> {
        let frames = self.load_with_frames(thread_id)?;
        let header = frames
            .iter()
            .rev()
            .find_map(|(_, rec)| match rec {
                SessionRecord::Header(summary) => Some(summary.clone()),
                _ => None,
            })
            .ok_or_else(|| CoreError::SessionCorrupted {
                path: self.thread_path(thread_id),
                line: 1,
                reason: "missing session header record".to_owned(),
            })?;
        Ok((header, frames))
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

    /// Appends a compaction record; readers replay from the newest one, nothing is rewritten.
    /// Each message that exists in the current view keeps its original raw frame;
    /// synthetic messages are anchored at the new compaction record.
    pub fn append_compaction(
        &self,
        thread_id: &ThreadId,
        messages: &[ChatMessage],
        summary: Option<String>,
    ) -> Result<(), CoreError> {
        let view = match self.load_with_frames(thread_id) {
            Ok(view) => view,
            Err(CoreError::SessionNotFound(_)) => Vec::new(),
            Err(err) => return Err(err),
        };
        let existing: Vec<(u64, &ChatMessage)> = view
            .iter()
            .filter_map(|(frame, record)| match record {
                SessionRecord::Message(message) => Some((*frame, message)),
                _ => None,
            })
            .collect();
        let mut claimed = vec![false; existing.len()];
        let mut source_frames = Vec::with_capacity(messages.len());
        for message in messages {
            let mut matched = None;
            for (index, (frame, candidate)) in existing.iter().enumerate() {
                if !claimed[index] && *candidate == message {
                    claimed[index] = true;
                    matched = Some(*frame);
                    break;
                }
            }
            source_frames.push(matched);
        }
        let record = CompactionRecord {
            messages: messages.to_vec(),
            summary,
            source_frames,
        };
        self.append(thread_id, &SessionRecord::Compaction(record))
    }

    pub fn frame_count(&self, thread_id: &ThreadId) -> Result<u64, CoreError> {
        let path = self.thread_path(thread_id);
        if !path.is_file() {
            return Err(CoreError::SessionNotFound(thread_id.clone()));
        }
        let content = fs::read(&path)?;
        let count = content
            .split(|&b| b == b'\n')
            .filter(|line| line.iter().any(|b| !b.is_ascii_whitespace()))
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
        Self::load_from_path(path).map(replay::replay_compacted_view)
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
        Ok(Self::load_frames_from_path(path)?
            .into_iter()
            .map(|(_, record)| record)
            .collect())
    }

    fn load_frames_from_path(path: &Path) -> Result<Vec<FramedRecord>, CoreError> {
        let content = fs::read(path)?;
        let raw_lines: Vec<&[u8]> = content.split(|&b| b == b'\n').collect();
        let last_non_empty = raw_lines
            .iter()
            .enumerate()
            .rev()
            .find(|(_, line)| line.iter().any(|b| !b.is_ascii_whitespace()))
            .map(|(idx, _)| idx);

        let mut records = Vec::new();
        let mut frame_index = 0u64;
        for (idx, line) in raw_lines.iter().enumerate() {
            if !line.iter().any(|b| !b.is_ascii_whitespace()) {
                continue;
            }
            let frame = frame_index;
            frame_index = frame_index.saturating_add(1);
            let parsed = std::str::from_utf8(line)
                .map_err(|err| err.to_string())
                .and_then(|text| {
                    serde_json::from_str::<SessionRecord>(text.trim())
                        .map_err(|err| err.to_string())
                });
            match parsed {
                Ok(record) => records.push((frame, record)),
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
                            reason: err,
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
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)?;
        Ok(())
    })();
    if write_result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    write_result
}
