use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use agent_protocol::{
    MemoryEntry, MemoryKind, MemoryScope, OrganizeRollbackSnapshot, OrganizeSuggestion, Project,
    ProjectId, ThreadId,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::hierarchy::HierarchyStore;
use crate::memory::error::MemoryError;
use crate::memory::graph::extract_note_tokens;
use crate::memory::index;
use crate::memory::markdown::{read_markdown_file, write_markdown_atomic};
use crate::memory::store::MemoryStore;

const SNAPSHOT_DIR_NAME: &str = ".organize-snapshots";

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RollbackRecord {
    snapshot_id: String,
    created_at: chrono::DateTime<Utc>,
    files: Vec<RollbackFileEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RollbackFileEntry {
    path: PathBuf,
    previous_raw: String,
}

pub fn plan_organization(
    store: &MemoryStore,
    hierarchy: Option<&HierarchyStore>,
    project_filter: Option<&ProjectId>,
) -> Result<Vec<OrganizeSuggestion>, MemoryError> {
    let mut entries = store.list_filtered(None, None, false, Some(5000))?;
    if let Some(pid) = project_filter {
        entries
            .retain(|entry| entry.project_id.is_none() || entry.project_id.as_ref() == Some(pid));
    }

    let projects: Vec<Project> = hierarchy
        .and_then(|h| h.list_projects(None).ok())
        .unwrap_or_default();
    let thread_to_project = build_thread_project_map(hierarchy, &projects);

    let mut suggestions = Vec::new();
    for entry in &entries {
        let mut reasons = Vec::new();
        let mut suggested_project: Option<(ProjectId, String)> = None;

        if entry.project_id.is_none() {
            if let Some(tid) = &entry.source_thread_id
                && let Some(project) = thread_to_project.get(tid)
            {
                suggested_project = Some((project.id.clone(), project.name.clone()));
                reasons.push(format!(
                    "matched source thread `{tid}` to project `{}`",
                    project.name
                ));
            }
            if suggested_project.is_none()
                && let Some((project, match_reason)) =
                    match_project_deterministically(entry, &projects)
            {
                suggested_project = Some((project.id.clone(), project.name.clone()));
                reasons.push(match_reason);
            }
        }

        let suggested_topic = if entry.topic.is_none() {
            infer_topic(entry).inspect(|topic| {
                reasons.push(format!("inferred topic `{topic}`"));
            })
        } else {
            None
        };

        let suggested_links = suggest_links(entry, &entries);
        if !suggested_links.is_empty() {
            reasons.push(format!(
                "suggested {} related link(s)",
                suggested_links.len()
            ));
        }

        let suggested_supersedes = if entry.supersedes.is_none() {
            detect_supersedes(entry, &entries).inspect(|target| {
                reasons.push(format!("detected revision of `{target}`"));
            })
        } else {
            None
        };

        if suggested_project.is_some()
            || suggested_topic.is_some()
            || !suggested_links.is_empty()
            || suggested_supersedes.is_some()
        {
            let (suggested_project_id, suggested_project_name) = match suggested_project {
                Some((pid, name)) => (Some(pid), Some(name)),
                None => (None, None),
            };
            suggestions.push(OrganizeSuggestion {
                note_id: entry.id.clone(),
                title: entry.title.clone(),
                current_project_id: entry.project_id.clone(),
                suggested_project_id,
                suggested_project_name,
                suggested_topic,
                suggested_links,
                suggested_supersedes,
                reason: reasons.join("; "),
            });
        }
    }

    suggestions.sort_by(|a, b| a.note_id.cmp(&b.note_id));
    Ok(suggestions)
}

pub fn apply_suggestions(
    store: &MemoryStore,
    suggestions: &[OrganizeSuggestion],
) -> Result<OrganizeRollbackSnapshot, MemoryError> {
    let snapshot_id = format!("org-{}", Uuid::new_v4());
    let now = Utc::now();
    let mut rollback_files = Vec::new();
    let mut touched_dirs: BTreeSet<PathBuf> = BTreeSet::new();

    for suggestion in suggestions {
        let Some((scope_dir, file_path)) = find_note_file(store, &suggestion.note_id) else {
            continue;
        };
        let previous_raw = fs::read_to_string(&file_path)?;
        let mut parsed = read_markdown_file(&file_path)?;
        let mut changed = false;

        if parsed.project_id.is_none()
            && let Some(pid) = &suggestion.suggested_project_id
        {
            parsed.project_id = Some(pid.clone());
            changed = true;
        }
        if parsed.topic.is_none()
            && let Some(topic) = &suggestion.suggested_topic
        {
            parsed.topic = Some(topic.clone());
            changed = true;
        }
        if !suggestion.suggested_links.is_empty() {
            let mut merged: BTreeSet<String> = parsed.links.iter().cloned().collect();
            let before = merged.len();
            for link in &suggestion.suggested_links {
                if link != &parsed.id {
                    merged.insert(link.clone());
                }
            }
            if merged.len() > before {
                parsed.links = merged.into_iter().collect();
                changed = true;
            }
        }
        if parsed.supersedes.is_none()
            && let Some(sup) = &suggestion.suggested_supersedes
            && sup != &parsed.id
        {
            parsed.supersedes = Some(sup.clone());
            changed = true;
        }

        if changed {
            rollback_files.push(RollbackFileEntry {
                path: file_path.clone(),
                previous_raw,
            });
            parsed.updated_at = now;
            write_markdown_atomic(&file_path, &parsed)?;
            let file_name = format!("{}.md", parsed.id);
            index::upsert_single(&scope_dir, &file_name, &parsed)?;
            touched_dirs.insert(scope_dir);
        }
    }

    let snapshot_dir = store.global_dir().join(SNAPSHOT_DIR_NAME);
    fs::create_dir_all(&snapshot_dir)?;
    let record = RollbackRecord {
        snapshot_id: snapshot_id.clone(),
        created_at: now,
        files: rollback_files,
    };
    let affected_notes = record.files.len();
    let record_json = serde_json::to_string_pretty(&record)
        .map_err(|err| MemoryError::InvalidInput(format!("failed to encode rollback: {err}")))?;
    fs::write(
        snapshot_dir.join(format!("{snapshot_id}.json")),
        record_json,
    )?;

    for dir in touched_dirs {
        let _ = index::sync_from_disk(&dir)?;
    }

    Ok(OrganizeRollbackSnapshot {
        snapshot_id,
        created_at: now,
        affected_notes,
    })
}

pub fn undo_snapshot(store: &MemoryStore, snapshot_id: &str) -> Result<usize, MemoryError> {
    let trimmed = snapshot_id.trim();
    if trimmed.is_empty()
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(MemoryError::InvalidInput(
            "invalid rollback snapshot id".to_owned(),
        ));
    }

    let path = store
        .global_dir()
        .join(SNAPSHOT_DIR_NAME)
        .join(format!("{trimmed}.json"));
    if !path.is_file() {
        return Err(MemoryError::SnapshotNotFound(trimmed.to_owned()));
    }

    let raw = fs::read_to_string(&path)?;
    let record: RollbackRecord =
        serde_json::from_str(&raw).map_err(|err| MemoryError::ParseError {
            path: path.clone(),
            reason: format!("invalid rollback snapshot: {err}"),
        })?;

    let mut touched_dirs: BTreeSet<PathBuf> = BTreeSet::new();
    for item in &record.files {
        if let Some(parent) = item.path.parent() {
            fs::create_dir_all(parent)?;
            touched_dirs.insert(parent.to_path_buf());
        }
        fs::write(&item.path, item.previous_raw.as_bytes())?;
    }

    for dir in touched_dirs {
        let _ = index::sync_from_disk(&dir)?;
    }

    let _ = fs::remove_file(&path);
    Ok(record.files.len())
}

fn find_note_file(store: &MemoryStore, note_id: &str) -> Option<(PathBuf, PathBuf)> {
    let mut dirs = Vec::new();
    if let Some(proj) = store.project_dir() {
        dirs.push(proj.to_path_buf());
    }
    dirs.push(store.global_dir().to_path_buf());
    for dir in dirs {
        let path = dir.join(format!("{note_id}.md"));
        if path.is_file() {
            return Some((dir, path));
        }
    }
    None
}

fn build_thread_project_map<'a>(
    hierarchy: Option<&HierarchyStore>,
    projects: &'a [Project],
) -> HashMap<ThreadId, &'a Project> {
    let mut map = HashMap::new();
    let Some(h) = hierarchy else {
        return map;
    };
    for project in projects {
        let Ok(sessions) = h.list_sessions(&project.id, None) else {
            continue;
        };
        for session in sessions {
            let Ok(threads) = h.list_threads(&project.id, &session.id, None) else {
                continue;
            };
            for thread in threads {
                map.insert(thread.id, project);
            }
        }
    }
    map
}

fn match_project_deterministically<'a>(
    entry: &MemoryEntry,
    projects: &'a [Project],
) -> Option<(&'a Project, String)> {
    let haystack = format!(
        "{}\n{}\n{}",
        entry.title,
        entry.tags.join(" "),
        entry.content
    )
    .to_ascii_lowercase();

    for project in projects {
        let root_norm = project
            .workspace_root
            .replace('\\', "/")
            .to_ascii_lowercase();
        if !root_norm.is_empty() && haystack.contains(&root_norm) {
            return Some((
                project,
                format!("matched workspace path `{}`", project.workspace_root),
            ));
        }
        let name_lower = project.name.trim().to_ascii_lowercase();
        if name_lower.len() >= 3 && haystack.contains(&name_lower) {
            return Some((project, format!("matched project name `{}`", project.name)));
        }
        if let Some(folder) = Path::new(&project.workspace_root)
            .file_name()
            .and_then(|n| n.to_str())
        {
            let folder_lower = folder.to_ascii_lowercase();
            if folder_lower.len() >= 3 && haystack.contains(&folder_lower) {
                return Some((project, format!("matched workspace folder `{folder}`")));
            }
        }
    }

    if entry.scope == MemoryScope::Project && projects.len() == 1 {
        let only = &projects[0];
        return Some((
            only,
            format!(
                "project-scoped note assigned to active project `{}`",
                only.name
            ),
        ));
    }

    None
}

fn infer_topic(entry: &MemoryEntry) -> Option<String> {
    if let Some(first_tag) = entry
        .tags
        .first()
        .map(|t| t.trim())
        .filter(|t| !t.is_empty())
    {
        return Some(first_tag.to_ascii_lowercase());
    }
    let text = format!("{} {}", entry.title, entry.content).to_ascii_lowercase();
    let rules: &[(&str, &[&str])] = &[
        (
            "architecture",
            &["architecture", "dag", "crate", "module", "schema", "design"],
        ),
        (
            "memory",
            &[
                "memory",
                "second brain",
                "fts5",
                "sqlite",
                "graph",
                "commitment",
            ],
        ),
        (
            "runtime",
            &[
                "runtime",
                "harness",
                "turn",
                "thread",
                "compaction",
                "provider",
            ],
        ),
        (
            "ui",
            &[
                "frontend", "react", "canvas", "tailwind", "view", "drawer", "button",
            ],
        ),
        (
            "testing",
            &["test", "clippy", "verify", "ci", "benchmark", "regression"],
        ),
        (
            "security",
            &["sandbox", "policy", "approval", "auth", "oauth", "token"],
        ),
        (
            "voice",
            &["voice", "audio", "whisper", "stt", "transcript", "mic"],
        ),
    ];
    for (topic, keywords) in rules {
        if keywords.iter().any(|kw| text.contains(kw)) {
            return Some((*topic).to_owned());
        }
    }
    None
}

fn suggest_links(entry: &MemoryEntry, all: &[MemoryEntry]) -> Vec<String> {
    let tokens = extract_note_tokens(entry);
    if tokens.len() < 2 {
        return Vec::new();
    }
    let existing: BTreeSet<&str> = entry.links.iter().map(String::as_str).collect();
    let mut candidates: Vec<(String, usize)> = Vec::new();
    for other in all {
        if other.id == entry.id || existing.contains(other.id.as_str()) {
            continue;
        }
        let other_tokens = extract_note_tokens(other);
        let shared = tokens.intersection(&other_tokens).count();
        if shared >= 2 {
            candidates.push((other.id.clone(), shared));
        }
    }
    candidates.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    candidates.into_iter().take(3).map(|(id, _)| id).collect()
}

fn detect_supersedes(entry: &MemoryEntry, all: &[MemoryEntry]) -> Option<String> {
    if entry.kind != MemoryKind::Decision && entry.kind != MemoryKind::Note {
        return None;
    }
    let revision_markers = [
        "supersedes",
        "replaces",
        "instead of",
        "switch to",
        "migrate to",
        "updated decision",
        "v2",
        "revised",
    ];
    let lower_text = format!("{} {}", entry.title, entry.content).to_ascii_lowercase();
    let has_marker = revision_markers.iter().any(|m| lower_text.contains(m));
    let entry_tokens = extract_note_tokens(entry);

    let mut best: Option<(&MemoryEntry, usize)> = None;
    for other in all {
        if other.id == entry.id || other.created_at >= entry.created_at {
            continue;
        }
        if entry.project_id.is_some()
            && other.project_id.is_some()
            && entry.project_id != other.project_id
        {
            continue;
        }
        let other_tokens = extract_note_tokens(other);
        let overlap = entry_tokens.intersection(&other_tokens).count();
        let min_overlap = if has_marker { 2 } else { 3 };
        if overlap >= min_overlap && (other.kind == MemoryKind::Decision || has_marker) {
            let better = best.is_none_or(|(prev, prev_overlap)| {
                overlap > prev_overlap
                    || (overlap == prev_overlap && other.created_at > prev.created_at)
            });
            if better {
                best = Some((other, overlap));
            }
        }
    }
    best.map(|(other, _)| other.id.clone())
}
