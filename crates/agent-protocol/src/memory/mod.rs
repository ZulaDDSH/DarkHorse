use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum MemoryScope {
    Global,
    Project,
}

impl MemoryScope {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Global => "global",
            Self::Project => "project",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryEntry {
    pub id: String,
    pub scope: MemoryScope,
    pub title: String,
    pub content: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub pinned: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl MemoryEntry {
    pub fn new(scope: MemoryScope, title: impl Into<String>, content: impl Into<String>) -> Self {
        let now = Utc::now();
        Self {
            id: Uuid::new_v4().to_string(),
            scope,
            title: title.into(),
            content: content.into(),
            tags: Vec::new(),
            pinned: false,
            created_at: now,
            updated_at: now,
        }
    }

    pub fn with_tags(mut self, tags: impl IntoIterator<Item = String>) -> Self {
        self.tags.extend(tags);
        self
    }

    pub fn with_pinned(mut self, pinned: bool) -> Self {
        self.pinned = pinned;
        self
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MemorySearchHit {
    pub entry: MemoryEntry,
    pub score: f64,
    pub snippet: String,
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn memory_entry_and_hit_round_trip() {
        let entry = MemoryEntry::new(
            MemoryScope::Project,
            "Workspace rules",
            "Always run clippy with -D warnings.",
        )
        .with_tags(["rust".to_owned(), "lint".to_owned()])
        .with_pinned(true);

        let json = serde_json::to_value(&entry).expect("serialize entry");
        assert_eq!(json["scope"], "project");
        assert_eq!(json["pinned"], true);
        let decoded: MemoryEntry = serde_json::from_value(json).expect("deserialize entry");
        assert_eq!(decoded, entry);

        let hit = MemorySearchHit {
            entry: entry.clone(),
            score: 0.92,
            snippet: "Always run clippy...".to_owned(),
        };
        let hit_json = serde_json::to_string(&hit).expect("serialize hit");
        let decoded_hit: MemorySearchHit =
            serde_json::from_str(&hit_json).expect("deserialize hit");
        assert_eq!(decoded_hit, hit);
    }

    #[test]
    fn memory_entry_deserializes_with_default_tags_and_pinned() {
        let now = Utc::now();
        let json = serde_json::json!({
            "id": "mem-1",
            "scope": "global",
            "title": "Prefs",
            "content": "Concise replies",
            "created_at": now,
            "updated_at": now,
        });
        let entry: MemoryEntry = serde_json::from_value(json).expect("deserialize");
        assert_eq!(entry.scope, MemoryScope::Global);
        assert_eq!(entry.tags, Vec::<String>::new());
        assert!(!entry.pinned);
    }
}
