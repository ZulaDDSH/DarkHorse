use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;
use std::str::FromStr;

use agent_protocol::{MemoryKind, ProjectId, ThreadId};
use chrono::{DateTime, Utc};
use tracing::warn;

use crate::memory::error::MemoryError;

pub const MAX_MEMORY_FILE_BYTES: usize = 128 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedMemoryFile {
    pub id: String,
    pub title: String,
    pub kind: MemoryKind,
    pub project_id: Option<ProjectId>,
    pub topic: Option<String>,
    pub tags: Vec<String>,
    pub links: Vec<String>,
    pub supersedes: Option<String>,
    pub source_thread_id: Option<ThreadId>,
    pub pinned: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub content: String,
}

pub fn render_markdown(entry: &ParsedMemoryFile) -> Result<String, MemoryError> {
    let mut out = String::new();
    out.push_str("---\n");
    let _ = writeln!(out, "id: {}", serialize_yaml_scalar(&entry.id)?);
    let _ = writeln!(out, "title: {}", serialize_yaml_scalar(&entry.title)?);
    let _ = writeln!(out, "kind: {}", serialize_yaml_scalar(entry.kind.as_str())?);
    if let Some(pid) = &entry.project_id {
        let _ = writeln!(out, "project_id: {}", serialize_yaml_scalar(pid.as_str())?);
    }
    if let Some(topic) = entry
        .topic
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let _ = writeln!(out, "topic: {}", serialize_yaml_scalar(topic)?);
    }
    write_yaml_list(&mut out, "tags", &entry.tags)?;
    if !entry.links.is_empty() {
        write_yaml_list(&mut out, "links", &entry.links)?;
    }
    if let Some(sup) = entry
        .supersedes
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let _ = writeln!(out, "supersedes: {}", serialize_yaml_scalar(sup)?);
    }
    if let Some(tid) = &entry.source_thread_id {
        let _ = writeln!(
            out,
            "source_thread_id: {}",
            serialize_yaml_scalar(tid.as_str())?
        );
    }
    let _ = writeln!(out, "pinned: {}", entry.pinned);
    let _ = writeln!(out, "created_at: {}", entry.created_at.to_rfc3339());
    let _ = writeln!(out, "updated_at: {}", entry.updated_at.to_rfc3339());
    out.push_str("---\n\n");
    out.push_str(entry.content.trim_end_matches('\n'));
    out.push('\n');
    Ok(out)
}

fn write_yaml_list(out: &mut String, key: &str, items: &[String]) -> Result<(), MemoryError> {
    if items.is_empty() {
        let _ = writeln!(out, "{key}: []");
    } else {
        let _ = writeln!(out, "{key}:");
        for item in items {
            let _ = writeln!(out, "  - {}", serialize_yaml_scalar(item)?);
        }
    }
    Ok(())
}

pub fn read_markdown_file(path: &Path) -> Result<ParsedMemoryFile, MemoryError> {
    let file = File::open(path)?;
    let mut buf = Vec::new();
    let max_read = u64::try_from(MAX_MEMORY_FILE_BYTES + 1).unwrap_or(u64::MAX);
    file.take(max_read).read_to_end(&mut buf)?;
    if buf.len() > MAX_MEMORY_FILE_BYTES {
        return Err(MemoryError::ContentTooLarge {
            size: buf.len(),
            max: MAX_MEMORY_FILE_BYTES,
        });
    }
    let raw = String::from_utf8(buf).map_err(|err| MemoryError::ParseError {
        path: path.to_path_buf(),
        reason: format!("invalid UTF-8: {err}"),
    })?;
    let mut parsed = parse_markdown(&raw, path)?;
    if let Some(stem) = path
        .file_stem()
        .and_then(|name| name.to_str())
        .map(str::trim)
        .filter(|stem| !stem.is_empty())
        && parsed.id != stem
    {
        warn!(
            path = %path.display(),
            frontmatter_id = %parsed.id,
            filename_stem = stem,
            "memory frontmatter id does not match filename stem; using filename stem"
        );
        stem.clone_into(&mut parsed.id);
    }
    Ok(parsed)
}

pub fn write_markdown_atomic(path: &Path, entry: &ParsedMemoryFile) -> Result<(), MemoryError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let rendered = render_markdown(entry)?;
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("memory");
    let tmp_name = format!(".{file_name}.{}.tmp", uuid::Uuid::new_v4());
    let tmp_path = path.with_file_name(tmp_name);
    fs::write(&tmp_path, rendered.as_bytes())?;
    if let Err(err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(MemoryError::Io(err));
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ActiveList {
    None,
    Tags,
    Links,
}

#[allow(clippy::too_many_lines)]
pub fn parse_markdown(raw: &str, path: &Path) -> Result<ParsedMemoryFile, MemoryError> {
    let normalized = raw.replace("\r\n", "\n");
    let rest = normalized
        .strip_prefix("---\n")
        .ok_or_else(|| MemoryError::ParseError {
            path: path.to_path_buf(),
            reason: "missing opening `---` frontmatter delimiter".to_owned(),
        })?;

    let (frontmatter, body) = split_frontmatter(rest).ok_or_else(|| MemoryError::ParseError {
        path: path.to_path_buf(),
        reason: "missing closing `---` frontmatter delimiter".to_owned(),
    })?;

    let mut id: Option<String> = None;
    let mut title: Option<String> = None;
    let mut kind = MemoryKind::Note;
    let mut project_id: Option<ProjectId> = None;
    let mut topic: Option<String> = None;
    let mut tags: Vec<String> = Vec::new();
    let mut links: Vec<String> = Vec::new();
    let mut supersedes: Option<String> = None;
    let mut source_thread_id: Option<ThreadId> = None;
    let mut pinned: Option<bool> = None;
    let mut created_at: Option<DateTime<Utc>> = None;
    let mut updated_at: Option<DateTime<Utc>> = None;
    let mut active_list = ActiveList::None;

    for line in frontmatter.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }

        if active_list != ActiveList::None {
            if let Some(item) = trimmed.strip_prefix('-') {
                let value = parse_yaml_scalar(item.trim())?;
                if !value.is_empty() {
                    match active_list {
                        ActiveList::Tags => tags.push(value),
                        ActiveList::Links => links.push(value),
                        ActiveList::None => {}
                    }
                }
                continue;
            }
            active_list = ActiveList::None;
        }

        let Some((raw_key, raw_value)) = trimmed.split_once(':') else {
            return Err(MemoryError::ParseError {
                path: path.to_path_buf(),
                reason: format!("malformed frontmatter line: `{trimmed}`"),
            });
        };

        let key = raw_key.trim();
        let value = raw_value.trim();

        match key {
            "id" => id = Some(parse_yaml_scalar(value)?),
            "title" => title = Some(parse_yaml_scalar(value)?),
            "kind" => {
                let parsed = parse_yaml_scalar(value)?;
                if let Some(parsed_kind) = MemoryKind::parse_str(&parsed) {
                    kind = parsed_kind;
                }
            }
            "project_id" => {
                let raw_pid = parse_yaml_scalar(value)?;
                if !raw_pid.is_empty()
                    && let Ok(pid) = ProjectId::from_str(&raw_pid)
                {
                    project_id = Some(pid);
                }
            }
            "topic" => {
                let parsed = parse_yaml_scalar(value)?;
                if !parsed.is_empty() {
                    topic = Some(parsed);
                }
            }
            "tags" => {
                if value.is_empty() {
                    active_list = ActiveList::Tags;
                } else {
                    tags = parse_inline_list(value)?;
                }
            }
            "links" => {
                if value.is_empty() {
                    active_list = ActiveList::Links;
                } else {
                    links = parse_inline_list(value)?;
                }
            }
            "supersedes" => {
                let parsed = parse_yaml_scalar(value)?;
                if !parsed.is_empty() {
                    supersedes = Some(parsed);
                }
            }
            "source_thread_id" => {
                let raw_tid = parse_yaml_scalar(value)?;
                if !raw_tid.is_empty()
                    && let Ok(tid) = ThreadId::from_str(&raw_tid)
                {
                    source_thread_id = Some(tid);
                }
            }
            "pinned" => pinned = Some(parse_yaml_bool(value, path)?),
            "created_at" => {
                let ts_str = parse_yaml_scalar(value)?;
                created_at = Some(parse_timestamp(&ts_str, path, "created_at")?);
            }
            "updated_at" => {
                let ts_str = parse_yaml_scalar(value)?;
                updated_at = Some(parse_timestamp(&ts_str, path, "updated_at")?);
            }
            _ => {}
        }
    }

    let id = id
        .filter(|val| !val.trim().is_empty())
        .ok_or_else(|| MemoryError::ParseError {
            path: path.to_path_buf(),
            reason: "missing required `id` field".to_owned(),
        })?;
    let title = title.ok_or_else(|| MemoryError::ParseError {
        path: path.to_path_buf(),
        reason: "missing required `title` field".to_owned(),
    })?;
    let now = Utc::now();
    let created_at = created_at.unwrap_or(now);
    let updated_at = updated_at.unwrap_or(created_at);

    let content = body
        .strip_prefix('\n')
        .unwrap_or(body)
        .trim_end_matches('\n')
        .to_owned();

    let mut merged_links = BTreeSet::new();
    for link in links {
        let trimmed = link.trim();
        if !trimmed.is_empty() && trimmed != id {
            merged_links.insert(trimmed.to_owned());
        }
    }
    for link in extract_wiki_links(&content) {
        if link != id {
            merged_links.insert(link);
        }
    }

    Ok(ParsedMemoryFile {
        id,
        title,
        kind,
        project_id,
        topic,
        tags,
        links: merged_links.into_iter().collect(),
        supersedes,
        source_thread_id,
        pinned: pinned.unwrap_or(false),
        created_at,
        updated_at,
        content,
    })
}

pub fn extract_wiki_links(content: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = content;
    while let Some(start) = rest.find("[[") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("]]") else {
            break;
        };
        let raw_target = after[..end].trim();
        let target = raw_target
            .split_once('|')
            .map_or(raw_target, |(left, _)| left.trim());
        if !target.is_empty()
            && target.len() <= 128
            && target
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            out.push(target.to_owned());
        }
        rest = &after[end + 2..];
    }
    out
}

fn parse_yaml_bool(value: &str, path: &Path) -> Result<bool, MemoryError> {
    match value {
        "true" | "True" | "TRUE" => Ok(true),
        "false" | "False" | "FALSE" => Ok(false),
        other => Err(MemoryError::ParseError {
            path: path.to_path_buf(),
            reason: format!("invalid boolean for `pinned`: `{other}`"),
        }),
    }
}

fn split_frontmatter(input: &str) -> Option<(&str, &str)> {
    let mut offset = 0;
    for line in input.split_inclusive('\n') {
        let trimmed = line.trim_end_matches('\n');
        if trimmed == "---" {
            let fm = &input[..offset];
            let body = &input[offset + line.len()..];
            return Some((fm, body));
        }
        offset += line.len();
    }
    if input.trim_end_matches('\n') == "---" {
        return Some(("", ""));
    }
    None
}

fn serialize_yaml_scalar(value: &str) -> Result<String, MemoryError> {
    serde_json::to_string(value)
        .map_err(|err| MemoryError::InvalidInput(format!("failed to encode scalar: {err}")))
}

fn parse_yaml_scalar(raw: &str) -> Result<String, MemoryError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    if trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2 {
        return serde_json::from_str::<String>(trimmed).map_err(|err| {
            MemoryError::InvalidInput(format!("invalid quoted string `{trimmed}`: {err}"))
        });
    }
    if trimmed.starts_with('\'') && trimmed.ends_with('\'') && trimmed.len() >= 2 {
        return Ok(trimmed[1..trimmed.len() - 1].replace("''", "'"));
    }
    Ok(trimmed.to_owned())
}

fn parse_inline_list(raw: &str) -> Result<Vec<String>, MemoryError> {
    let trimmed = raw.trim();
    if trimmed == "[]" {
        return Ok(Vec::new());
    }
    if let Ok(parsed) = serde_json::from_str::<Vec<String>>(trimmed) {
        return Ok(parsed
            .into_iter()
            .map(|t| t.trim().to_owned())
            .filter(|t| !t.is_empty())
            .collect());
    }
    let inner = trimmed
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(trimmed);
    let mut out = Vec::new();
    for part in inner.split(',') {
        let item = parse_yaml_scalar(part.trim())?;
        if !item.is_empty() {
            out.push(item);
        }
    }
    Ok(out)
}

fn parse_timestamp(raw: &str, path: &Path, field: &str) -> Result<DateTime<Utc>, MemoryError> {
    DateTime::parse_from_rfc3339(raw)
        .map(|dt| dt.with_timezone(&Utc))
        .map_err(|err| MemoryError::ParseError {
            path: path.to_path_buf(),
            reason: format!("invalid RFC3339 timestamp for `{field}` (`{raw}`): {err}"),
        })
}

pub fn truncate_utf8(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_owned();
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}
