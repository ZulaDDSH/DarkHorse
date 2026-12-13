use agent_protocol::{MemoryEntry, MemoryScope};
use chrono::Utc;

use crate::memory::error::MemoryError;
use crate::memory::index;
use crate::memory::markdown::{read_markdown_file, truncate_utf8, write_markdown_atomic};
use crate::memory::store::parsing::{
    entry_file_path, into_protocol_entry, read_scope_entries, scope_sort_key, validate_id,
};
use crate::memory::store::scope::MemoryStore;

impl MemoryStore {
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

            if block.len() + section.len() > self.max_pinned_block_bytes() {
                let remaining = self.max_pinned_block_bytes().saturating_sub(block.len());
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
}
