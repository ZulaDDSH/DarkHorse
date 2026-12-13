use std::path::PathBuf;
use std::time::Instant;

use agent_core::{
    CoreError, DEFAULT_MAX_CONTENT_BYTES, DEFAULT_MAX_SEARCH_RESULTS, DEFAULT_MAX_SNIPPET_BYTES,
    Tool, ToolContext,
};
use agent_protocol::{ApprovalKind, MemoryScope, ToolOutputEnvelope};
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::error::ToolsError;
use crate::memory::shared::{DEFAULT_MEMORY_SEARCH_LIMIT, bounded_json_envelope, build_store};

#[derive(Debug, Clone)]
pub struct MemorySearchTool {
    global_dir: Option<PathBuf>,
    max_results: usize,
    max_snippet_bytes: usize,
}

impl Default for MemorySearchTool {
    fn default() -> Self {
        Self::new()
    }
}

impl MemorySearchTool {
    pub const fn new() -> Self {
        Self {
            global_dir: None,
            max_results: DEFAULT_MAX_SEARCH_RESULTS,
            max_snippet_bytes: DEFAULT_MAX_SNIPPET_BYTES,
        }
    }

    pub fn with_global_dir(global_dir: PathBuf) -> Self {
        Self {
            global_dir: Some(global_dir),
            ..Self::new()
        }
    }

    pub const fn with_limits(mut self, max_results: usize, max_snippet_bytes: usize) -> Self {
        self.max_results = max_results;
        self.max_snippet_bytes = max_snippet_bytes;
        self
    }
}

#[derive(Debug, Deserialize)]
struct MemorySearchInput {
    query: String,
    #[serde(default)]
    scope: Option<MemoryScope>,
    #[serde(default)]
    limit: Option<usize>,
}

#[async_trait]
impl Tool for MemorySearchTool {
    fn name(&self) -> &'static str {
        "memory_search"
    }

    fn description(&self) -> &'static str {
        "Search persisted global and project Markdown memories using full-text search (FTS5)."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "query": {
                    "type": "string",
                    "description": "Full-text search query across memory title, tags, and content."
                },
                "scope": {
                    "type": "string",
                    "enum": ["global", "project"],
                    "description": "Optional scope filter. Omit to search both global and project memories."
                },
                "limit": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": DEFAULT_MAX_SEARCH_RESULTS,
                    "description": "Maximum number of hits to return (default 10)."
                }
            },
            "required": ["query"]
        })
    }

    fn approval_kind(&self) -> Option<ApprovalKind> {
        None
    }

    async fn execute(
        &self,
        input: Value,
        ctx: &ToolContext,
    ) -> Result<ToolOutputEnvelope, CoreError> {
        let started = Instant::now();
        let params: MemorySearchInput = serde_json::from_value(input).map_err(|err| {
            ToolsError::InvalidInput(err.to_string()).into_core_error(self.name())
        })?;

        if params.query.trim().is_empty() {
            return Err(ToolsError::InvalidInput("query cannot be empty".to_owned())
                .into_core_error(self.name()));
        }

        let max_limit = self.max_results.clamp(1, DEFAULT_MAX_SEARCH_RESULTS);
        let limit = params
            .limit
            .unwrap_or(DEFAULT_MEMORY_SEARCH_LIMIT)
            .clamp(1, max_limit);
        let store = build_store(
            self.global_dir.as_ref(),
            ctx,
            DEFAULT_MAX_CONTENT_BYTES,
            self.max_snippet_bytes,
        );
        let query = params.query;
        let scope = params.scope;

        let hits = tokio::task::spawn_blocking(move || store.search(&query, scope, limit))
            .await
            .map_err(|err| CoreError::ToolExecution {
                tool: self.name().to_owned(),
                message: format!("memory search task failed: {err}"),
            })?
            .map_err(|err| CoreError::ToolExecution {
                tool: self.name().to_owned(),
                message: err.to_string(),
            })?;

        let payload = json!({
            "count": hits.len(),
            "hits": hits,
        });
        bounded_json_envelope(started, &payload, self.name())
    }
}
