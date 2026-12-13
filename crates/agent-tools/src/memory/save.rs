use std::path::PathBuf;
use std::time::Instant;

use agent_core::{
    CoreError, DEFAULT_MAX_CONTENT_BYTES, DEFAULT_MAX_SNIPPET_BYTES, SaveMemoryRequest, Tool,
    ToolContext,
};
use agent_protocol::{ApprovalKind, MemoryScope, ToolOutputEnvelope};
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::error::ToolsError;
use crate::memory::shared::{bounded_json_envelope, build_store};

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
