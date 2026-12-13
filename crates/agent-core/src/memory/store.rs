use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use agent_protocol::{
    Commitment, CommitmentAction, CommitmentStatus, GraphSnapshot, MemoryEntry, MemoryKind,
    MemoryNote, MemoryScope, MemorySearchHit, OrganizeRollbackSnapshot, OrganizeSuggestion,
    ProjectId, ThreadId,
};
use chrono::Utc;
use directories::BaseDirs;
use tracing::warn;
use uuid::Uuid;

use crate::hierarchy::HierarchyStore;
use crate::memory::error::MemoryError;
use crate::memory::graph;
use crate::memory::index::{
    self, DEFAULT_MAX_SNIPPET_BYTES, MAX_MEMORY_FILES, is_memory_markdown_file,
};
use crate::memory::markdown::{
    ParsedMemoryFile, extract_wiki_links, read_markdown_file, truncate_utf8, write_markdown_atomic,
};
use crate::memory::organize;

/// Maximum content size for a single saved memory entry (32 KiB).
pub const DEFAULT_MAX_CONTENT_BYTES: usize = 32 * 1024;
/// Maximum title size in bytes.
pub const DEFAULT_MAX_TITLE_BYTES: usize = 256;
/// Maximum number of tags per memory entry.
pub const DEFAULT_MAX_TAGS: usize = 32;
/// Maximum number of search hits returned per query.
pub const DEFAULT_MAX_SEARCH_RESULTS: usize = 50;
/// Maximum byte size of the rendered static pinned memory prefix block (8 KiB).
pub const DEFAULT_MAX_PINNED_BLOCK_BYTES: usize = 8 * 1024;
/// Maximum list limit when listing entries.
pub const DEFAULT_MAX_LIST_LIMIT: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryReadRecord {
    pub note: MemoryNote,
    pub linked_neighbors: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveMemoryRequest {
    pub id: Option<String>,
    pub scope: MemoryScope,
    pub title: String,
    pub content: String,
    pub tags: Vec<String>,
    pub pinned: bool,
    pub kind: MemoryKind,
    pub project_id: Option<ProjectId>,
    pub topic: Option<String>,
    pub links: Vec<String>,
    pub supersedes: Option<String>,
    pub source_thread_id: Option<ThreadId>,
}

impl SaveMemoryRequest {
    pub fn new(scope: MemoryScope, title: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            id: None,
            scope,
            title: title.into(),
            content: content.into(),
            tags: Vec::new(),
            pinned: false,
            kind: MemoryKind::Note,
            project_id: None,
            topic: None,
            links: Vec::new(),
            supersedes: None,
            source_thread_id: None,
        }
    }

    pub fn with_id(mut self, id: impl Into<String>) -> Self {
        self.id = Some(id.into());
        self
    }

    pub fn with_tags(mut self, tags: Vec<String>) -> Self {
        self.tags = tags;
        self
    }

    pub const fn with_pinned(mut self, pinned: bool) -> Self {
        self.pinned = pinned;
        self
    }

    pub const fn with_kind(mut self, kind: MemoryKind) -> Self {
        self.kind = kind;
        self
    }

    pub fn with_project_id(mut self, project_id: Option<ProjectId>) -> Self {
        self.project_id = project_id;
        self
    }

    pub fn with_topic(mut self, topic: Option<String>) -> Self {
        self.topic = topic;
        self
    }

    pub fn with_links(mut self, links: Vec<String>) -> Self {
        self.links = links;
        self
    }

    pub fn with_supersedes(mut self, supersedes: Option<String>) -> Self {
        self.supersedes = supersedes;
        self
    }

    pub fn with_source_thread_id(mut self, source_thread_id: Option<ThreadId>) -> Self {
        self.source_thread_id = source_thread_id;
        self
    }
}

/// Resolve the default Global/User memory directory (`~/.darkhorse/memory`).
pub fn default_global_memory_dir() -> PathBuf {
    if let Some(base) = BaseDirs::new() {
        return base.home_dir().join(".darkhorse").join("memory");
    }
    PathBuf::from(".darkhorse").join("memory")
}

/// Resolve the Project memory directory for a workspace (`<workspace>/.darkhorse/memory`).
pub fn project_memory_dir(workspace_dir: &Path) -> PathBuf {
    workspace_dir.join(".darkhorse").join("memory")
}

/// Dual-scope Markdown + SQLite FTS5 memory store.
///
/// Entries are persisted as human-readable Markdown files with YAML-like frontmatter in:
/// - Global/User scope: `~/.darkhorse/memory/` (configurable for tests)
/// - Project scope: `<workspace>/.darkhorse/memory/`
///
/// Each scope maintains a lightweight SQLite FTS5 index (`index.sqlite`) that auto-syncs
/// from the Markdown files on disk and can be rebuilt at any time.
#[derive(Debug, Clone)]
pub struct MemoryStore {
    global_dir: PathBuf,
    project_dir: Option<PathBuf>,
    max_content_bytes: usize,
    max_snippet_bytes: usize,
    max_pinned_block_bytes: usize,
}

impl MemoryStore {
    /// Create a store with explicit Global and optional Project directories.
    pub fn new(global_dir: PathBuf, project_dir: Option<PathBuf>) -> Self {
        Self {
            global_dir,
            project_dir,
            max_content_bytes: DEFAULT_MAX_CONTENT_BYTES,
            max_snippet_bytes: DEFAULT_MAX_SNIPPET_BYTES,
            max_pinned_block_bytes: DEFAULT_MAX_PINNED_BLOCK_BYTES,
        }
    }

    /// Create a store using the default `~/.darkhorse/memory` global root and
    /// `<workspace_dir>/.darkhorse/memory` project root.
    pub fn for_workspace(workspace_dir: &Path) -> Self {
        Self::new(
            default_global_memory_dir(),
            Some(project_memory_dir(workspace_dir)),
        )
    }

    /// Override byte bounds for content, snippets, and the pinned prefix block.
    pub const fn with_limits(
        mut self,
        max_content_bytes: usize,
        max_snippet_bytes: usize,
        max_pinned_block_bytes: usize,
    ) -> Self {
        self.max_content_bytes = max_content_bytes;
        self.max_snippet_bytes = max_snippet_bytes;
        self.max_pinned_block_bytes = max_pinned_block_bytes;
        self
    }

    pub fn global_dir(&self) -> &Path {
        &self.global_dir
    }

    pub fn project_dir(&self) -> Option<&Path> {
        self.project_dir.as_deref()
    }

    /// List memories in a specific scope or across both Global and Project scopes.
    pub fn list(&self, scope: Option<MemoryScope>) -> Result<Vec<MemoryEntry>, MemoryError> {
        self.list_filtered(scope, None, false, None)
    }

    /// List memories with optional scope, tag, pinned-only, and limit filters.
    pub fn list_filtered(
        &self,
        scope: Option<MemoryScope>,
        tag: Option<&str>,
        pinned_only: bool,
        limit: Option<usize>,
    ) -> Result<Vec<MemoryEntry>, MemoryError> {
        let scopes = self.resolve_scopes(scope)?;
        let mut entries = Vec::new();
        for (sc, dir) in scopes {
            entries.extend(read_scope_entries(sc, &dir)?);
        }

        if let Some(tag_filter) = tag.map(str::trim).filter(|t| !t.is_empty()) {
            let needle = tag_filter.to_ascii_lowercase();
            entries.retain(|entry| entry.tags.iter().any(|t| t.to_ascii_lowercase() == needle));
        }

        if pinned_only {
            entries.retain(|entry| entry.pinned);
        }

        entries.sort_by(|a, b| {
            b.pinned
                .cmp(&a.pinned)
                .then_with(|| b.updated_at.cmp(&a.updated_at))
                .then_with(|| a.id.cmp(&b.id))
        });

        let capped = limit
            .unwrap_or(DEFAULT_MAX_LIST_LIMIT)
            .min(DEFAULT_MAX_LIST_LIMIT);
        entries.truncate(capped);
        Ok(entries)
    }

    /// Load a single memory entry by scope and ID.
    pub fn get(&self, scope: MemoryScope, id: &str) -> Result<Option<MemoryEntry>, MemoryError> {
        let valid_id = validate_id(id)?;
        let dir = self.scope_dir(scope)?;
        let path = entry_file_path(&dir, &valid_id);
        if !path.exists() {
            return Ok(None);
        }
        let parsed = read_markdown_file(&path)?;
        Ok(Some(into_protocol_entry(scope, parsed)))
    }

    /// Full-text search across title, tags, and content via per-scope SQLite FTS5 indexes.
    pub fn search(
        &self,
        query: &str,
        scope: Option<MemoryScope>,
        limit: usize,
    ) -> Result<Vec<MemorySearchHit>, MemoryError> {
        let capped_limit = limit.clamp(1, DEFAULT_MAX_SEARCH_RESULTS);
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }

        let scopes = self.resolve_scopes(scope)?;
        let mut all_hits = Vec::new();

        for (sc, dir) in scopes {
            if !dir.exists() {
                continue;
            }
            let raw_hits = index::search(&dir, trimmed, capped_limit, self.max_snippet_bytes)?;
            if raw_hits.is_empty() {
                continue;
            }

            let mut by_id: HashMap<String, MemoryEntry> = HashMap::new();
            for entry in read_scope_entries(sc, &dir)? {
                by_id.insert(entry.id.clone(), entry);
            }

            for hit in raw_hits {
                if let Some(entry) = by_id.remove(&hit.id) {
                    let snippet = if hit.snippet.is_empty() {
                        truncate_utf8(&entry.content, self.max_snippet_bytes)
                    } else {
                        hit.snippet
                    };
                    all_hits.push(MemorySearchHit {
                        entry,
                        score: hit.score,
                        snippet,
                    });
                }
            }
        }

        all_hits.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(Ordering::Equal)
                .then_with(|| b.entry.updated_at.cmp(&a.entry.updated_at))
                .then_with(|| a.entry.id.cmp(&b.entry.id))
        });
        all_hits.truncate(capped_limit);
        Ok(all_hits)
    }

    /// Create or update a memory entry in the requested scope and update its FTS5 index.
    pub fn save(&self, req: SaveMemoryRequest) -> Result<MemoryEntry, MemoryError> {
        let title = req.title.trim().to_owned();
        if title.is_empty() {
            return Err(MemoryError::InvalidInput(
                "memory title cannot be empty".to_owned(),
            ));
        }
        if title.len() > DEFAULT_MAX_TITLE_BYTES {
            return Err(MemoryError::ContentTooLarge {
                size: title.len(),
                max: DEFAULT_MAX_TITLE_BYTES,
            });
        }
        if req.content.len() > self.max_content_bytes {
            return Err(MemoryError::ContentTooLarge {
                size: req.content.len(),
                max: self.max_content_bytes,
            });
        }

        let tags = normalize_tags(req.tags);
        let dir = self.scope_dir(req.scope)?;
        fs::create_dir_all(&dir)?;

        let id = match req.id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(explicit_id) => validate_id(explicit_id)?,
            None => generate_memory_id(&title),
        };

        let path = entry_file_path(&dir, &id);
        let now = Utc::now();
        let created_at = if path.exists() {
            read_markdown_file(&path).map_or(now, |existing| existing.created_at)
        } else {
            now
        };

        let mut merged_links: BTreeSet<String> = BTreeSet::new();
        for link in req.links {
            let trimmed = link.trim();
            if !trimmed.is_empty() && trimmed != id {
                merged_links.insert(trimmed.to_owned());
            }
        }
        for link in extract_wiki_links(&req.content) {
            if link != id {
                merged_links.insert(link);
            }
        }

        let parsed = ParsedMemoryFile {
            id: id.clone(),
            title,
            kind: req.kind,
            project_id: req.project_id,
            topic: req
                .topic
                .map(|t| t.trim().to_owned())
                .filter(|t| !t.is_empty()),
            tags,
            links: merged_links.into_iter().collect(),
            supersedes: req
                .supersedes
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty() && s != &id),
            source_thread_id: req.source_thread_id,
            pinned: req.pinned,
            created_at,
            updated_at: now,
            content: req.content,
        };

        write_markdown_atomic(&path, &parsed)?;
        let file_name = format!("{id}.md");
        let _ = index::upsert_single(&dir, &file_name, &parsed)?;

        Ok(into_protocol_entry(req.scope, parsed))
    }

    /// Delete a memory entry by ID. When `scope` is `None`, searches Project first then Global.
    pub fn delete(&self, scope: Option<MemoryScope>, id: &str) -> Result<bool, MemoryError> {
        let valid_id = validate_id(id)?;
        let candidates = self.resolve_lookup_order(scope)?;

        for (_sc, dir) in candidates {
            let path = entry_file_path(&dir, &valid_id);
            if path.exists() {
                fs::remove_file(&path)?;
                index::delete_single(&dir, &valid_id)?;
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Pin or unpin an existing memory entry. When `scope` is `None`, searches Project first then Global.
    pub fn set_pinned(
        &self,
        scope: Option<MemoryScope>,
        id: &str,
        pinned: bool,
    ) -> Result<MemoryEntry, MemoryError> {
        let valid_id = validate_id(id)?;
        let candidates = self.resolve_lookup_order(scope)?;

        for (sc, dir) in candidates {
            let path = entry_file_path(&dir, &valid_id);
            if path.exists() {
                let mut parsed = read_markdown_file(&path)?;
                parsed.pinned = pinned;
                parsed.updated_at = Utc::now();
                write_markdown_atomic(&path, &parsed)?;
                let file_name = format!("{valid_id}.md");
                index::upsert_single(&dir, &file_name, &parsed)?;
                return Ok(into_protocol_entry(sc, parsed));
            }
        }

        Err(MemoryError::NotFound {
            scope: scope.map_or_else(|| "any".to_owned(), |s| s.as_str().to_owned()),
            id: valid_id,
        })
    }

    /// Render ONLY pinned memories into a compact, deterministically sorted block suitable
    /// for the static system-prompt prefix (prompt-cache safe; never dynamic RAG).
    ///
    /// Ordering is strictly `(scope: Global then Project, id ASC)` so the rendered prefix
    /// stays byte-for-byte stable across turns unless pinned memories actually change.
    pub fn pinned_memory_block(&self) -> Result<String, MemoryError> {
        let mut pinned = Vec::new();
        for (sc, dir) in self.resolve_scopes(None)? {
            for entry in read_scope_entries(sc, &dir)? {
                if entry.pinned {
                    pinned.push(entry);
                }
            }
        }

        if pinned.is_empty() {
            return Ok(String::new());
        }

        pinned.sort_by(|a, b| {
            scope_sort_key(a.scope)
                .cmp(&scope_sort_key(b.scope))
                .then_with(|| a.id.cmp(&b.id))
        });

        let mut block = String::from("## Pinned Memory\n");
        for entry in pinned {
            let scope_label = entry.scope.as_str();
            let compact_body = entry.content.trim().replace("\r\n", "\n");
            let tag_suffix = if entry.tags.is_empty() {
                String::new()
            } else {
                format!(" [tags: {}]", entry.tags.join(", "))
            };
            let section = format!(
                "\n- [{scope_label}] **{}** (`{}`){tag_suffix}\n  {}\n",
                entry.title.trim(),
                entry.id,
                compact_body.replace('\n', "\n  "),
            );

            if block.len() + section.len() > self.max_pinned_block_bytes {
                let remaining = self.max_pinned_block_bytes.saturating_sub(block.len());
                if remaining > 16 {
                    let truncated = truncate_utf8(&section, remaining.saturating_sub(4));
                    block.push_str(&truncated);
                    block.push_str("...\n");
                }
                break;
            }
            block.push_str(&section);
        }

        Ok(block)
    }

    pub fn search_filtered(
        &self,
        query: &str,
        scope: Option<MemoryScope>,
        project_id: Option<&ProjectId>,
        kind: Option<MemoryKind>,
        limit: usize,
    ) -> Result<Vec<MemorySearchHit>, MemoryError> {
        let mut hits = self.search(query, scope, DEFAULT_MAX_SEARCH_RESULTS)?;
        if let Some(pid) = project_id {
            hits.retain(|hit| hit.entry.project_id.as_ref() == Some(pid));
        }
        if let Some(target_kind) = kind {
            hits.retain(|hit| hit.entry.kind == target_kind);
        }
        hits.truncate(limit.clamp(1, DEFAULT_MAX_SEARCH_RESULTS));
        Ok(hits)
    }

    pub fn read_by_ids(&self, ids: &[String]) -> Result<Vec<MemoryReadRecord>, MemoryError> {
        let mut all_by_id: HashMap<String, MemoryEntry> = HashMap::new();
        for (sc, dir) in self.resolve_lookup_order(None)? {
            for entry in read_scope_entries(sc, &dir)? {
                all_by_id.entry(entry.id.clone()).or_insert(entry);
            }
        }

        let mut records = Vec::new();
        let mut seen = BTreeSet::new();
        for raw_id in ids {
            let trimmed = raw_id.trim();
            if trimmed.is_empty() || !seen.insert(trimmed.to_owned()) {
                continue;
            }
            if let Some(entry) = all_by_id.get(trimmed) {
                let mut neighbor_ids: BTreeSet<String> = entry.links.iter().cloned().collect();
                if let Some(sup) = &entry.supersedes {
                    neighbor_ids.insert(sup.clone());
                }
                for other in all_by_id.values() {
                    if other.id != entry.id
                        && (other.links.iter().any(|l| l == &entry.id)
                            || other.supersedes.as_deref() == Some(entry.id.as_str()))
                    {
                        neighbor_ids.insert(other.id.clone());
                    }
                }
                let linked_neighbors = neighbor_ids
                    .into_iter()
                    .filter_map(|nid| {
                        all_by_id
                            .get(&nid)
                            .map(|neighbor| (nid, neighbor.title.clone()))
                    })
                    .collect();
                records.push(MemoryReadRecord {
                    note: entry.clone().into_note(),
                    linked_neighbors,
                });
            }
        }
        Ok(records)
    }

    pub fn commitments_list(
        &self,
        project_id: Option<&ProjectId>,
        status: Option<CommitmentStatus>,
        include_snoozed: bool,
    ) -> Result<Vec<Commitment>, MemoryError> {
        let mut by_id: BTreeMap<String, Commitment> = BTreeMap::new();
        for (_sc, dir) in self.resolve_lookup_order(None)? {
            for item in index::list_commitments(&dir, project_id, status, include_snoozed)? {
                by_id.entry(item.id.clone()).or_insert(item);
            }
        }
        let mut out: Vec<Commitment> = by_id.into_values().collect();
        out.sort_by(|a, b| a.due_at.cmp(&b.due_at).then_with(|| a.id.cmp(&b.id)));
        Ok(out)
    }

    pub fn commitments_update(
        &self,
        id: &str,
        action: CommitmentAction,
        snooze_days: u32,
    ) -> Result<Commitment, MemoryError> {
        for (_sc, dir) in self.resolve_lookup_order(None)? {
            if let Some(updated) = index::update_commitment(&dir, id, action, snooze_days)? {
                return Ok(updated);
            }
        }
        Err(MemoryError::CommitmentNotFound(id.to_owned()))
    }

    pub fn build_graph(
        &self,
        hierarchy: Option<&HierarchyStore>,
        project_filter: Option<&ProjectId>,
    ) -> Result<GraphSnapshot, MemoryError> {
        graph::build_graph_snapshot(self, hierarchy, project_filter)
    }

    pub fn organize_plan(
        &self,
        hierarchy: Option<&HierarchyStore>,
        project_filter: Option<&ProjectId>,
    ) -> Result<Vec<OrganizeSuggestion>, MemoryError> {
        organize::plan_organization(self, hierarchy, project_filter)
    }

    pub fn organize_apply(
        &self,
        suggestions: &[OrganizeSuggestion],
    ) -> Result<OrganizeRollbackSnapshot, MemoryError> {
        organize::apply_suggestions(self, suggestions)
    }

    pub fn organize_undo(&self, snapshot_id: &str) -> Result<usize, MemoryError> {
        organize::undo_snapshot(self, snapshot_id)
    }

    pub fn rebuild_index(&self, scope: Option<MemoryScope>) -> Result<usize, MemoryError> {
        let mut total = 0;
        for (_sc, dir) in self.resolve_scopes(scope)? {
            total += index::rebuild(&dir)?;
        }
        Ok(total)
    }

    fn scope_dir(&self, scope: MemoryScope) -> Result<PathBuf, MemoryError> {
        match scope {
            MemoryScope::Global => Ok(self.global_dir.clone()),
            MemoryScope::Project => self
                .project_dir
                .clone()
                .ok_or(MemoryError::ProjectScopeUnavailable),
            other => Err(MemoryError::InvalidInput(format!(
                "unsupported memory scope `{}`",
                other.as_str()
            ))),
        }
    }

    fn resolve_scopes(
        &self,
        scope: Option<MemoryScope>,
    ) -> Result<Vec<(MemoryScope, PathBuf)>, MemoryError> {
        if let Some(sc) = scope {
            Ok(vec![(sc, self.scope_dir(sc)?)])
        } else {
            let mut out = vec![(MemoryScope::Global, self.global_dir.clone())];
            if let Some(proj) = &self.project_dir {
                out.push((MemoryScope::Project, proj.clone()));
            }
            Ok(out)
        }
    }

    fn resolve_lookup_order(
        &self,
        scope: Option<MemoryScope>,
    ) -> Result<Vec<(MemoryScope, PathBuf)>, MemoryError> {
        if let Some(sc) = scope {
            Ok(vec![(sc, self.scope_dir(sc)?)])
        } else {
            let mut out = Vec::new();
            if let Some(proj) = &self.project_dir {
                out.push((MemoryScope::Project, proj.clone()));
            }
            out.push((MemoryScope::Global, self.global_dir.clone()));
            Ok(out)
        }
    }
}

fn read_scope_entries(scope: MemoryScope, dir: &Path) -> Result<Vec<MemoryEntry>, MemoryError> {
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

fn into_protocol_entry(scope: MemoryScope, parsed: ParsedMemoryFile) -> MemoryEntry {
    MemoryEntry {
        id: parsed.id,
        scope,
        title: parsed.title,
        content: parsed.content,
        tags: parsed.tags,
        pinned: parsed.pinned,
        kind: parsed.kind,
        project_id: parsed.project_id,
        topic: parsed.topic,
        links: parsed.links,
        supersedes: parsed.supersedes,
        source_thread_id: parsed.source_thread_id,
        created_at: parsed.created_at,
        updated_at: parsed.updated_at,
    }
}

fn scope_sort_key(scope: MemoryScope) -> u8 {
    match scope {
        MemoryScope::Global => 0,
        MemoryScope::Project => 1,
        _ => 2,
    }
}

fn entry_file_path(dir: &Path, valid_id: &str) -> PathBuf {
    dir.join(format!("{valid_id}.md"))
}

fn validate_id(raw: &str) -> Result<String, MemoryError> {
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

fn generate_memory_id(title: &str) -> String {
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

fn normalize_tags(tags: Vec<String>) -> Vec<String> {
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

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn test_store() -> (TempDir, TempDir, MemoryStore) {
        let global = TempDir::new().expect("global tempdir");
        let project = TempDir::new().expect("project tempdir");
        let store = MemoryStore::new(
            global.path().to_path_buf(),
            Some(project.path().to_path_buf()),
        );
        (global, project, store)
    }

    #[test]
    fn crud_roundtrip_and_markdown_files_on_disk() {
        let (_g, proj, store) = test_store();

        let saved = store
            .save(
                SaveMemoryRequest::new(
                    MemoryScope::Project,
                    "Workspace Build Rules",
                    "Always run cargo clippy with -D warnings before merge.",
                )
                .with_id("build-rules")
                .with_tags(vec!["rust".to_owned(), "ci".to_owned()])
                .with_pinned(false),
            )
            .expect("save project memory");

        assert_eq!(saved.id, "build-rules");
        assert_eq!(saved.scope, MemoryScope::Project);
        assert!(!saved.pinned);
        assert!(proj.path().join("build-rules.md").exists());
        assert!(proj.path().join("index.sqlite").exists());

        let loaded = store
            .get(MemoryScope::Project, "build-rules")
            .expect("get")
            .expect("exists");
        assert_eq!(loaded.title, "Workspace Build Rules");
        assert_eq!(loaded.tags, vec!["rust", "ci"]);

        let pinned = store
            .set_pinned(Some(MemoryScope::Project), "build-rules", true)
            .expect("pin");
        assert!(pinned.pinned);

        let updated = store
            .save(
                SaveMemoryRequest::new(
                    MemoryScope::Project,
                    "Workspace Build Rules",
                    "Updated content: run fmt, clippy, and test.",
                )
                .with_id("build-rules")
                .with_pinned(true),
            )
            .expect("update");
        assert_eq!(updated.created_at, saved.created_at);
        assert!(updated.updated_at >= saved.updated_at);

        assert!(store.delete(None, "build-rules").expect("delete"));
        assert!(!store.delete(None, "build-rules").expect("delete again"));
        assert!(
            store
                .get(MemoryScope::Project, "build-rules")
                .expect("get after delete")
                .is_none()
        );
    }

    #[test]
    fn fts5_search_and_external_markdown_auto_sync() {
        let (_g, proj, store) = test_store();

        store
            .save(
                SaveMemoryRequest::new(
                    MemoryScope::Global,
                    "Preferred Editor",
                    "User prefers dark theme and compact tool cards.",
                )
                .with_id("prefs-ui")
                .with_tags(vec!["ui".to_owned(), "theme".to_owned()]),
            )
            .expect("save global");

        store
            .save(
                SaveMemoryRequest::new(
                    MemoryScope::Project,
                    "SQLite FTS5 Notes",
                    "Use porter unicode61 tokenizer for fast full-text memory search.",
                )
                .with_id("fts5-notes")
                .with_tags(vec!["sqlite".to_owned(), "search".to_owned()]),
            )
            .expect("save project");

        let hits = store
            .search("tokenizer full-text", None, 10)
            .expect("search");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].entry.id, "fts5-notes");
        assert!(hits[0].score > 0.0);

        let punct_hits = store
            .search("std::io \"unclosed-quote\" /foo/bar", None, 10)
            .expect("punct query");
        assert_eq!(punct_hits.len(), 0);

        let external_md = "---\nid: external-note\ntitle: \"External Hand-Edited Note\"\ntags: [manual, ops]\npinned: false\ncreated_at: 2026-12-12T00:00:00Z\nupdated_at: 2026-12-12T00:00:00Z\n---\n\nDeployment uses blue-green rollout with canary checks.\n";
        fs::write(proj.path().join("external-note.md"), external_md).expect("write external");
        let _ = fs::remove_file(proj.path().join("index.sqlite"));

        let ext_hits = store
            .search("canary rollout", Some(MemoryScope::Project), 5)
            .expect("search external");
        assert_eq!(ext_hits.len(), 1);
        assert_eq!(ext_hits[0].entry.id, "external-note");
    }

    #[test]
    fn pinned_memory_block_is_deterministic_and_excludes_unpinned() {
        let (_g, _p, store) = test_store();

        store
            .save(
                SaveMemoryRequest::new(
                    MemoryScope::Project,
                    "Unpinned Scratch",
                    "Should never appear in static system prompt prefix.",
                )
                .with_id("z-unpinned")
                .with_pinned(false),
            )
            .expect("save unpinned");

        store
            .save(
                SaveMemoryRequest::new(
                    MemoryScope::Project,
                    "Project Rule B",
                    "No unwrap in non-test code.",
                )
                .with_id("b-rule")
                .with_pinned(true),
            )
            .expect("save b");

        store
            .save(
                SaveMemoryRequest::new(
                    MemoryScope::Global,
                    "Global Style A",
                    "Keep responses concise.",
                )
                .with_id("a-style")
                .with_pinned(true),
            )
            .expect("save a");

        let block_first = store.pinned_memory_block().expect("pinned block 1");
        let block_second = store.pinned_memory_block().expect("pinned block 2");
        assert_eq!(block_first, block_second);
        assert!(block_first.contains("[global] **Global Style A**"));
        assert!(block_first.contains("[project] **Project Rule B**"));
        assert!(!block_first.contains("Unpinned Scratch"));

        let global_pos = block_first.find("[global]").expect("global pos");
        let project_pos = block_first.find("[project]").expect("project pos");
        assert!(global_pos < project_pos);
    }

    #[test]
    fn rejects_invalid_ids_and_oversized_content() {
        let (_g, _p, store) = test_store();

        let bad_id = store
            .save(SaveMemoryRequest::new(MemoryScope::Global, "Bad", "body").with_id("../escape"));
        assert!(matches!(bad_id, Err(MemoryError::InvalidInput(_))));

        let small_store = store.with_limits(16, 16, 64);
        let too_big = small_store.save(SaveMemoryRequest::new(
            MemoryScope::Global,
            "Big",
            "0123456789abcdef0123456789",
        ));
        assert!(matches!(too_big, Err(MemoryError::ContentTooLarge { .. })));
    }
}
