use std::fs;
use std::path::Path;

use agent_protocol::{HarnessEvent, ThreadId, ThreadSummary};
use chrono::Utc;
use serde_json::Value;

use crate::error::CoreError;
use crate::session::{JsonlSessionStore, SessionRecord};

/// Maximum JSONL log size allowed when forking a thread (64 MiB).
pub const MAX_FORK_BYTES: usize = 64 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForkResult {
    pub summary: ThreadSummary,
    pub copied_frames: usize,
}

/// Copies parent JSONL frames byte-for-byte up through `fork_from_frame_id`
/// (or all valid frames if `None`) into `child_path`.
///
/// Returns the number of non-empty parent frames copied.
pub fn copy_jsonl_frames_byte_for_byte(
    parent_path: &Path,
    child_path: &Path,
    fork_from_frame_id: Option<&str>,
) -> Result<usize, CoreError> {
    if !parent_path.is_file() {
        return Err(CoreError::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("parent JSONL log not found: {}", parent_path.display()),
        )));
    }

    let raw = fs::read(parent_path)?;
    if raw.len() > MAX_FORK_BYTES {
        return Err(CoreError::InvalidConfig(format!(
            "this thread's log is {} bytes, over the {MAX_FORK_BYTES}-byte fork limit; compaction keeps replaced history on disk, so it counts toward the limit",
            raw.len()
        )));
    }
    let complete = drop_torn_tail(&raw);
    let raw_lines: Vec<&[u8]> = complete.split_inclusive(|&b| b == b'\n').collect();
    if fork_from_frame_id.is_some() && log_has_compaction(&raw_lines) {
        return Err(CoreError::InvalidConfig(
            "forking from a message is not available on a compacted thread yet; fork the whole thread instead".to_owned(),
        ));
    }

    let cutoff_idx = match fork_from_frame_id {
        Some(target_id) => {
            let mut matched_idx = None;
            let mut frame_index = 0usize;
            for (line_idx, line_bytes) in raw_lines.iter().enumerate() {
                let Ok(line_str) = std::str::from_utf8(line_bytes) else {
                    continue;
                };
                let trimmed = line_str.trim();
                if trimmed.is_empty() {
                    continue;
                }
                if let Some(kind) = frame_match_kind(frame_index, trimmed, target_id) {
                    matched_idx = Some(line_idx);
                    if matches!(kind, FrameMatchKind::Exact) {
                        break;
                    }
                }
                frame_index = frame_index.saturating_add(1);
            }
            matched_idx.ok_or_else(|| {
                CoreError::InvalidConfig(format!(
                    "fork_from_frame_id `{target_id}` not found in {}",
                    parent_path.display()
                ))
            })?
        }
        None => {
            if raw_lines.is_empty() {
                0
            } else {
                raw_lines.len().saturating_sub(1)
            }
        }
    };

    if let Some(parent_dir) = child_path.parent() {
        fs::create_dir_all(parent_dir)?;
    }

    let mut out = Vec::with_capacity(complete.len());
    let mut copied_frames = 0usize;

    if !raw_lines.is_empty() {
        for line_bytes in &raw_lines[..=cutoff_idx] {
            out.extend_from_slice(line_bytes);
            if line_bytes.iter().any(|b| !b.is_ascii_whitespace()) {
                copied_frames = copied_frames.saturating_add(1);
            }
        }
        if !out.is_empty() && !out.ends_with(b"\n") {
            out.push(b'\n');
        }
    }

    fs::write(child_path, out)?;
    Ok(copied_frames)
}

/// Drops a final line with no newline that is not a whole record, as `repair_torn_tail` does on append.
fn drop_torn_tail(raw: &[u8]) -> &[u8] {
    if raw.is_empty() || raw.ends_with(b"\n") {
        return raw;
    }
    let line_start = raw
        .iter()
        .rposition(|&b| b == b'\n')
        .map_or(0, |pos| pos.saturating_add(1));
    let tail_is_record = std::str::from_utf8(&raw[line_start..])
        .is_ok_and(|text| serde_json::from_str::<SessionRecord>(text.trim()).is_ok());
    if tail_is_record {
        raw
    } else {
        &raw[..line_start]
    }
}

/// True when any line is a `compaction` record, whose replaced frames shift later positions.
fn log_has_compaction(raw_lines: &[&[u8]]) -> bool {
    raw_lines.iter().any(|line| {
        std::str::from_utf8(line)
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(text.trim()).ok())
            .is_some_and(|val| val.get("record").and_then(Value::as_str) == Some("compaction"))
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FrameMatchKind {
    Exact,
    Turn,
}

fn frame_match_kind(
    frame_index: usize,
    trimmed_json: &str,
    target_id: &str,
) -> Option<FrameMatchKind> {
    if target_id == frame_index.to_string() || target_id == format!("frame-{frame_index}") {
        return Some(FrameMatchKind::Exact);
    }
    let Ok(val) = serde_json::from_str::<Value>(trimmed_json) else {
        return None;
    };
    value_match_kind(&val, target_id)
}

fn value_match_kind(val: &Value, target_id: &str) -> Option<FrameMatchKind> {
    fn matches_at(val: &Value, target_id: &str, depth: usize) -> Option<FrameMatchKind> {
        if depth > 32 {
            return None;
        }
        match val {
            Value::Object(map) => {
                for key in [
                    "frame_id",
                    "item_id",
                    "approval_id",
                    "tool_call_id",
                    "id",
                    "turn_id",
                    "event",
                    "request",
                ] {
                    if let Some(candidate) = map.get(key) {
                        let direct_match = candidate.as_str() == Some(target_id)
                            || candidate
                                .as_u64()
                                .is_some_and(|n| n.to_string() == target_id)
                            || candidate
                                .as_i64()
                                .is_some_and(|n| n.to_string() == target_id);
                        if direct_match {
                            return Some(if key == "turn_id" {
                                FrameMatchKind::Turn
                            } else {
                                FrameMatchKind::Exact
                            });
                        }
                        if let Some(kind) = matches_at(candidate, target_id, depth + 1) {
                            return Some(kind);
                        }
                    }
                }
                for v in map.values() {
                    if let Some(kind) = matches_at(v, target_id, depth + 1) {
                        return Some(kind);
                    }
                }
                None
            }
            Value::Array(items) => {
                for v in items {
                    if let Some(kind) = matches_at(v, target_id, depth + 1) {
                        return Some(kind);
                    }
                }
                None
            }
            _ => None,
        }
    }
    matches_at(val, target_id, 0)
}

fn count_completed_turns(records: &[SessionRecord]) -> u64 {
    let count = records
        .iter()
        .filter(|rec| {
            matches!(
                rec,
                SessionRecord::Event(HarnessEvent::TurnCompleted { .. })
            )
        })
        .count();
    u64::try_from(count).unwrap_or(u64::MAX)
}

impl JsonlSessionStore {
    /// Forks a thread's JSONL log into a new `ThreadId`, copying parent frames
    /// byte-for-byte up through `fork_from_frame_id` (or the entire log if `None`)
    /// and appending a fresh `Header` record for the forked thread.
    pub fn fork_thread(
        &self,
        parent_thread_id: &ThreadId,
        new_thread_id: ThreadId,
        fork_from_frame_id: Option<&str>,
        title: Option<String>,
    ) -> Result<ForkResult, CoreError> {
        let parent_path = self.thread_path(parent_thread_id);
        if !parent_path.is_file() {
            return Err(CoreError::SessionNotFound(parent_thread_id.clone()));
        }

        let (parent_header, _) = self.resume_thread(parent_thread_id)?;
        let child_path = self.thread_path(&new_thread_id);
        let copied_frames =
            copy_jsonl_frames_byte_for_byte(&parent_path, &child_path, fork_from_frame_id)?;

        let child_turn_count = self
            .load(&new_thread_id)
            .map_or(0, |records| count_completed_turns(&records));
        let now = Utc::now();
        let child_title =
            title.or_else(|| parent_header.title.as_ref().map(|t| format!("{t} (fork)")));
        let child_summary = ThreadSummary {
            thread_id: new_thread_id,
            title: child_title,
            workspace_dir: parent_header.workspace_dir,
            created_at: now,
            updated_at: now,
            turn_count: child_turn_count,
        };
        let child_thread_id = child_summary.thread_id.clone();
        let child_has_header = fs::read_to_string(&child_path).is_ok_and(|text| {
            text.lines().any(|line| {
                let trimmed = line.trim();
                !trimmed.is_empty()
                    && serde_json::from_str::<Value>(trimmed)
                        .ok()
                        .and_then(|val| {
                            val.get("record")
                                .and_then(Value::as_str)
                                .map(ToOwned::to_owned)
                        })
                        .as_deref()
                        == Some("header")
            })
        });
        if child_has_header {
            let raw_child = fs::read_to_string(&child_path)?;
            let mut lines: Vec<String> = Vec::new();
            let mut replaced = false;
            for line in raw_child.lines() {
                let trimmed = line.trim();
                let is_header = !replaced
                    && !trimmed.is_empty()
                    && serde_json::from_str::<Value>(trimmed)
                        .ok()
                        .and_then(|val| {
                            val.get("record")
                                .and_then(Value::as_str)
                                .map(ToOwned::to_owned)
                        })
                        .as_deref()
                        == Some("header");
                if is_header {
                    let header_line =
                        serde_json::to_string(&SessionRecord::Header(child_summary.clone()))?;
                    lines.push(header_line);
                    replaced = true;
                } else {
                    let later_header = !trimmed.is_empty()
                        && serde_json::from_str::<Value>(trimmed)
                            .ok()
                            .and_then(|val| {
                                val.get("record")
                                    .and_then(Value::as_str)
                                    .map(ToOwned::to_owned)
                            })
                            .as_deref()
                            == Some("header");
                    if !later_header {
                        lines.push(line.to_owned());
                    }
                }
            }
            let mut rewritten = lines.join("\n");
            if !rewritten.is_empty() && !rewritten.ends_with('\n') {
                rewritten.push('\n');
            }
            crate::session::write_file_atomic(&child_path, rewritten.as_bytes())?;
        } else {
            self.append(
                &child_thread_id,
                &SessionRecord::Header(child_summary.clone()),
            )?;
        }

        Ok(ForkResult {
            summary: child_summary,
            copied_frames,
        })
    }
}
