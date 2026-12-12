use std::path::PathBuf;
use std::time::Instant;

use agent_core::truncation::truncate_head_tail;
use agent_core::{
    CoreError, DEFAULT_MAX_CONTENT_BYTES, DEFAULT_MAX_PINNED_BLOCK_BYTES,
    DEFAULT_MAX_SEARCH_RESULTS, DEFAULT_MAX_SNIPPET_BYTES, MemoryStore, SaveMemoryRequest, Tool,
    ToolContext, default_global_memory_dir, project_memory_dir,
};
use agent_protocol::{ApprovalKind, MemoryScope, ToolOutputEnvelope};
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::error::ToolsError;
use crate::fs::elapsed_ms;

pub const DEFAULT_MEMORY_SEARCH_LIMIT: usize = 10;
pub const DEFAULT_MEMORY_OUTPUT_BYTES: usize = 32 * 1024;
pub const DEFAULT_MEMORY_OUTPUT_LINES: usize = 500;

fn build_store(
    global_dir: Option<&PathBuf>,
    ctx: &ToolContext,
    max_content_bytes: usize,
    max_snippet_bytes: usize,
) -> MemoryStore {
    let global = global_dir
        .cloned()
        .unwrap_or_else(default_global_memory_dir);
    let project = Some(project_memory_dir(&ctx.workspace_dir));
    MemoryStore::new(global, project).with_limits(
        max_content_bytes,
        max_snippet_bytes,
        DEFAULT_MAX_PINNED_BLOCK_BYTES,
    )
}

fn bounded_json_envelope(
    started: Instant,
    payload: &Value,
    tool_name: &str,
) -> Result<ToolOutputEnvelope, CoreError> {
    let serialized = serde_json::to_string_pretty(payload)
        .map_err(|err| ToolsError::Serialization(err).into_core_error(tool_name))?;
    let truncated = truncate_head_tail(
        &serialized,
        DEFAULT_MEMORY_OUTPUT_BYTES,
        DEFAULT_MEMORY_OUTPUT_LINES,
    );
    Ok(ToolOutputEnvelope {
        exit_code: Some(0),
        duration_ms: elapsed_ms(started),
        truncated: truncated.truncated,
        total_bytes: truncated.total_bytes,
        total_lines: truncated.total_lines,
        stdout: truncated.content,
        stderr: String::new(),
    })
}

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

#[derive(Debug, Clone)]
pub struct MemorySaveTool {
    global_dir: Option<PathBuf>,
    max_content_bytes: usize,
}

impl Default for MemorySaveTool {
    fn default() -> Self {
        Self::new()
    }
}

impl MemorySaveTool {
    pub const fn new() -> Self {
        Self {
            global_dir: None,
            max_content_bytes: DEFAULT_MAX_CONTENT_BYTES,
        }
    }

    pub fn with_global_dir(global_dir: PathBuf) -> Self {
        Self {
            global_dir: Some(global_dir),
            ..Self::new()
        }
    }

    pub const fn with_max_content_bytes(mut self, max_content_bytes: usize) -> Self {
        self.max_content_bytes = max_content_bytes;
        self
    }
}

#[derive(Debug, Deserialize)]
struct MemorySaveInput {
    #[serde(default)]
    id: Option<String>,
    #[serde(default = "default_project_scope")]
    scope: MemoryScope,
    title: String,
    content: String,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    pinned: bool,
}

const fn default_project_scope() -> MemoryScope {
    MemoryScope::Project
}

#[async_trait]
impl Tool for MemorySaveTool {
    fn name(&self) -> &'static str {
        "memory_save"
    }

    fn description(&self) -> &'static str {
        "Create or update a persistent Markdown memory entry in global or project scope."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "id": {
                    "type": "string",
                    "description": "Optional stable ASCII identifier (`a-z`, `0-9`, `-`, `_`) to update an existing memory or name a new one."
                },
                "scope": {
                    "type": "string",
                    "enum": ["global", "project"],
                    "description": "Storage scope (`project` by default, or `global` for user-wide memories)."
                },
                "title": {
                    "type": "string",
                    "description": "Short descriptive title for the memory."
                },
                "content": {
                    "type": "string",
                    "description": "Markdown body content of the memory (bounded to 32 KiB)."
                },
                "tags": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Optional tags for categorization and search."
                },
                "pinned": {
                    "type": "boolean",
                    "description": "Whether to pin this memory into the static system prompt prefix (default false)."
                }
            },
            "required": ["title", "content"]
        })
    }

    fn approval_kind(&self) -> Option<ApprovalKind> {
        Some(ApprovalKind::FileWrite)
    }

    async fn execute(
        &self,
        input: Value,
        ctx: &ToolContext,
    ) -> Result<ToolOutputEnvelope, CoreError> {
        let started = Instant::now();
        let params: MemorySaveInput = serde_json::from_value(input).map_err(|err| {
            ToolsError::InvalidInput(err.to_string()).into_core_error(self.name())
        })?;

        let store = build_store(
            self.global_dir.as_ref(),
            ctx,
            self.max_content_bytes,
            DEFAULT_MAX_SNIPPET_BYTES,
        );
        let req = SaveMemoryRequest {
            id: params.id,
            scope: params.scope,
            title: params.title,
            content: params.content,
            tags: params.tags,
            pinned: params.pinned,
        };

        let entry = tokio::task::spawn_blocking(move || store.save(req))
            .await
            .map_err(|err| CoreError::ToolExecution {
                tool: self.name().to_owned(),
                message: format!("memory save task failed: {err}"),
            })?
            .map_err(|err| CoreError::ToolExecution {
                tool: self.name().to_owned(),
                message: err.to_string(),
            })?;

        let payload = json!({ "entry": entry });
        bounded_json_envelope(started, &payload, self.name())
    }
}

#[derive(Debug, Clone)]
pub struct MemoryDeleteTool {
    global_dir: Option<PathBuf>,
}

impl Default for MemoryDeleteTool {
    fn default() -> Self {
        Self::new()
    }
}

impl MemoryDeleteTool {
    pub const fn new() -> Self {
        Self { global_dir: None }
    }

    pub fn with_global_dir(global_dir: PathBuf) -> Self {
        Self {
            global_dir: Some(global_dir),
        }
    }
}

#[derive(Debug, Deserialize)]
struct MemoryDeleteInput {
    id: String,
    #[serde(default)]
    scope: Option<MemoryScope>,
}

#[async_trait]
impl Tool for MemoryDeleteTool {
    fn name(&self) -> &'static str {
        "memory_delete"
    }

    fn description(&self) -> &'static str {
        "Delete a persisted memory entry by ID from project or global scope."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "id": {
                    "type": "string",
                    "description": "Identifier of the memory entry to delete."
                },
                "scope": {
                    "type": "string",
                    "enum": ["global", "project"],
                    "description": "Optional scope (`project` or `global`). Omit to search project then global."
                }
            },
            "required": ["id"]
        })
    }

    fn approval_kind(&self) -> Option<ApprovalKind> {
        Some(ApprovalKind::FileWrite)
    }

    async fn execute(
        &self,
        input: Value,
        ctx: &ToolContext,
    ) -> Result<ToolOutputEnvelope, CoreError> {
        let started = Instant::now();
        let params: MemoryDeleteInput = serde_json::from_value(input).map_err(|err| {
            ToolsError::InvalidInput(err.to_string()).into_core_error(self.name())
        })?;

        let store = build_store(
            self.global_dir.as_ref(),
            ctx,
            DEFAULT_MAX_CONTENT_BYTES,
            DEFAULT_MAX_SNIPPET_BYTES,
        );
        let id = params.id;
        let scope = params.scope;

        let deleted = tokio::task::spawn_blocking(move || store.delete(scope, &id))
            .await
            .map_err(|err| CoreError::ToolExecution {
                tool: self.name().to_owned(),
                message: format!("memory delete task failed: {err}"),
            })?
            .map_err(|err| CoreError::ToolExecution {
                tool: self.name().to_owned(),
                message: err.to_string(),
            })?;

        let payload = json!({ "deleted": deleted });
        bounded_json_envelope(started, &payload, self.name())
    }
}

#[derive(Debug, Clone)]
pub struct MemoryPinTool {
    global_dir: Option<PathBuf>,
}

impl Default for MemoryPinTool {
    fn default() -> Self {
        Self::new()
    }
}

impl MemoryPinTool {
    pub const fn new() -> Self {
        Self { global_dir: None }
    }

    pub fn with_global_dir(global_dir: PathBuf) -> Self {
        Self {
            global_dir: Some(global_dir),
        }
    }
}

#[derive(Debug, Deserialize)]
struct MemoryPinInput {
    id: String,
    #[serde(default)]
    scope: Option<MemoryScope>,
    pinned: bool,
}

#[async_trait]
impl Tool for MemoryPinTool {
    fn name(&self) -> &'static str {
        "memory_pin"
    }

    fn description(&self) -> &'static str {
        "Pin or unpin a persisted memory entry by ID so only pinned memories are included in the static system prompt prefix."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "id": {
                    "type": "string",
                    "description": "Identifier of the memory entry to pin or unpin."
                },
                "scope": {
                    "type": "string",
                    "enum": ["global", "project"],
                    "description": "Optional scope (`project` or `global`). Omit to search project then global."
                },
                "pinned": {
                    "type": "boolean",
                    "description": "Set to true to pin the memory into the static system prompt prefix, or false to unpin it."
                }
            },
            "required": ["id", "pinned"]
        })
    }

    fn approval_kind(&self) -> Option<ApprovalKind> {
        Some(ApprovalKind::FileWrite)
    }

    async fn execute(
        &self,
        input: Value,
        ctx: &ToolContext,
    ) -> Result<ToolOutputEnvelope, CoreError> {
        let started = Instant::now();
        let params: MemoryPinInput = serde_json::from_value(input).map_err(|err| {
            ToolsError::InvalidInput(err.to_string()).into_core_error(self.name())
        })?;

        let store = build_store(
            self.global_dir.as_ref(),
            ctx,
            DEFAULT_MAX_CONTENT_BYTES,
            DEFAULT_MAX_SNIPPET_BYTES,
        );
        let id = params.id;
        let scope = params.scope;
        let pinned = params.pinned;

        let entry = tokio::task::spawn_blocking(move || store.set_pinned(scope, &id, pinned))
            .await
            .map_err(|err| CoreError::ToolExecution {
                tool: self.name().to_owned(),
                message: format!("memory pin task failed: {err}"),
            })?
            .map_err(|err| CoreError::ToolExecution {
                tool: self.name().to_owned(),
                message: err.to_string(),
            })?;

        let payload = json!({ "entry": entry });
        bounded_json_envelope(started, &payload, self.name())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use agent_protocol::{ThreadId, TurnId};
    use tempfile::TempDir;

    fn test_ctx(workspace: &TempDir) -> ToolContext {
        ToolContext::new(
            workspace.path().to_path_buf(),
            ThreadId::new("test-thread"),
            TurnId::new("test-turn"),
        )
    }

    #[tokio::test]
    async fn memory_tools_save_search_pin_and_delete_roundtrip() {
        let workspace = TempDir::new().expect("workspace tempdir");
        let global = TempDir::new().expect("global tempdir");
        let ctx = test_ctx(&workspace);

        let save_tool = MemorySaveTool::with_global_dir(global.path().to_path_buf());
        let search_tool = MemorySearchTool::with_global_dir(global.path().to_path_buf());
        let pin_tool = MemoryPinTool::with_global_dir(global.path().to_path_buf());
        let delete_tool = MemoryDeleteTool::with_global_dir(global.path().to_path_buf());

        let saved_out = save_tool
            .execute(
                json!({
                    "id": "deploy-notes",
                    "scope": "project",
                    "title": "Deployment Checklist",
                    "content": "Verify staging healthcheck before promoting canary.",
                    "tags": ["ops", "deploy"],
                    "pinned": false
                }),
                &ctx,
            )
            .await
            .expect("save tool");
        assert_eq!(saved_out.exit_code, Some(0));
        assert!(saved_out.stdout.contains("deploy-notes"));

        let pin_out = pin_tool
            .execute(
                json!({ "id": "deploy-notes", "scope": "project", "pinned": true }),
                &ctx,
            )
            .await
            .expect("pin tool");
        let pin_parsed: Value = serde_json::from_str(&pin_out.stdout).expect("parse pin json");
        assert_eq!(pin_parsed["entry"]["id"], "deploy-notes");
        assert_eq!(pin_parsed["entry"]["pinned"], true);

        let unpin_out = pin_tool
            .execute(json!({ "id": "deploy-notes", "pinned": false }), &ctx)
            .await
            .expect("unpin tool");
        let unpin_parsed: Value =
            serde_json::from_str(&unpin_out.stdout).expect("parse unpin json");
        assert_eq!(unpin_parsed["entry"]["pinned"], false);

        let missing_pin = pin_tool
            .execute(
                json!({ "id": "does-not-exist", "scope": "project", "pinned": true }),
                &ctx,
            )
            .await;
        assert!(missing_pin.is_err());

        let search_out = search_tool
            .execute(json!({ "query": "canary healthcheck", "limit": 5 }), &ctx)
            .await
            .expect("search tool");
        let parsed: Value = serde_json::from_str(&search_out.stdout).expect("parse search json");
        assert_eq!(parsed["count"], 1);
        assert_eq!(parsed["hits"][0]["entry"]["id"], "deploy-notes");

        let del_out = delete_tool
            .execute(json!({ "id": "deploy-notes", "scope": "project" }), &ctx)
            .await
            .expect("delete tool");
        let del_parsed: Value = serde_json::from_str(&del_out.stdout).expect("parse delete json");
        assert_eq!(del_parsed["deleted"], true);

        let after_search = search_tool
            .execute(json!({ "query": "canary" }), &ctx)
            .await
            .expect("search after delete");
        let after_parsed: Value =
            serde_json::from_str(&after_search.stdout).expect("parse after json");
        assert_eq!(after_parsed["count"], 0);
    }

    #[tokio::test]
    async fn memory_save_enforces_content_byte_bounds() {
        let workspace = TempDir::new().expect("workspace tempdir");
        let global = TempDir::new().expect("global tempdir");
        let ctx = test_ctx(&workspace);

        let save_tool =
            MemorySaveTool::with_global_dir(global.path().to_path_buf()).with_max_content_bytes(16);
        let res = save_tool
            .execute(
                json!({
                    "title": "Oversized",
                    "content": "This content is definitely longer than sixteen bytes."
                }),
                &ctx,
            )
            .await;
        assert!(res.is_err());
    }
}
