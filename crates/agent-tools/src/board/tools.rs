use std::sync::Arc;
use std::time::Instant;

use agent_core::{BoardStore, CoreError, Tool, ToolContext};
use agent_protocol::{
    ApprovalKind, CardId, ImplementationSummary, ProjectId, ToolOutputEnvelope,
    VerificationGateResult,
};
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};

fn resolve_store(store: Option<&Arc<BoardStore>>, ctx: &ToolContext) -> Arc<BoardStore> {
    store
        .cloned()
        .unwrap_or_else(|| Arc::new(BoardStore::for_workspace(&ctx.workspace_dir)))
}

fn json_envelope<T: serde::Serialize>(
    started: Instant,
    tool_name: &str,
    payload: &T,
) -> Result<ToolOutputEnvelope, CoreError> {
    let stdout = serde_json::to_string_pretty(payload).map_err(|err| CoreError::ToolExecution {
        tool: tool_name.to_owned(),
        message: err.to_string(),
    })?;
    let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    Ok(ToolOutputEnvelope::from_output(
        Some(0),
        duration_ms,
        stdout,
        String::new(),
    ))
}

#[derive(Debug, Clone, Default)]
pub struct TaskClaimTool {
    store: Option<Arc<BoardStore>>,
}

impl TaskClaimTool {
    pub const fn new() -> Self {
        Self { store: None }
    }

    pub fn with_store(store: Arc<BoardStore>) -> Self {
        Self { store: Some(store) }
    }
}

#[derive(Debug, Deserialize)]
struct TaskClaimInput {
    card_id: CardId,
    #[serde(default)]
    project_id: Option<ProjectId>,
}

#[async_trait]
impl Tool for TaskClaimTool {
    fn name(&self) -> &'static str {
        "task_claim"
    }

    fn description(&self) -> &'static str {
        "Claim a Pending or Auto Kanban card, moving it to InProgress and binding it to the active thread."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "card_id": { "type": "string" },
                "project_id": { "type": "string" }
            },
            "required": ["card_id"],
            "additionalProperties": false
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
        let params: TaskClaimInput =
            serde_json::from_value(input).map_err(|err| CoreError::ToolExecution {
                tool: self.name().to_owned(),
                message: err.to_string(),
            })?;
        let store = resolve_store(self.store.as_ref(), ctx);
        let card = store.claim_card(
            params.project_id.as_ref(),
            &params.card_id,
            ctx.thread_id.clone(),
        )?;
        json_envelope(started, self.name(), &json!({ "card": card }))
    }
}

#[derive(Debug, Clone, Default)]
pub struct TaskSetPlanTool {
    store: Option<Arc<BoardStore>>,
}

impl TaskSetPlanTool {
    pub const fn new() -> Self {
        Self { store: None }
    }

    pub fn with_store(store: Arc<BoardStore>) -> Self {
        Self { store: Some(store) }
    }
}

#[derive(Debug, Deserialize)]
struct TaskSetPlanInput {
    card_id: CardId,
    plan: String,
    #[serde(default)]
    project_id: Option<ProjectId>,
}

#[async_trait]
impl Tool for TaskSetPlanTool {
    fn name(&self) -> &'static str {
        "task_set_plan"
    }

    fn description(&self) -> &'static str {
        "Record a concise execution plan on a Kanban card before making file edits."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "card_id": { "type": "string" },
                "plan": { "type": "string" },
                "project_id": { "type": "string" }
            },
            "required": ["card_id", "plan"],
            "additionalProperties": false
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
        let params: TaskSetPlanInput =
            serde_json::from_value(input).map_err(|err| CoreError::ToolExecution {
                tool: self.name().to_owned(),
                message: err.to_string(),
            })?;
        let store = resolve_store(self.store.as_ref(), ctx);
        let card = store.set_plan(params.project_id.as_ref(), &params.card_id, params.plan)?;
        json_envelope(started, self.name(), &json!({ "card": card }))
    }
}

#[derive(Debug, Clone, Default)]
pub struct TaskCreateSubtaskTool {
    store: Option<Arc<BoardStore>>,
}

impl TaskCreateSubtaskTool {
    pub const fn new() -> Self {
        Self { store: None }
    }

    pub fn with_store(store: Arc<BoardStore>) -> Self {
        Self { store: Some(store) }
    }
}

#[derive(Debug, Deserialize)]
struct TaskCreateSubtaskInput {
    parent_card_id: CardId,
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    project_id: Option<ProjectId>,
}

#[async_trait]
impl Tool for TaskCreateSubtaskTool {
    fn name(&self) -> &'static str {
        "task_create_subtask"
    }

    fn description(&self) -> &'static str {
        "Spawn a linked child Kanban card under an existing parent card when work splits."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "parent_card_id": { "type": "string" },
                "title": { "type": "string" },
                "description": { "type": "string" },
                "project_id": { "type": "string" }
            },
            "required": ["parent_card_id", "title"],
            "additionalProperties": false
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
        let params: TaskCreateSubtaskInput =
            serde_json::from_value(input).map_err(|err| CoreError::ToolExecution {
                tool: self.name().to_owned(),
                message: err.to_string(),
            })?;
        let store = resolve_store(self.store.as_ref(), ctx);
        let card = store.create_subtask(
            params.project_id.as_ref(),
            &params.parent_card_id,
            params.title,
            params.description,
        )?;
        json_envelope(started, self.name(), &json!({ "card": card }))
    }
}

#[derive(Debug, Clone, Default)]
pub struct TaskSubmitForReviewTool {
    store: Option<Arc<BoardStore>>,
}

impl TaskSubmitForReviewTool {
    pub const fn new() -> Self {
        Self { store: None }
    }

    pub fn with_store(store: Arc<BoardStore>) -> Self {
        Self { store: Some(store) }
    }
}

#[derive(Debug, Deserialize)]
struct TaskSubmitForReviewInput {
    card_id: CardId,
    summary: String,
    #[serde(default)]
    files_touched: Vec<String>,
    #[serde(default)]
    verification_results: Vec<VerificationGateResult>,
    #[serde(default)]
    project_id: Option<ProjectId>,
}

#[async_trait]
impl Tool for TaskSubmitForReviewTool {
    fn name(&self) -> &'static str {
        "task_submit_for_review"
    }

    fn description(&self) -> &'static str {
        "Move a Kanban card to InTesting with its structured implementation summary and verification gate status."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "card_id": { "type": "string" },
                "summary": { "type": "string" },
                "files_touched": { "type": "array", "items": { "type": "string" } },
                "verification_results": { "type": "array", "items": { "type": "object" } },
                "project_id": { "type": "string" }
            },
            "required": ["card_id", "summary"],
            "additionalProperties": false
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
        let params: TaskSubmitForReviewInput =
            serde_json::from_value(input).map_err(|err| CoreError::ToolExecution {
                tool: self.name().to_owned(),
                message: err.to_string(),
            })?;
        let store = resolve_store(self.store.as_ref(), ctx);
        let summary = ImplementationSummary {
            summary: params.summary,
            files_touched: params.files_touched,
            verification_results: params.verification_results,
        };
        let card = store.submit_for_review(params.project_id.as_ref(), &params.card_id, summary)?;
        json_envelope(started, self.name(), &json!({ "card": card }))
    }
}
