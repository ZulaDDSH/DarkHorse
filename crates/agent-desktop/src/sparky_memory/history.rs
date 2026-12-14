use std::fs;
use std::path::Path;

use chrono::Utc;
use serde::{Deserialize, Serialize};

const ASK_HISTORY_FILENAME: &str = "ask-history.jsonl";
const MAX_HISTORY_ENTRIES: usize = 500;
const MAX_HISTORY_BYTES: usize = 2 * 1024 * 1024;
const MAX_MESSAGE_CHARS: usize = 8_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SparkyAskMessage {
    pub id: String,
    pub timestamp: String,
    pub role: String,
    pub source: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
}

fn sanitize_text(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.chars().count() <= MAX_MESSAGE_CHARS {
        return trimmed.to_owned();
    }
    trimmed.chars().take(MAX_MESSAGE_CHARS).collect()
}

pub fn load_ask_history_at(dir: &Path, limit: usize) -> Result<Vec<SparkyAskMessage>, String> {
    let path = dir.join(ASK_HISTORY_FILENAME);
    if !path.exists() {
        return Ok(Vec::new());
    }
    let raw = fs::read_to_string(&path)
        .map_err(|err| format!("failed to read Sparky ask history: {err}"))?;
    let mut entries = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(msg) = serde_json::from_str::<SparkyAskMessage>(trimmed) {
            if let Some(pos) = entries
                .iter()
                .position(|existing: &SparkyAskMessage| existing.id == msg.id)
            {
                entries[pos] = msg;
            } else {
                entries.push(msg);
            }
        }
    }
    let cap = limit.clamp(1, MAX_HISTORY_ENTRIES);
    if entries.len() > cap {
        let start = entries.len().saturating_sub(cap);
        entries.drain(0..start);
    }
    Ok(entries)
}

fn write_all_entries(dir: &Path, entries: &[SparkyAskMessage]) -> Result<(), String> {
    fs::create_dir_all(dir)
        .map_err(|err| format!("failed to create Sparky history directory: {err}"))?;
    let path = dir.join(ASK_HISTORY_FILENAME);
    let tmp = path.with_extension("jsonl.tmp");
    let mut out = String::new();
    for item in entries {
        let line = serde_json::to_string(item)
            .map_err(|err| format!("failed to serialize Sparky ask message: {err}"))?;
        out.push_str(&line);
        out.push('\n');
    }
    if out.len() > MAX_HISTORY_BYTES {
        let keep = entries.len() / 2;
        let start = entries.len().saturating_sub(keep.max(1));
        out.clear();
        for item in &entries[start..] {
            if let Ok(line) = serde_json::to_string(item) {
                out.push_str(&line);
                out.push('\n');
            }
        }
    }
    fs::write(&tmp, out).map_err(|err| format!("failed to write Sparky ask history: {err}"))?;
    fs::rename(&tmp, &path).map_err(|err| format!("failed to commit Sparky ask history: {err}"))?;
    Ok(())
}

pub fn append_ask_message_at(
    dir: &Path,
    mut message: SparkyAskMessage,
) -> Result<SparkyAskMessage, String> {
    message.text = sanitize_text(&message.text);
    if message.text.is_empty() {
        return Err("Sparky ask message text cannot be empty".to_owned());
    }
    if message.id.trim().is_empty() {
        message.id = format!("ask-{}", Utc::now().timestamp_millis());
    }
    if message.timestamp.trim().is_empty() {
        message.timestamp = Utc::now().to_rfc3339();
    }
    let mut entries = load_ask_history_at(dir, MAX_HISTORY_ENTRIES)?;
    if let Some(pos) = entries
        .iter()
        .position(|existing| existing.id == message.id)
    {
        entries[pos] = message.clone();
    } else {
        entries.push(message.clone());
    }
    if entries.len() > MAX_HISTORY_ENTRIES {
        let drop_count = entries.len().saturating_sub(MAX_HISTORY_ENTRIES);
        entries.drain(0..drop_count);
    }
    write_all_entries(dir, &entries)?;
    Ok(message)
}

pub fn clear_ask_history_at(dir: &Path) -> Result<(), String> {
    let path = dir.join(ASK_HISTORY_FILENAME);
    if path.exists() {
        fs::remove_file(&path)
            .map_err(|err| format!("failed to clear Sparky ask history: {err}"))?;
    }
    Ok(())
}

pub fn build_recent_history_prompt_at(dir: &Path, max_turns: usize) -> String {
    let Ok(entries) = load_ask_history_at(dir, max_turns.clamp(1, 30)) else {
        return String::new();
    };
    if entries.is_empty() {
        return String::new();
    }
    let mut out = String::from("## Recent Sparky Conversation History (for continuity)\n");
    for msg in entries {
        let who = match msg.role.as_str() {
            "user" => "User",
            "tool" => "Tool",
            _ => "Sparky",
        };
        let snippet: String = msg.text.chars().take(240).collect();
        out.push_str("- ");
        out.push_str(who);
        out.push_str(": ");
        out.push_str(&snippet.replace('\n', " "));
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appends_updates_reloads_and_clears_history() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        append_ask_message_at(
            dir.path(),
            SparkyAskMessage {
                id: "m1".to_owned(),
                timestamp: String::new(),
                role: "user".to_owned(),
                source: "voice".to_owned(),
                text: "Check GardenEngine".to_owned(),
                project: Some("GardenEngine".to_owned()),
            },
        )
        .map_err(std::io::Error::other)?;
        append_ask_message_at(
            dir.path(),
            SparkyAskMessage {
                id: "m1".to_owned(),
                timestamp: String::new(),
                role: "user".to_owned(),
                source: "voice".to_owned(),
                text: "Check GardenEngine tests".to_owned(),
                project: Some("GardenEngine".to_owned()),
            },
        )
        .map_err(std::io::Error::other)?;

        let loaded = load_ask_history_at(dir.path(), 50).map_err(std::io::Error::other)?;
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].text, "Check GardenEngine tests");

        let prompt = build_recent_history_prompt_at(dir.path(), 10);
        assert!(prompt.contains("Check GardenEngine tests"));

        clear_ask_history_at(dir.path()).map_err(std::io::Error::other)?;
        let empty = load_ask_history_at(dir.path(), 50).map_err(std::io::Error::other)?;
        assert_eq!(empty.len(), 0);
        Ok(())
    }
}
