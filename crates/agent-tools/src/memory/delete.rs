use std::path::PathBuf;
use std::time::Instant;

use agent_core::{
    CoreError, DEFAULT_MAX_CONTENT_BYTES, DEFAULT_MAX_SNIPPET_BYTES, Tool, ToolContext,
};
use agent_protocol::{ApprovalKind, MemoryScope, ToolOutputEnvelope};
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::error::ToolsError;
use crate::memory::shared::{bounded_json_envelope, build_store};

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
