use std::path::{Path, PathBuf};

use agent_protocol::MemoryScope;
use directories::BaseDirs;

pub const DEFAULT_MAX_CONTENT_BYTES: usize = 32 * 1024;
pub const DEFAULT_MAX_TITLE_BYTES: usize = 256;
pub const DEFAULT_MAX_TAGS: usize = 32;
pub const DEFAULT_MAX_SEARCH_RESULTS: usize = 50;
pub const DEFAULT_MAX_PINNED_BLOCK_BYTES: usize = 8 * 1024;
pub const DEFAULT_MAX_LIST_LIMIT: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveMemoryRequest {
    pub id: Option<String>,
    pub scope: MemoryScope,
    pub title: String,
    pub content: String,
    pub tags: Vec<String>,
    pub pinned: bool,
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
}

pub fn default_global_memory_dir() -> PathBuf {
    if let Some(base) = BaseDirs::new() {
        return base.home_dir().join(".darkhorse").join("memory");
    }
    PathBuf::from(".darkhorse").join("memory")
}

pub fn project_memory_dir(workspace_dir: &Path) -> PathBuf {
    workspace_dir.join(".darkhorse").join("memory")
}
