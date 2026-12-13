use std::path::PathBuf;
use std::time::Instant;

use agent_core::{CoreError, PluginStore, SkillLoader, Tool, ToolContext, default_darkhorse_dir};
use agent_protocol::{ApprovalKind, ToolOutputEnvelope};
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Debug, Clone, Default)]
pub struct SkillReadTool {
    global_dir: Option<PathBuf>,
}

impl SkillReadTool {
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
struct SkillReadInput {
    name: String,
}

#[async_trait]
impl Tool for SkillReadTool {
    fn name(&self) -> &'static str {
        "skill_read"
    }

    fn description(&self) -> &'static str {
        "Load the full SKILL.md instructions for a named skill on demand."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "name": { "type": "string" }
            },
            "required": ["name"],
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
        let params: SkillReadInput =
            serde_json::from_value(input).map_err(|err| CoreError::ToolExecution {
                tool: self.name().to_owned(),
                message: err.to_string(),
            })?;
        let global_dir = self
            .global_dir
            .clone()
            .unwrap_or_else(default_darkhorse_dir);
        let plugin_store = PluginStore::new(global_dir.join("plugins"));
        let catalog =
            SkillLoader::discover_catalog(&global_dir, &ctx.workspace_dir, Some(&plugin_store))?;
        let skill = catalog
            .into_iter()
            .find(|s| s.name == params.name && s.enabled)
            .ok_or_else(|| CoreError::ToolExecution {
                tool: self.name().to_owned(),
                message: format!("skill `{}` not found or disabled", params.name),
            })?;
        let payload = json!({
            "name": skill.name,
            "description": skill.description,
            "scope": skill.scope,
            "triggers": skill.triggers,
            "tags": skill.tags,
            "allowed_tools": skill.allowed_tools,
            "body": skill.body,
        });
        let stdout =
            serde_json::to_string_pretty(&payload).map_err(|err| CoreError::ToolExecution {
                tool: self.name().to_owned(),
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
}
