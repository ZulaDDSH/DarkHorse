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
