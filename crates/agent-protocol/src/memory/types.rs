use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::ids::{ProjectId, ThreadId};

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

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum MemoryKind {
    #[default]
    Note,
    Decision,
    Voice,
    SessionDistill,
    Commitment,
}

impl MemoryKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Note => "note",
            Self::Decision => "decision",
            Self::Voice => "voice",
            Self::SessionDistill => "session_distill",
            Self::Commitment => "commitment",
        }
    }

    pub fn parse_str(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "note" => Some(Self::Note),
            "decision" => Some(Self::Decision),
            "voice" => Some(Self::Voice),
            "session_distill" | "session-distill" | "distill" => Some(Self::SessionDistill),
            "commitment" => Some(Self::Commitment),
            _ => None,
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
    #[serde(default)]
    pub kind: MemoryKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<ProjectId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topic: Option<String>,
    #[serde(default)]
    pub links: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supersedes: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_thread_id: Option<ThreadId>,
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
            kind: MemoryKind::Note,
            project_id: None,
            topic: None,
            links: Vec::new(),
            supersedes: None,
            source_thread_id: None,
            created_at: now,
            updated_at: now,
        }
    }

    pub fn with_tags(mut self, tags: impl IntoIterator<Item = String>) -> Self {
        self.tags.extend(tags);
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

    pub fn into_note(self) -> MemoryNote {
        MemoryNote {
            id: self.id,
            title: self.title,
            project_id: self.project_id,
            topic: self.topic,
            kind: self.kind,
            tags: self.tags,
            links: self.links,
            supersedes: self.supersedes,
            source_thread_id: self.source_thread_id,
            pinned: self.pinned,
            created_at: self.created_at,
            updated_at: self.updated_at,
            body: self.content,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryNote {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<ProjectId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topic: Option<String>,
    #[serde(default)]
    pub kind: MemoryKind,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub links: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supersedes: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_thread_id: Option<ThreadId>,
    #[serde(default)]
    pub pinned: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub body: String,
}

impl From<MemoryEntry> for MemoryNote {
    fn from(entry: MemoryEntry) -> Self {
        entry.into_note()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MemorySearchHit {
    pub entry: MemoryEntry,
    pub score: f64,
    pub snippet: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryCitation {
    pub note_id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_name: Option<String>,
    pub created_at: DateTime<Utc>,
    pub excerpt: String,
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
        .with_pinned(true)
        .with_kind(MemoryKind::Decision);

        let json = serde_json::to_value(&entry).expect("serialize entry");
        assert_eq!(json["scope"], "project");
        assert_eq!(json["pinned"], true);
        assert_eq!(json["kind"], "decision");
        let decoded: MemoryEntry = serde_json::from_value(json).expect("deserialize entry");
        assert_eq!(decoded, entry);

        let note: MemoryNote = entry.clone().into();
        assert_eq!(note.body, entry.content);
        assert_eq!(note.kind, MemoryKind::Decision);

        let hit = MemorySearchHit {
            entry,
            score: 0.92,
            snippet: "Always run clippy...".to_owned(),
        };
        let hit_json = serde_json::to_string(&hit).expect("serialize hit");
        let decoded_hit: MemorySearchHit =
            serde_json::from_str(&hit_json).expect("deserialize hit");
        assert_eq!(decoded_hit, hit);
    }

    #[test]
    fn memory_entry_deserializes_with_defaults() {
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
        assert_eq!(entry.kind, MemoryKind::Note);
        assert_eq!(entry.tags, Vec::<String>::new());
        assert_eq!(entry.links, Vec::<String>::new());
        assert!(!entry.pinned);
    }
}
