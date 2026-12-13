use std::cmp::Ordering;
use std::collections::HashMap;
use std::fs;

use agent_protocol::{MemoryEntry, MemoryScope, MemorySearchHit};
use chrono::Utc;

use crate::memory::error::MemoryError;
use crate::memory::index;
use crate::memory::markdown::{
    ParsedMemoryFile, read_markdown_file, truncate_utf8, write_markdown_atomic,
};
use crate::memory::store::parsing::{
    entry_file_path, generate_memory_id, into_protocol_entry, normalize_tags, read_scope_entries,
    validate_id,
};
use crate::memory::store::scope::MemoryStore;
use crate::memory::store::types::{
    DEFAULT_MAX_LIST_LIMIT, DEFAULT_MAX_SEARCH_RESULTS, DEFAULT_MAX_TITLE_BYTES, SaveMemoryRequest,
};

impl MemoryStore {
    pub fn list(&self, scope: Option<MemoryScope>) -> Result<Vec<MemoryEntry>, MemoryError> {
        self.list_filtered(scope, None, false, None)
    }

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
            let raw_hits = index::search(&dir, trimmed, capped_limit, self.max_snippet_bytes())?;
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
                        truncate_utf8(&entry.content, self.max_snippet_bytes())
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
        if req.content.len() > self.max_content_bytes() {
            return Err(MemoryError::ContentTooLarge {
                size: req.content.len(),
                max: self.max_content_bytes(),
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

        let parsed = ParsedMemoryFile {
            id: id.clone(),
            title,
            tags,
            pinned: req.pinned,
            created_at,
            updated_at: now,
            content: req.content,
        };

        write_markdown_atomic(&path, &parsed)?;
        let file_name = format!("{id}.md");
        index::upsert_single(&dir, &file_name, &parsed)?;

        Ok(into_protocol_entry(req.scope, parsed))
    }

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

    pub fn rebuild_index(&self, scope: Option<MemoryScope>) -> Result<usize, MemoryError> {
        let mut total = 0;
        for (_sc, dir) in self.resolve_scopes(scope)? {
            total += index::rebuild(&dir)?;
        }
        Ok(total)
    }
}
