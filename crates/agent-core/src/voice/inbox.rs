use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{DateTime, Utc};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::VoiceError;

pub const MAX_INBOX_MESSAGE_BYTES: usize = 4_096;
pub const MAX_INBOX_FILE_BYTES: u64 = 256 * 1024;
pub const MAX_INBOX_RETAINED_LINES: usize = 200;
pub const DEFAULT_HEARTBEAT_MAX_AGE_SECS: u64 = 15;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum SparkyPriority {
    #[default]
    Normal,
    Urgent,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SparkyInboxEntry {
    pub id: String,
    pub message: String,
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default)]
    pub priority: SparkyPriority,
    pub created_at: DateTime<Utc>,
}

impl SparkyInboxEntry {
    pub fn new(
        message: impl Into<String>,
        source: impl Into<String>,
        session_id: Option<String>,
        title: Option<String>,
        priority: SparkyPriority,
    ) -> Result<Self, VoiceError> {
        let trimmed = message.into().trim().to_owned();
        if trimmed.is_empty() {
            return Err(VoiceError::InvalidEntry(
                "inbox message cannot be empty".to_owned(),
            ));
        }
        if trimmed.len() > MAX_INBOX_MESSAGE_BYTES {
            return Err(VoiceError::InvalidEntry(format!(
                "inbox message exceeds {MAX_INBOX_MESSAGE_BYTES} byte bound"
            )));
        }
        let src = source.into().trim().to_owned();
        let clean_source = if src.is_empty() {
            "external".to_owned()
        } else {
            src
        };
        Ok(Self {
            id: Uuid::new_v4().to_string(),
            message: trimmed,
            source: clean_source,
            session_id: session_id.and_then(|s| {
                let t = s.trim().to_owned();
                if t.is_empty() { None } else { Some(t) }
            }),
            title: title.and_then(|s| {
                let t = s.trim().to_owned();
                if t.is_empty() { None } else { Some(t) }
            }),
            priority,
            created_at: Utc::now(),
        })
    }
}

pub fn default_inbox_path() -> PathBuf {
    if let Some(dirs) = ProjectDirs::from("dev", "darkhorse", "DarkHorse") {
        return dirs.config_dir().join("sparky-inbox.jsonl");
    }
    PathBuf::from(".darkhorse").join("sparky-inbox.jsonl")
}

pub fn default_heartbeat_path() -> PathBuf {
    if let Some(dirs) = ProjectDirs::from("dev", "darkhorse", "DarkHorse") {
        return dirs.config_dir().join("sparky-desktop.heartbeat");
    }
    PathBuf::from(".darkhorse").join("sparky-desktop.heartbeat")
}

#[derive(Debug, Clone)]
pub struct SparkyInboxStore {
    path: PathBuf,
}

struct InboxFileLock {
    path: PathBuf,
}

impl InboxFileLock {
    fn acquire(inbox_path: &Path) -> Result<Self, VoiceError> {
        let lock_path = inbox_path.with_extension("jsonl.lock");
        for _ in 0..40 {
            match OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&lock_path)
            {
                Ok(mut f) => {
                    let _ = writeln!(f, "{}", std::process::id());
                    return Ok(Self { path: lock_path });
                }
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                    if let Ok(meta) = fs::metadata(&lock_path)
                        && let Ok(modified) = meta.modified()
                        && modified.elapsed().unwrap_or_default().as_secs() >= 10
                    {
                        let _ = fs::remove_file(&lock_path);
                        continue;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(25));
                }
                Err(err) => return Err(VoiceError::Io(err)),
            }
        }
        Err(VoiceError::Io(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            "timed out waiting for sparky inbox lock",
        )))
    }
}

impl Drop for InboxFileLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

impl SparkyInboxStore {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn default_store() -> Self {
        Self::new(default_inbox_path())
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn current_end_offset(&self) -> u64 {
        fs::metadata(&self.path).map_or(0, |meta| meta.len())
    }

    pub fn append(&self, entry: &SparkyInboxEntry) -> Result<(), VoiceError> {
        if entry.message.trim().is_empty() {
            return Err(VoiceError::InvalidEntry(
                "inbox message cannot be empty".to_owned(),
            ));
        }
        if entry.message.len() > MAX_INBOX_MESSAGE_BYTES {
            return Err(VoiceError::InvalidEntry(format!(
                "inbox message exceeds {MAX_INBOX_MESSAGE_BYTES} byte bound"
            )));
        }
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }

        let _lock = InboxFileLock::acquire(&self.path)?;

        if let Ok(meta) = fs::metadata(&self.path)
            && meta.len() >= MAX_INBOX_FILE_BYTES
        {
            self.trim_oldest()?;
        }

        let mut line = serde_json::to_string(entry)?;
        line.push('\n');

        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        file.write_all(line.as_bytes())?;
        file.flush()?;
        Ok(())
    }

    pub fn latest_entry_id(&self) -> Option<String> {
        let raw = fs::read_to_string(&self.path).ok()?;
        for line in raw.lines().rev() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(entry) = serde_json::from_str::<SparkyInboxEntry>(trimmed) {
                return Some(entry.id);
            }
        }
        None
    }

    pub fn read_after_id(
        &self,
        last_seen_id: Option<&str>,
    ) -> Result<(Vec<SparkyInboxEntry>, Option<String>), VoiceError> {
        if !self.path.exists() {
            return Ok((Vec::new(), last_seen_id.map(str::to_owned)));
        }
        let raw = fs::read_to_string(&self.path)?;
        let mut all = Vec::new();
        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(entry) = serde_json::from_str::<SparkyInboxEntry>(trimmed) {
                all.push(entry);
            }
        }
        let next_last = all
            .last()
            .map(|e| e.id.clone())
            .or_else(|| last_seen_id.map(str::to_owned));
        let Some(anchor) = last_seen_id else {
            return Ok((all, next_last));
        };
        if let Some(pos) = all.iter().rposition(|e| e.id == anchor) {
            return Ok((all.split_off(pos + 1), next_last));
        }
        Ok((all, next_last))
    }

    pub fn read_since(&self, offset: u64) -> Result<(Vec<SparkyInboxEntry>, u64), VoiceError> {
        let Ok(meta) = fs::metadata(&self.path) else {
            return Ok((Vec::new(), 0));
        };
        let file_len = meta.len();
        let effective_offset = if offset > file_len { 0 } else { offset };
        if effective_offset == file_len {
            return Ok((Vec::new(), file_len));
        }

        let mut file = fs::File::open(&self.path)?;
        file.seek(SeekFrom::Start(effective_offset))?;
        let mut reader = BufReader::new(file);
        let mut entries = Vec::new();
        let mut line = String::new();
        let mut new_offset = effective_offset;

        loop {
            line.clear();
            let read = reader.read_line(&mut line)?;
            if read == 0 {
                break;
            }
            if !line.ends_with('\n') {
                break;
            }
            new_offset = new_offset.saturating_add(read as u64);
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(entry) = serde_json::from_str::<SparkyInboxEntry>(trimmed) {
                entries.push(entry);
            }
        }

        Ok((entries, new_offset))
    }

    fn trim_oldest(&self) -> Result<(), VoiceError> {
        let raw = fs::read_to_string(&self.path)?;
        let lines: Vec<&str> = raw.lines().filter(|l| !l.trim().is_empty()).collect();
        let keep_from = lines.len().saturating_sub(MAX_INBOX_RETAINED_LINES);
        let mut rebuilt = String::new();
        for line in &lines[keep_from..] {
            rebuilt.push_str(line);
            rebuilt.push('\n');
        }
        let tmp = self.path.with_extension("jsonl.tmp");
        fs::write(&tmp, rebuilt)?;
        fs::rename(&tmp, &self.path)?;
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct DesktopHeartbeat {
    path: PathBuf,
}

impl DesktopHeartbeat {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn default_heartbeat() -> Self {
        Self::new(default_heartbeat_path())
    }

    pub fn touch(&self) -> Result<(), VoiceError> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let now = unix_now_secs();
        fs::write(&self.path, now.to_string())?;
        Ok(())
    }

    pub fn remove(&self) {
        let _ = fs::remove_file(&self.path);
    }

    pub fn is_desktop_running(&self, max_age_secs: u64) -> bool {
        let Ok(raw) = fs::read_to_string(&self.path) else {
            return false;
        };
        let Ok(ts) = raw.trim().parse::<u64>() else {
            return false;
        };
        unix_now_secs().saturating_sub(ts) <= max_age_secs
    }
}

fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inbox_bounded_append_and_incremental_read_round_trip()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let store = SparkyInboxStore::new(dir.path().join("sparky-inbox.jsonl"));

        assert_eq!(store.current_end_offset(), 0);
        let (empty, off0) = store.read_since(0)?;
        assert_eq!(empty.len(), 0);
        assert_eq!(off0, 0);

        let e1 = SparkyInboxEntry::new(
            "Antigravity finished PR review",
            "antigravity",
            Some("conv-123".to_owned()),
            Some("PR #34".to_owned()),
            SparkyPriority::Normal,
        )?;
        store.append(&e1)?;

        let (batch1, off1) = store.read_since(off0)?;
        assert_eq!(batch1.len(), 1);
        assert_eq!(batch1[0].message, "Antigravity finished PR review");
        assert_eq!(batch1[0].source, "antigravity");
        assert_eq!(batch1[0].session_id.as_deref(), Some("conv-123"));
        assert!(off1 > 0);

        let e2 = SparkyInboxEntry::new(
            "Build failed on Windows",
            "antigravity",
            None,
            None,
            SparkyPriority::Urgent,
        )?;
        store.append(&e2)?;

        let (batch2, off2) = store.read_since(off1)?;
        assert_eq!(batch2.len(), 1);
        assert_eq!(batch2[0].priority, SparkyPriority::Urgent);
        assert!(off2 > off1);

        let oversized = SparkyInboxEntry::new(
            "x".repeat(MAX_INBOX_MESSAGE_BYTES + 1),
            "test",
            None,
            None,
            SparkyPriority::Normal,
        );
        assert!(oversized.is_err());

        Ok(())
    }

    #[test]
    fn heartbeat_detects_running_and_removed_desktop() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let hb = DesktopHeartbeat::new(dir.path().join("sparky-desktop.heartbeat"));
        assert!(!hb.is_desktop_running(DEFAULT_HEARTBEAT_MAX_AGE_SECS));

        hb.touch()?;
        assert!(hb.is_desktop_running(DEFAULT_HEARTBEAT_MAX_AGE_SECS));

        hb.remove();
        assert!(!hb.is_desktop_running(DEFAULT_HEARTBEAT_MAX_AGE_SECS));
        Ok(())
    }
}
