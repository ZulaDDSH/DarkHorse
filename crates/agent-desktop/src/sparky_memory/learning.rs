use std::fs;
use std::path::Path;

use agent_core::{MemoryStore, SaveMemoryRequest};
use agent_protocol::MemoryScope;
use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::sparky_persona::{list_persona_files_at, save_persona_file_at};

use super::history::load_ask_history_at;

const LEARNING_LOG_FILENAME: &str = "learning-log.jsonl";
const MAX_LEARNING_ENTRIES: usize = 300;
const MAX_SUMMARY_CHARS: usize = 360;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SparkyLearningEntry {
    pub id: String,
    pub timestamp: String,
    pub source: String,
    pub summary: String,
    pub reflection: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second_brain_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SparkyReflectResult {
    pub added_count: usize,
    pub entries: Vec<SparkyLearningEntry>,
    pub synced_second_brain: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecondBrainHit {
    pub id: String,
    pub title: String,
    pub snippet: String,
    pub tags: Vec<String>,
    pub pinned: bool,
}

fn contains_secret_pattern(text: &str) -> bool {
    let lower = text.to_lowercase();
    let markers = [
        "sk-",
        "aiza",
        "ghp_",
        "github_pat_",
        "bearer ",
        "api_key=",
        "password=",
        "secret_key=",
    ];
    markers.iter().any(|m| lower.contains(m))
}

fn clean_bullet(raw: &str) -> String {
    let single_line = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = single_line.trim_start_matches(['-', '*', ' ']).trim();
    if trimmed.chars().count() <= MAX_SUMMARY_CHARS {
        trimmed.to_owned()
    } else {
        trimmed.chars().take(MAX_SUMMARY_CHARS).collect()
    }
}

pub fn list_learning_log_at(dir: &Path) -> Result<Vec<SparkyLearningEntry>, String> {
    let path = dir.join(LEARNING_LOG_FILENAME);
    if !path.exists() {
        return Ok(Vec::new());
    }
    let raw = fs::read_to_string(&path)
        .map_err(|err| format!("failed to read Sparky learning log: {err}"))?;
    let mut entries = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(item) = serde_json::from_str::<SparkyLearningEntry>(trimmed) {
            entries.push(item);
        }
    }
    entries.reverse();
    Ok(entries)
}

fn write_learning_log_at(dir: &Path, entries: &[SparkyLearningEntry]) -> Result<(), String> {
    fs::create_dir_all(dir)
        .map_err(|err| format!("failed to create Sparky learning dir: {err}"))?;
    let path = dir.join(LEARNING_LOG_FILENAME);
    let tmp = path.with_extension("jsonl.tmp");
    let mut out = String::new();
    for item in entries {
        let line = serde_json::to_string(item)
            .map_err(|err| format!("failed to serialize Sparky learning entry: {err}"))?;
        out.push_str(&line);
        out.push('\n');
    }
    fs::write(&tmp, out).map_err(|err| format!("failed to write Sparky learning log: {err}"))?;
    crate::sparky_persona::commit_temp_file(&tmp, &path)
        .map_err(|err| format!("failed to commit Sparky learning log: {err}"))?;
    Ok(())
}

fn append_unique_markdown_bullet(
    sparky_dir: &Path,
    persona_id: &str,
    section_heading: &str,
    bullet: &str,
) {
    let Ok(files) = list_persona_files_at(sparky_dir) else {
        return;
    };
    let Some(file) = files.into_iter().find(|f| f.id == persona_id) else {
        return;
    };
    let needle = bullet.to_lowercase();
    if file.content.to_lowercase().contains(&needle) {
        return;
    }
    let mut next = file.content.trim_end().to_owned();
    if !next.contains(section_heading) {
        next.push_str("\n\n");
        next.push_str(section_heading);
    }
    next.push_str("\n- ");
    next.push_str(bullet);
    next.push('\n');
    let _ = save_persona_file_at(sparky_dir, persona_id, &next);
}

pub fn apply_learning_entry_at(
    sparky_dir: &Path,
    memory_dir: &Path,
    mut entry: SparkyLearningEntry,
    sync_second_brain: bool,
) -> Result<SparkyLearningEntry, String> {
    entry.summary = clean_bullet(&entry.summary);
    entry.reflection = clean_bullet(&entry.reflection);
    if entry.summary.is_empty() || contains_secret_pattern(&entry.summary) {
        return Err("learning summary is empty or contains sensitive token patterns".to_owned());
    }
    if entry.id.trim().is_empty() {
        entry.id = format!("learn-{}", Utc::now().timestamp_millis());
    }
    if entry.timestamp.trim().is_empty() {
        entry.timestamp = Utc::now().to_rfc3339();
    }

    let mut existing = list_learning_log_at(sparky_dir)?;
    existing.reverse();
    let lower_summary = entry.summary.to_lowercase();
    if let Some(found) = existing
        .iter()
        .find(|item| item.summary.to_lowercase() == lower_summary)
    {
        return Ok(found.clone());
    }

    if sync_second_brain {
        let store = MemoryStore::new(memory_dir.to_path_buf(), None);
        let title_prefix = match entry.source.as_str() {
            "reflection" => "Sparky Reflection",
            "project" => "Sparky Project Learning",
            _ => "Sparky Learned",
        };
        let short_title: String = entry.summary.chars().take(64).collect();
        let mut tags = vec!["sparky".to_owned(), entry.source.clone()];
        if let Some(ref proj) = entry.project
            && !proj.trim().is_empty()
        {
            tags.push(format!("project:{}", proj.trim().to_lowercase()));
        }
        let body = if entry.reflection.is_empty() {
            entry.summary.clone()
        } else {
            format!(
                "## Learned\n{}\n\n## Self-Reflection\n{}",
                entry.summary, entry.reflection
            )
        };
        let req = SaveMemoryRequest::new(
            MemoryScope::Global,
            format!("{title_prefix}: {short_title}"),
            body,
        )
        .with_tags(tags)
        .with_topic(Some("sparky-learning".to_owned()));
        if let Ok(saved) = store.save(req) {
            entry.second_brain_id = Some(saved.id);
        }
    }

    if entry.source == "reflection" {
        let line = if entry.reflection.is_empty() {
            entry.summary.clone()
        } else {
            format!("{} — {}", entry.summary, entry.reflection)
        };
        append_unique_markdown_bullet(sparky_dir, "learnings", "## Self-Reflections", &line);
    } else {
        append_unique_markdown_bullet(
            sparky_dir,
            "memory",
            "## Learned Preferences",
            &entry.summary,
        );
        if !entry.reflection.is_empty() {
            append_unique_markdown_bullet(
                sparky_dir,
                "learnings",
                "## Corrections & Improvements",
                &entry.reflection,
            );
        }
    }

    existing.push(entry.clone());
    if existing.len() > MAX_LEARNING_ENTRIES {
        let drop_count = existing.len().saturating_sub(MAX_LEARNING_ENTRIES);
        existing.drain(0..drop_count);
    }
    write_learning_log_at(sparky_dir, &existing)?;
    Ok(entry)
}

pub fn delete_learning_entry_at(
    sparky_dir: &Path,
    memory_dir: &Path,
    entry_id: &str,
) -> Result<bool, String> {
    let mut existing = list_learning_log_at(sparky_dir)?;
    existing.reverse();
    let Some(pos) = existing.iter().position(|e| e.id == entry_id) else {
        return Ok(false);
    };
    let removed = &existing[pos];
    if let Some(ref sb_id) = removed.second_brain_id {
        let store = MemoryStore::new(memory_dir.to_path_buf(), None);
        store
            .delete(None, sb_id)
            .map_err(|err| format!("failed to delete linked Second Brain note {sb_id}: {err}"))?;
    }
    existing.remove(pos);
    write_learning_log_at(sparky_dir, &existing)?;
    Ok(true)
}

#[allow(clippy::too_many_lines)]
pub fn reflect_and_learn_at(
    sparky_dir: &Path,
    memory_dir: &Path,
    sync_second_brain: bool,
) -> Result<SparkyReflectResult, String> {
    let history = load_ask_history_at(sparky_dir, 60)?;
    let mut added = Vec::new();
    let mut user_turns = 0usize;
    let mut correction_hits = 0usize;

    let preference_triggers = [
        "always ",
        "never ",
        "remember ",
        "i prefer ",
        "i like ",
        "don't ",
        "do not ",
        "stop ",
        "make sure ",
        "use ",
        "keep ",
    ];
    let correction_triggers = [
        "instead",
        "not what i",
        "stop ",
        "don't ",
        "do not ",
        "wrong",
        "broken",
        "fix ",
        "should be ",
        "should not",
    ];

    for msg in &history {
        if msg.role != "user" {
            continue;
        }
        user_turns += 1;
        let text = clean_bullet(&msg.text);
        if text.len() < 12 || contains_secret_pattern(&text) {
            continue;
        }
        let lower = text.to_lowercase();
        let is_correction = correction_triggers.iter().any(|t| lower.contains(t));
        let is_preference = preference_triggers.iter().any(|t| lower.contains(t));
        if !is_correction && !is_preference {
            continue;
        }
        if is_correction {
            correction_hits += 1;
        }
        let reflection = if is_correction {
            "User corrected behavior here — follow this instruction directly before proposing alternatives."
                .to_owned()
        } else {
            "Standing user preference captured from Sparky Ask conversation.".to_owned()
        };
        let source = if is_correction {
            "reflection".to_owned()
        } else {
            "transcript".to_owned()
        };
        let entry = SparkyLearningEntry {
            id: format!(
                "learn-{}-{}",
                Utc::now().timestamp_millis(),
                added.len() + 1
            ),
            timestamp: Utc::now().to_rfc3339(),
            source,
            summary: text,
            reflection,
            second_brain_id: None,
            project: msg.project.clone(),
        };
        if let Ok(saved) = apply_learning_entry_at(sparky_dir, memory_dir, entry, sync_second_brain)
        {
            if !added
                .iter()
                .any(|item: &SparkyLearningEntry| item.id == saved.id)
            {
                added.push(saved);
            }
        }
        if added.len() >= 6 {
            break;
        }
    }

    if user_turns >= 2 && added.is_empty() {
        let last_user = history
            .iter()
            .rev()
            .find(|m| m.role == "user")
            .map(|m| clean_bullet(&m.text))
            .unwrap_or_default();
        if !last_user.is_empty() && !contains_secret_pattern(&last_user) {
            let reflection_entry = SparkyLearningEntry {
                id: format!("reflect-{}", Utc::now().timestamp_millis()),
                timestamp: Utc::now().to_rfc3339(),
                source: "reflection".to_owned(),
                summary: format!("Recent focus ({user_turns} turns): {last_user}"),
                reflection: format!(
                    "Reviewed {user_turns} user turns ({correction_hits} corrections) to stay aligned with current priorities."
                ),
                second_brain_id: None,
                project: None,
            };
            if let Ok(saved) =
                apply_learning_entry_at(sparky_dir, memory_dir, reflection_entry, sync_second_brain)
            {
                added.push(saved);
            }
        }
    }

    Ok(SparkyReflectResult {
        added_count: added.len(),
        entries: added,
        synced_second_brain: sync_second_brain,
    })
}

pub fn second_brain_search_at(
    memory_dir: &Path,
    query: &str,
    limit: usize,
) -> Result<Vec<SecondBrainHit>, String> {
    let store = MemoryStore::new(memory_dir.to_path_buf(), None);
    let hits = store
        .search(query, None, limit.clamp(1, 20))
        .map_err(|err| format!("Second Brain search failed: {err}"))?;
    Ok(hits
        .into_iter()
        .map(|h| SecondBrainHit {
            id: h.entry.id,
            title: h.entry.title,
            snippet: h.snippet,
            tags: h.entry.tags,
            pinned: h.entry.pinned,
        })
        .collect())
}

pub fn second_brain_save_at(
    memory_dir: &Path,
    id: Option<String>,
    title: &str,
    content: &str,
    tags: Vec<String>,
    pinned: bool,
) -> Result<SecondBrainHit, String> {
    if contains_secret_pattern(content) || contains_secret_pattern(title) {
        return Err("Refused to save content containing secret or token patterns".to_owned());
    }
    let store = MemoryStore::new(memory_dir.to_path_buf(), None);
    let mut req = SaveMemoryRequest::new(MemoryScope::Global, title, content)
        .with_tags(tags)
        .with_pinned(pinned)
        .with_topic(Some("sparky".to_owned()));
    if let Some(existing_id) = id.filter(|s| !s.trim().is_empty()) {
        req = req.with_id(existing_id);
    }
    let saved = store
        .save(req)
        .map_err(|err| format!("Second Brain save failed: {err}"))?;
    Ok(SecondBrainHit {
        id: saved.id,
        title: saved.title,
        snippet: saved.content.chars().take(240).collect(),
        tags: saved.tags,
        pinned: saved.pinned,
    })
}

pub fn second_brain_delete_at(memory_dir: &Path, id: &str) -> Result<bool, String> {
    let store = MemoryStore::new(memory_dir.to_path_buf(), None);
    store
        .delete(None, id)
        .map_err(|err| format!("Second Brain delete failed: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sparky_memory::history::{SparkyAskMessage, append_ask_message_at};

    #[test]
    fn reflects_syncs_to_second_brain_and_deletes_cleanly() -> Result<(), Box<dyn std::error::Error>>
    {
        let sparky_dir = tempfile::tempdir()?;
        let memory_dir = tempfile::tempdir()?;

        append_ask_message_at(
            sparky_dir.path(),
            SparkyAskMessage {
                id: "u1".to_owned(),
                timestamp: String::new(),
                role: "user".to_owned(),
                source: "voice".to_owned(),
                text: "Always use DeepSeek for MyApp tasks".to_owned(),
                project: Some("MyApp".to_owned()),
            },
        )
        .map_err(std::io::Error::other)?;

        let result = reflect_and_learn_at(sparky_dir.path(), memory_dir.path(), true)
            .map_err(std::io::Error::other)?;
        assert_eq!(result.added_count, 1);
        let entry = &result.entries[0];
        assert!(entry.second_brain_id.is_some());

        let hits = second_brain_search_at(memory_dir.path(), "DeepSeek", 5)
            .map_err(std::io::Error::other)?;
        assert_ne!(hits.len(), 0);

        let deleted = delete_learning_entry_at(sparky_dir.path(), memory_dir.path(), &entry.id)
            .map_err(std::io::Error::other)?;
        assert!(deleted);

        let after = list_learning_log_at(sparky_dir.path()).map_err(std::io::Error::other)?;
        assert_eq!(after.len(), 0);
        Ok(())
    }

    #[test]
    fn rejects_secret_patterns() {
        let sparky_dir = tempfile::tempdir().ok();
        let memory_dir = tempfile::tempdir().ok();
        if let (Some(sd), Some(md)) = (sparky_dir, memory_dir) {
            let res = second_brain_save_at(
                md.path(),
                None,
                "My key",
                "sk-1234567890abcdef",
                vec![],
                false,
            );
            assert!(res.is_err());
            let _ = sd;
        }
    }
}
