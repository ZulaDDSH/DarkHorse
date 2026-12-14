use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use chrono::{DateTime, Utc};
use directories::BaseDirs;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};
use tokio::sync::{RwLock, watch};

pub const ANTIGRAVITY_SESSIONS_EVENT: &str = "antigravity-sessions-updated";
pub const ANTIGRAVITY_ALERT_EVENT: &str = "antigravity-session-alert";

const MAX_SCAN_SESSIONS: usize = 8;
const MAX_HEAD_READ_BYTES: usize = 4_096;
const MAX_TAIL_READ_BYTES: usize = 16_384;
const ACTIVE_WINDOW_SECS: u64 = 60;
const STALLED_MIN_SECS: u64 = 120;
const RECENT_FINISHED_WINDOW_SECS: u64 = 300;
pub const DEFAULT_ALERT_COOLDOWN_SECS: u64 = 300;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum AntigravitySessionStatus {
    Active,
    Finished,
    Stalled,
    Idle,
}

fn default_source() -> String {
    "Antigravity".to_owned()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AntigravitySessionSummary {
    pub conversation_id: String,
    #[serde(default = "default_source")]
    pub source: String,
    pub title: String,
    pub status: AntigravitySessionStatus,
    pub last_activity_at: String,
    pub last_activity_epoch_secs: u64,
    pub last_event_summary: String,
    pub transcript_path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AntigravitySessionAlert {
    pub conversation_id: String,
    pub title: String,
    pub previous_status: AntigravitySessionStatus,
    pub status: AntigravitySessionStatus,
    pub message: String,
    pub detected_at: String,
}

#[derive(Debug, Default)]
pub struct AntigravitySessionTracker {
    previous_states: HashMap<String, AntigravitySessionStatus>,
    last_alerted_at: HashMap<String, u64>,
    cooldown_secs: u64,
}

impl AntigravitySessionTracker {
    pub fn new(cooldown_secs: u64) -> Self {
        Self {
            previous_states: HashMap::new(),
            last_alerted_at: HashMap::new(),
            cooldown_secs,
        }
    }

    pub fn update(
        &mut self,
        sessions: &[AntigravitySessionSummary],
        now_secs: u64,
    ) -> Vec<AntigravitySessionAlert> {
        let mut alerts = Vec::new();
        for session in sessions {
            let prev = self
                .previous_states
                .insert(session.conversation_id.clone(), session.status);
            let Some(previous_status) = prev else {
                continue;
            };
            if previous_status != AntigravitySessionStatus::Active {
                continue;
            }
            if !matches!(
                session.status,
                AntigravitySessionStatus::Finished
                    | AntigravitySessionStatus::Stalled
                    | AntigravitySessionStatus::Idle
            ) {
                continue;
            }
            let in_cooldown = self
                .last_alerted_at
                .get(&session.conversation_id)
                .is_some_and(|last| now_secs.saturating_sub(*last) < self.cooldown_secs);
            if in_cooldown {
                continue;
            }
            self.last_alerted_at
                .insert(session.conversation_id.clone(), now_secs);

            let detail_suffix = if session.last_event_summary.is_empty()
                || session
                    .last_event_summary
                    .eq_ignore_ascii_case("recent activity")
            {
                String::new()
            } else {
                format!(" — {}", session.last_event_summary)
            };
            let message = match session.status {
                AntigravitySessionStatus::Stalled => format!(
                    "{} \"{}\" looks stalled{detail_suffix}. Next: check if it is waiting on input or a tool.",
                    session.source, session.title
                ),
                AntigravitySessionStatus::Finished | AntigravitySessionStatus::Idle => {
                    format!(
                        "{} \"{}\" finished{detail_suffix}. Next: review the changes or ask Sparky what to do next.",
                        session.source, session.title
                    )
                }
                AntigravitySessionStatus::Active => continue,
            };
            alerts.push(AntigravitySessionAlert {
                conversation_id: session.conversation_id.clone(),
                title: session.title.clone(),
                previous_status,
                status: session.status,
                message,
                detected_at: Utc::now().to_rfc3339(),
            });
        }
        alerts
    }
}

#[derive(Debug, Clone)]
pub struct AntigravityWatcher {
    brain_root: PathBuf,
    sessions: Arc<RwLock<Vec<AntigravitySessionSummary>>>,
    tracker: Arc<RwLock<AntigravitySessionTracker>>,
}

impl Default for AntigravityWatcher {
    fn default() -> Self {
        Self::new()
    }
}

impl AntigravityWatcher {
    pub fn new() -> Self {
        Self::with_root(default_antigravity_brain_dir())
    }

    pub fn with_root(brain_root: PathBuf) -> Self {
        Self {
            brain_root,
            sessions: Arc::new(RwLock::new(Vec::new())),
            tracker: Arc::new(RwLock::new(AntigravitySessionTracker::new(
                DEFAULT_ALERT_COOLDOWN_SECS,
            ))),
        }
    }

    pub async fn list_sessions(&self) -> Vec<AntigravitySessionSummary> {
        let root = self.brain_root.clone();
        let now = unix_now_secs();
        let scanned = tokio::task::spawn_blocking(move || {
            scan_all_external_sessions(&root, now, MAX_SCAN_SESSIONS)
        })
        .await
        .unwrap_or_default();
        let mut guard = self.sessions.write().await;
        (*guard).clone_from(&scanned);
        scanned
    }

    pub fn spawn_poller(
        &self,
        app: AppHandle,
        mut shutdown_rx: watch::Receiver<bool>,
    ) -> tokio::task::JoinHandle<()> {
        let watcher = self.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(15));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

            loop {
                tokio::select! {
                    _ = shutdown_rx.changed() => {
                        if *shutdown_rx.borrow() {
                            break;
                        }
                    }
                    _ = interval.tick() => {
                        let root = watcher.brain_root.clone();
                        let now = unix_now_secs();
                        let scanned = tokio::task::spawn_blocking(move || {
                            scan_all_external_sessions(&root, now, MAX_SCAN_SESSIONS)
                        })
                        .await
                        .unwrap_or_default();

                        let changed = {
                            let mut guard = watcher.sessions.write().await;
                            let is_diff = *guard != scanned;
                            if is_diff {
                                (*guard).clone_from(&scanned);
                            }
                            is_diff
                        };
                        if changed {
                            let _ = app.emit(ANTIGRAVITY_SESSIONS_EVENT, &scanned);
                        }

                        let alerts = {
                            let mut tracker = watcher.tracker.write().await;
                            tracker.update(&scanned, now)
                        };
                        for alert in alerts {
                            let _ = app.emit(ANTIGRAVITY_ALERT_EVENT, &alert);
                        }
                    }
                }
            }
        })
    }
}

pub fn default_antigravity_brain_dir() -> PathBuf {
    if let Some(base) = BaseDirs::new() {
        return base
            .home_dir()
            .join(".gemini")
            .join("antigravity")
            .join("brain");
    }
    PathBuf::from(".gemini").join("antigravity").join("brain")
}

pub fn scan_antigravity_sessions_in(
    root: &Path,
    now_secs: u64,
    limit: usize,
) -> Vec<AntigravitySessionSummary> {
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };

    let mut candidates: Vec<(u64, String, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(conv_id) = path.file_name().and_then(|n| n.to_str()).map(str::to_owned) else {
            continue;
        };
        let transcript = find_transcript_path(&path);
        let Some(transcript_path) = transcript else {
            continue;
        };
        let mtime = file_mtime_secs(&transcript_path);
        candidates.push((mtime, conv_id, transcript_path));
    }

    candidates.sort_by_key(|a| std::cmp::Reverse(a.0));
    candidates.truncate(limit);

    candidates
        .into_iter()
        .map(|(mtime, conv_id, transcript_path)| {
            summarize_transcript(&conv_id, &transcript_path, mtime, now_secs)
        })
        .collect()
}

fn find_transcript_path(conv_dir: &Path) -> Option<PathBuf> {
    let primary = conv_dir
        .join(".system_generated")
        .join("logs")
        .join("transcript.jsonl");
    if primary.is_file() {
        return Some(primary);
    }
    let fallback = conv_dir.join("transcript.jsonl");
    if fallback.is_file() {
        return Some(fallback);
    }
    None
}

fn file_mtime_secs(path: &Path) -> u64 {
    fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs())
}

fn read_bounded_head(path: &Path, max_bytes: usize) -> String {
    let Ok(mut file) = File::open(path) else {
        return String::new();
    };
    let mut buf = vec![0u8; max_bytes];
    let n = file.read(&mut buf).unwrap_or(0);
    buf.truncate(n);
    String::from_utf8_lossy(&buf).into_owned()
}

fn read_bounded_tail(path: &Path, max_bytes: usize) -> String {
    let Ok(mut file) = File::open(path) else {
        return String::new();
    };
    let len = file.metadata().map_or(0, |m| m.len());
    let start = len.saturating_sub(max_bytes as u64);
    if start > 0 {
        let _ = file.seek(SeekFrom::Start(start));
    }
    let cap = usize::try_from(len).map_or(max_bytes, |n| max_bytes.min(n));
    let mut buf = Vec::with_capacity(cap);
    let _ = file.take(max_bytes as u64).read_to_end(&mut buf);
    String::from_utf8_lossy(&buf).into_owned()
}

fn summarize_transcript(
    conv_id: &str,
    transcript_path: &Path,
    mtime_secs: u64,
    now_secs: u64,
) -> AntigravitySessionSummary {
    let head = read_bounded_head(transcript_path, MAX_HEAD_READ_BYTES);
    let tail = read_bounded_tail(transcript_path, MAX_TAIL_READ_BYTES);

    let title = extract_title_from_brain_dir(transcript_path)
        .or_else(|| extract_title_from_jsonl(&head))
        .unwrap_or_else(|| {
            let short: String = conv_id.chars().take(8).collect();
            format!("Antigravity {short}")
        });

    let (tail_looks_pending, last_event_summary) = inspect_tail_lines(&tail);
    let age = now_secs.saturating_sub(mtime_secs);
    let status = if age <= ACTIVE_WINDOW_SECS {
        AntigravitySessionStatus::Active
    } else if tail_looks_pending && (STALLED_MIN_SECS..=RECENT_FINISHED_WINDOW_SECS).contains(&age)
    {
        AntigravitySessionStatus::Stalled
    } else if age <= RECENT_FINISHED_WINDOW_SECS {
        AntigravitySessionStatus::Finished
    } else {
        AntigravitySessionStatus::Idle
    };

    let last_activity_at =
        DateTime::<Utc>::from_timestamp(i64::try_from(mtime_secs).unwrap_or(0), 0)
            .unwrap_or_else(Utc::now)
            .to_rfc3339();

    AntigravitySessionSummary {
        conversation_id: conv_id.to_owned(),
        source: "Antigravity".to_owned(),
        title,
        status,
        last_activity_at,
        last_activity_epoch_secs: mtime_secs,
        last_event_summary,
        transcript_path: transcript_path.display().to_string(),
    }
}

fn scan_all_external_sessions(
    brain_root: &Path,
    now_secs: u64,
    limit: usize,
) -> Vec<AntigravitySessionSummary> {
    let mut all = scan_antigravity_sessions_in(brain_root, now_secs, limit);
    if let Some(base) = BaseDirs::new() {
        let home = base.home_dir();
        all.extend(scan_jsonl_agent_sessions(
            &home.join(".claude").join("projects"),
            "Claude Code",
            now_secs,
            4,
        ));
        all.extend(scan_jsonl_agent_sessions(
            &home.join(".codex").join("sessions"),
            "Codex CLI",
            now_secs,
            4,
        ));
    }
    all.sort_by_key(|s| std::cmp::Reverse(s.last_activity_epoch_secs));
    all.truncate(limit);
    all
}

fn scan_jsonl_agent_sessions(
    root: &Path,
    source_label: &str,
    now_secs: u64,
    limit: usize,
) -> Vec<AntigravitySessionSummary> {
    if !root.is_dir() {
        return Vec::new();
    }
    let mut found: Vec<(u64, PathBuf)> = Vec::new();
    collect_recent_jsonl(root, 3, &mut found);
    found.sort_by_key(|(mtime, _)| std::cmp::Reverse(*mtime));
    found.truncate(limit);
    found
        .into_iter()
        .map(|(mtime, path)| {
            let conv_id = path.file_stem().map_or_else(
                || "session".to_owned(),
                |s| s.to_string_lossy().into_owned(),
            );
            let mut summary = summarize_transcript(&conv_id, &path, mtime, now_secs);
            source_label.clone_into(&mut summary.source);
            if summary.title.starts_with("Antigravity ") {
                let short: String = conv_id.chars().take(12).collect();
                summary.title = format!("{source_label} {short}");
            }
            summary
        })
        .collect()
}

fn collect_recent_jsonl(dir: &Path, depth: usize, out: &mut Vec<(u64, PathBuf)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() && path.extension().is_some_and(|e| e == "jsonl") {
            let mtime = file_mtime_secs(&path);
            if mtime > 0 {
                out.push((mtime, path));
            }
        } else if depth > 0 && path.is_dir() {
            collect_recent_jsonl(&path, depth - 1, out);
        }
    }
}

fn extract_title_from_brain_dir(transcript_path: &Path) -> Option<String> {
    let conv_dir = transcript_path.parent().and_then(|p| {
        if p.file_name().is_some_and(|n| n == "logs") {
            p.parent().and_then(Path::parent)
        } else {
            Some(p)
        }
    })?;
    let Ok(entries) = fs::read_dir(conv_dir) else {
        return None;
    };
    let mut md_files: Vec<(u64, PathBuf)> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|ext| ext == "md"))
        .map(|p| (file_mtime_secs(&p), p))
        .collect();
    md_files.sort_by_key(|a| std::cmp::Reverse(a.0));
    for (_, md_path) in md_files.into_iter().take(4) {
        let head = read_bounded_head(&md_path, 512);
        for line in head.lines().take(6) {
            let trimmed = line.trim();
            if let Some(heading) = trimmed.strip_prefix("# ") {
                let clean = heading.trim();
                if !clean.is_empty() {
                    return Some(clean.chars().take(54).collect());
                }
            }
        }
    }
    None
}

fn extract_text_from_json_value(val: &serde_json::Value) -> Option<String> {
    for key in [
        "title",
        "summary",
        "text",
        "content",
        "message",
        "focus",
        "toolSummary",
    ] {
        if let Some(s) = val.get(key).and_then(serde_json::Value::as_str) {
            let clean = s.trim();
            if !clean.is_empty() && !clean.starts_with("<CONTEXT_SUMMARY>") {
                return Some(clean.to_owned());
            }
        }
    }
    if let Some(parts) = val.get("parts").and_then(serde_json::Value::as_array) {
        for part in parts {
            if let Some(s) = part.get("text").and_then(serde_json::Value::as_str) {
                let clean = s.trim();
                if !clean.is_empty() && !clean.starts_with("<CONTEXT_SUMMARY>") {
                    return Some(clean.to_owned());
                }
            }
        }
    }
    None
}

fn extract_title_from_jsonl(head: &str) -> Option<String> {
    for line in head.lines().take(20) {
        let Ok(val) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        let role = val
            .get("role")
            .or_else(|| val.get("type"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        let is_user =
            role.eq_ignore_ascii_case("user") || role.eq_ignore_ascii_case("user_request");
        if !is_user && val.get("title").is_none() {
            continue;
        }
        if let Some(raw) = extract_text_from_json_value(&val) {
            let first_line = raw
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty() && !l.starts_with('<'))
                .unwrap_or("")
                .trim();
            if !first_line.is_empty() {
                let truncated: String = first_line.chars().take(54).collect();
                return Some(truncated);
            }
        }
    }
    None
}

fn inspect_tail_lines(tail: &str) -> (bool, String) {
    let lines: Vec<&str> = tail
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    for line in lines.iter().rev() {
        let Ok(val) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        let kind = val
            .get("type")
            .or_else(|| val.get("event"))
            .or_else(|| val.get("role"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        let pending = kind.contains("tool_call")
            || kind.contains("running")
            || kind.contains("pending")
            || kind.contains("in_progress");
        let snippet = extract_text_from_json_value(&val)
            .or_else(|| {
                val.get("tool")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned)
            })
            .map(|s| {
                s.lines()
                    .map(str::trim)
                    .find(|l| {
                        !l.is_empty()
                            && !l.starts_with('<')
                            && !l.starts_with("Created At:")
                            && !l.eq_ignore_ascii_case("No gaps.")
                    })
                    .unwrap_or("")
                    .chars()
                    .take(90)
                    .collect::<String>()
            })
            .filter(|s| !s.is_empty());
        let summary = snippet.unwrap_or_else(|| {
            if pending {
                "Waiting on tool execution".to_owned()
            } else {
                "Recent activity".to_owned()
            }
        });
        return (pending, summary);
    }
    (false, "No recent transcript entries".to_owned())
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
    fn scans_antigravity_brain_directory_and_extracts_title()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let logs = dir
            .path()
            .join("conv-alpha-1234")
            .join(".system_generated")
            .join("logs");
        fs::create_dir_all(&logs)?;
        let transcript = logs.join("transcript.jsonl");
        fs::write(
            &transcript,
            concat!(
                "{\"role\":\"user\",\"content\":\"Implement Sparky neural voice bridge\"}\n",
                "{\"role\":\"assistant\",\"content\":\"All tests passed cleanly.\"}\n"
            ),
        )?;

        let mtime = file_mtime_secs(&transcript);
        let active = scan_antigravity_sessions_in(dir.path(), mtime + 5, 10);
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].conversation_id, "conv-alpha-1234");
        assert_eq!(active[0].title, "Implement Sparky neural voice bridge");
        assert_eq!(active[0].status, AntigravitySessionStatus::Active);

        let finished = scan_antigravity_sessions_in(dir.path(), mtime + 90, 10);
        assert_eq!(finished[0].status, AntigravitySessionStatus::Finished);

        let idle = scan_antigravity_sessions_in(dir.path(), mtime + 600, 10);
        assert_eq!(idle[0].status, AntigravitySessionStatus::Idle);
        Ok(())
    }

    #[test]
    fn tracker_emits_transition_alerts_and_enforces_cooldown() {
        let mut tracker = AntigravitySessionTracker::new(120);
        let make = |status: AntigravitySessionStatus| {
            vec![AntigravitySessionSummary {
                conversation_id: "c1".to_owned(),
                source: "Antigravity".to_owned(),
                title: "Voice Bridge".to_owned(),
                status,
                last_activity_at: "2026-12-14T00:00:00Z".to_owned(),
                last_activity_epoch_secs: 1000,
                last_event_summary: "Done".to_owned(),
                transcript_path: "transcript.jsonl".to_owned(),
            }]
        };

        assert_eq!(
            tracker
                .update(&make(AntigravitySessionStatus::Idle), 1000)
                .len(),
            0
        );
        assert_eq!(
            tracker
                .update(&make(AntigravitySessionStatus::Active), 1010)
                .len(),
            0
        );

        let finished_alerts = tracker.update(&make(AntigravitySessionStatus::Finished), 1050);
        assert_eq!(finished_alerts.len(), 1);
        assert_eq!(
            finished_alerts[0].status,
            AntigravitySessionStatus::Finished
        );
        assert!(finished_alerts[0].message.contains("Voice Bridge"));

        assert_eq!(
            tracker
                .update(&make(AntigravitySessionStatus::Active), 1080)
                .len(),
            0
        );
        assert_eq!(
            tracker
                .update(&make(AntigravitySessionStatus::Stalled), 1120)
                .len(),
            0
        );

        assert_eq!(
            tracker
                .update(&make(AntigravitySessionStatus::Active), 1150)
                .len(),
            0
        );
        let after_cooldown = tracker.update(&make(AntigravitySessionStatus::Stalled), 1200);
        assert_eq!(after_cooldown.len(), 1);
        assert_eq!(after_cooldown[0].status, AntigravitySessionStatus::Stalled);
    }
}
