use std::fs;
use std::path::{Path, PathBuf};

use agent_protocol::{MemoryEntry, MemoryScope};
use tracing::warn;
use uuid::Uuid;

use crate::memory::error::MemoryError;
use crate::memory::index::{MAX_MEMORY_FILES, is_memory_markdown_file};
use crate::memory::markdown::{ParsedMemoryFile, read_markdown_file};
use crate::memory::store::types::DEFAULT_MAX_TAGS;

pub(crate) fn read_scope_entries(
    scope: MemoryScope,
    dir: &Path,
) -> Result<Vec<MemoryEntry>, MemoryError> {
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut entries = Vec::new();
    let mut scanned = 0usize;
    for dir_entry in fs::read_dir(dir)? {
        if scanned >= MAX_MEMORY_FILES {
            warn!(
                path = %dir.display(),
                max_files = MAX_MEMORY_FILES,
                "memory directory scan cap reached; skipping remaining files"
            );
            break;
        }
        let dir_entry = dir_entry?;
        let path = dir_entry.path();
        if !is_memory_markdown_file(&path) {
            continue;
        }
        scanned += 1;
        match read_markdown_file(&path) {
            Ok(parsed) => entries.push(into_protocol_entry(scope, parsed)),
            Err(err) => {
                warn!(
                    path = %path.display(),
                    error = %err,
                    "skipping unreadable memory markdown file"
                );
            }
        }
    }
    Ok(entries)
}

pub(crate) fn into_protocol_entry(scope: MemoryScope, parsed: ParsedMemoryFile) -> MemoryEntry {
    MemoryEntry {
        id: parsed.id,
        scope,
        title: parsed.title,
        content: parsed.content,
        tags: parsed.tags,
        pinned: parsed.pinned,
        created_at: parsed.created_at,
        updated_at: parsed.updated_at,
    }
}

pub(crate) fn scope_sort_key(scope: MemoryScope) -> u8 {
    match scope {
        MemoryScope::Global => 0,
        MemoryScope::Project => 1,
        _ => 2,
    }
}

pub(crate) fn entry_file_path(dir: &Path, valid_id: &str) -> PathBuf {
    dir.join(format!("{valid_id}.md"))
}

pub(crate) fn validate_id(raw: &str) -> Result<String, MemoryError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(MemoryError::InvalidInput(
            "memory id cannot be empty".to_owned(),
        ));
    }
    if trimmed.len() > 128 {
        return Err(MemoryError::InvalidInput(
            "memory id must be at most 128 characters".to_owned(),
        ));
    }
    if !trimmed
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
    {
        return Err(MemoryError::InvalidInput(format!(
            "memory id `{trimmed}` may only contain ASCII letters, digits, `-`, and `_`"
        )));
    }
    Ok(trimmed.to_owned())
}

pub(crate) fn generate_memory_id(title: &str) -> String {
    let mut slug = String::new();
    let mut prev_dash = false;
    for ch in title.chars() {
        if slug.len() >= 36 {
            break;
        }
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
    }
    let slug = slug.trim_matches('-');
    let short_uuid = Uuid::new_v4().simple().to_string();
    let suffix = &short_uuid[..8];
    if slug.is_empty() {
        format!("mem-{suffix}")
    } else {
        format!("{slug}-{suffix}")
    }
}

pub(crate) fn normalize_tags(tags: Vec<String>) -> Vec<String> {
    let mut out = Vec::new();
    for tag in tags {
        let trimmed = tag.trim();
        if trimmed.is_empty() {
            continue;
        }
        let lowered = trimmed.to_owned();
        if !out
            .iter()
            .any(|existing: &String| existing.eq_ignore_ascii_case(&lowered))
        {
            out.push(lowered);
        }
        if out.len() >= DEFAULT_MAX_TAGS {
            break;
        }
    }
    out
}
