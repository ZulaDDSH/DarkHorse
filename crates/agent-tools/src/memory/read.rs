use std::path::PathBuf;
use std::time::Instant;

use agent_core::{
    CoreError, DEFAULT_MAX_CONTENT_BYTES, DEFAULT_MAX_SNIPPET_BYTES, Tool, ToolContext,
};
use agent_protocol::{ApprovalKind, ToolOutputEnvelope};
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::error::ToolsError;
use crate::memory::shared::{bounded_json_envelope, build_store};

const MAX_READ_IDS: usize = 20;

#[derive(Debug, Clone)]
pub struct MemoryReadTool {
    global_dir: Option<PathBuf>,
}

impl Default for MemoryReadTool {
    fn default() -> Self {
        Self::new()
    }
}

impl MemoryReadTool {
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
struct MemoryReadInput {
    ids: Vec<String>,
}

#[async_trait]
impl Tool for MemoryReadTool {
    fn name(&self) -> &'static str {
        "memory_read"
    }

    fn description(&self) -> &'static str {
        "Fetch full Markdown bodies and 1-hop linked neighbor titles for specific memory note IDs."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "ids": {
                    "type": "array",
                    "items": { "type": "string" },
                    "minItems": 1,
                    "maxItems": MAX_READ_IDS
                }
            },
            "required": ["ids"]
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
        let params: MemoryReadInput = serde_json::from_value(input).map_err(|err| {
            ToolsError::InvalidInput(err.to_string()).into_core_error(self.name())
        })?;

        if params.ids.is_empty() {
            return Err(ToolsError::InvalidInput("ids cannot be empty".to_owned())
                .into_core_error(self.name()));
        }

        let ids: Vec<String> = params.ids.into_iter().take(MAX_READ_IDS).collect();
        let store = build_store(
            self.global_dir.as_ref(),
            ctx,
            DEFAULT_MAX_CONTENT_BYTES,
            DEFAULT_MAX_SNIPPET_BYTES,
        );

        let records = tokio::task::spawn_blocking(move || store.read_by_ids(&ids))
            .await
            .map_err(|err| CoreError::ToolExecution {
                tool: self.name().to_owned(),
                message: format!("memory read task failed: {err}"),
            })?
            .map_err(|err| CoreError::ToolExecution {
                tool: self.name().to_owned(),
                message: err.to_string(),
            })?;

        let notes: Vec<Value> = records
            .into_iter()
            .map(|rec| {
                let date = rec.note.created_at.format("%Y-%m-%d").to_string();
                let citation = format!("[{} | {} | {}]", rec.note.id, rec.note.title, date);
                let neighbors: Vec<Value> = rec
                    .linked_neighbors
                    .into_iter()
                    .map(|(id, title)| json!({ "id": id, "title": title }))
                    .collect();
                json!({
                    "citation": citation,
                    "note": rec.note,
                    "linked_neighbors": neighbors,
                })
            })
            .collect();

        let payload = json!({
            "count": notes.len(),
            "notes": notes,
        });
        bounded_json_envelope(started, &payload, self.name())
    }
}
