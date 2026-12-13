use std::path::PathBuf;
use std::str::FromStr;
use std::time::Instant;

use agent_core::{
    CoreError, DEFAULT_MAX_CONTENT_BYTES, DEFAULT_MAX_SEARCH_RESULTS, DEFAULT_MAX_SNIPPET_BYTES,
    Tool, ToolContext,
};
use agent_protocol::{ApprovalKind, MemoryKind, MemoryScope, ProjectId, ToolOutputEnvelope};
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
    project: Option<String>,
    #[serde(default)]
    kind: Option<MemoryKind>,
    #[serde(default)]
    limit: Option<usize>,
}

#[async_trait]
impl Tool for MemorySearchTool {
    fn name(&self) -> &'static str {
        "memory_search"
    }

    fn description(&self) -> &'static str {
        "Search Second Brain notes via FTS5. Returns compact ranked snippets with citation handles `[mem_id | title | date]` without dumping full note bodies."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "query": {
                    "type": "string",
                    "description": "Full-text search query across title, tags, topic, and content."
                },
                "scope": {
                    "type": "string",
                    "enum": ["global", "project"]
                },
                "project": {
                    "type": "string",
                    "description": "Optional project_id filter."
                },
                "kind": {
                    "type": "string",
                    "enum": ["note", "decision", "voice", "session_distill", "commitment"]
                },
                "limit": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": DEFAULT_MAX_SEARCH_RESULTS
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

        let project_id = match params
            .project
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(raw) => Some(ProjectId::from_str(raw).map_err(|err| {
                ToolsError::InvalidInput(err.to_string()).into_core_error(self.name())
            })?),
            None => None,
        };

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
        let kind = params.kind;

        let hits = tokio::task::spawn_blocking(move || {
            store.search_filtered(&query, scope, project_id.as_ref(), kind, limit)
        })
        .await
        .map_err(|err| CoreError::ToolExecution {
            tool: self.name().to_owned(),
            message: format!("memory search task failed: {err}"),
        })?
        .map_err(|err| CoreError::ToolExecution {
            tool: self.name().to_owned(),
            message: err.to_string(),
        })?;

        let compact_hits: Vec<Value> = hits
            .into_iter()
            .map(|hit| {
                let date = hit.entry.created_at.format("%Y-%m-%d").to_string();
                let citation = format!("[{} | {} | {}]", hit.entry.id, hit.entry.title, date);
                json!({
                    "id": hit.entry.id,
                    "title": hit.entry.title,
                    "scope": hit.entry.scope,
                    "kind": hit.entry.kind,
                    "project_id": hit.entry.project_id,
                    "topic": hit.entry.topic,
                    "tags": hit.entry.tags,
                    "created_at": hit.entry.created_at,
                    "score": hit.score,
                    "snippet": hit.snippet,
                    "citation": citation,
                })
            })
            .collect();

        let payload = json!({
            "count": compact_hits.len(),
            "hits": compact_hits,
        });
        bounded_json_envelope(started, &payload, self.name())
    }
}
