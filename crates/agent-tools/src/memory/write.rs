use std::path::PathBuf;
use std::str::FromStr;
use std::time::Instant;

use agent_core::{
    CoreError, DEFAULT_MAX_CONTENT_BYTES, DEFAULT_MAX_SNIPPET_BYTES, SaveMemoryRequest, Tool,
    ToolContext,
};
use agent_protocol::{ApprovalKind, MemoryKind, MemoryScope, ProjectId, ToolOutputEnvelope};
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
    #[serde(default)]
    kind: MemoryKind,
    #[serde(default)]
    project_id: Option<String>,
    #[serde(default)]
    topic: Option<String>,
    #[serde(default)]
    links: Vec<String>,
    #[serde(default)]
    supersedes: Option<String>,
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
        "Write a note, decision, or commitment linked to the current thread and project, updating the FTS5 index and commitments table."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "id": { "type": "string" },
                "scope": { "type": "string", "enum": ["global", "project"] },
                "title": { "type": "string" },
                "content": { "type": "string" },
                "tags": { "type": "array", "items": { "type": "string" } },
                "pinned": { "type": "boolean" },
                "kind": { "type": "string", "enum": ["note", "decision", "voice", "session_distill", "commitment"] },
                "project_id": { "type": "string" },
                "topic": { "type": "string" },
                "links": { "type": "array", "items": { "type": "string" } },
                "supersedes": { "type": "string" }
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

        let project_id = match params
            .project_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(raw) => Some(ProjectId::from_str(raw).map_err(|err| {
                ToolsError::InvalidInput(err.to_string()).into_core_error(self.name())
            })?),
            None => None,
        };

        let store = build_store(
            self.global_dir.as_ref(),
            ctx,
            self.max_content_bytes,
            DEFAULT_MAX_SNIPPET_BYTES,
        );
        let mut req = SaveMemoryRequest::new(params.scope, params.title, params.content)
            .with_tags(params.tags)
            .with_pinned(params.pinned)
            .with_kind(params.kind)
            .with_project_id(project_id)
            .with_topic(params.topic)
            .with_links(params.links)
            .with_supersedes(params.supersedes)
            .with_source_thread_id(Some(ctx.thread_id.clone()));
        if let Some(id) = params.id {
            req = req.with_id(id);
        }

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

        let date = entry.created_at.format("%Y-%m-%d").to_string();
        let citation = format!("[{} | {} | {}]", entry.id, entry.title, date);
        let payload = json!({ "entry": entry, "citation": citation });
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
                "id": { "type": "string" },
                "scope": { "type": "string", "enum": ["global", "project"] }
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
        "Pin or unpin a persisted memory entry by ID for the static system prompt prefix."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "id": { "type": "string" },
                "scope": { "type": "string", "enum": ["global", "project"] },
                "pinned": { "type": "boolean" }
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
