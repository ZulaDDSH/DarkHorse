use std::path::PathBuf;
use std::str::FromStr;
use std::time::Instant;

use agent_core::{
    CoreError, DEFAULT_MAX_CONTENT_BYTES, DEFAULT_MAX_SNIPPET_BYTES, Tool, ToolContext,
};
use agent_protocol::{ApprovalKind, CommitmentStatus, ProjectId, ToolOutputEnvelope};
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::error::ToolsError;
use crate::memory::shared::{bounded_json_envelope, build_store};

#[derive(Debug, Clone)]
pub struct MemoryCommitmentsTool {
    global_dir: Option<PathBuf>,
}

impl Default for MemoryCommitmentsTool {
    fn default() -> Self {
        Self::new()
    }
}

impl MemoryCommitmentsTool {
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
struct MemoryCommitmentsInput {
    #[serde(default)]
    project: Option<String>,
    #[serde(default)]
    status: Option<CommitmentStatus>,
    #[serde(default)]
    include_snoozed: bool,
}

#[async_trait]
impl Tool for MemoryCommitmentsTool {
    fn name(&self) -> &'static str {
        "memory_commitments"
    }

    fn description(&self) -> &'static str {
        "Pull open commitments and follow-up loops for the active project or globally."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "project": {
                    "type": "string",
                    "description": "Optional project_id filter."
                },
                "status": {
                    "type": "string",
                    "enum": ["open", "done", "snoozed", "dismissed"]
                },
                "include_snoozed": {
                    "type": "boolean"
                }
            }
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
        let params: MemoryCommitmentsInput = serde_json::from_value(input).map_err(|err| {
            ToolsError::InvalidInput(err.to_string()).into_core_error(self.name())
        })?;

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

        let store = build_store(
            self.global_dir.as_ref(),
            ctx,
            DEFAULT_MAX_CONTENT_BYTES,
            DEFAULT_MAX_SNIPPET_BYTES,
        );
        let status = params.status;
        let include_snoozed = params.include_snoozed;

        let commitments = tokio::task::spawn_blocking(move || {
            store.commitments_list(project_id.as_ref(), status, include_snoozed)
        })
        .await
        .map_err(|err| CoreError::ToolExecution {
            tool: self.name().to_owned(),
            message: format!("memory commitments task failed: {err}"),
        })?
        .map_err(|err| CoreError::ToolExecution {
            tool: self.name().to_owned(),
            message: err.to_string(),
        })?;

        let payload = json!({
            "count": commitments.len(),
            "commitments": commitments,
        });
        bounded_json_envelope(started, &payload, self.name())
    }
}
