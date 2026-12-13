use std::fs;

use agent_core::{CoreError, Tool, ToolContext};
use agent_protocol::{ApprovalKind, ToolOutputEnvelope};
use async_trait::async_trait;
use serde_json::{Value, json};

pub(crate) type TestResult = Result<(), Box<dyn std::error::Error>>;

pub(crate) struct WriteStubTool;

#[async_trait]
impl Tool for WriteStubTool {
    fn name(&self) -> &'static str {
        "write_file"
    }

    fn description(&self) -> &'static str {
        "Writes text to a file"
    }

    fn input_schema(&self) -> Value {
        json!({"type": "object", "properties": {"path": {"type": "string"}, "content": {"type": "string"}}})
    }

    fn approval_kind(&self) -> Option<ApprovalKind> {
        Some(ApprovalKind::FileWrite)
    }

    async fn execute(
        &self,
        input: Value,
        ctx: &ToolContext,
    ) -> Result<ToolOutputEnvelope, CoreError> {
        let rel = input
            .get("path")
            .and_then(Value::as_str)
            .unwrap_or("out.txt");
        let content = input
            .get("content")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let target = ctx.workspace_dir.join(rel);
        fs::write(&target, content)?;
        Ok(ToolOutputEnvelope::from_output(
            Some(0),
            2,
            format!("wrote {}", target.display()),
            String::new(),
        ))
    }
}

pub(crate) struct NamedStubTool {
    pub tool_name: &'static str,
}

#[async_trait]
impl Tool for NamedStubTool {
    fn name(&self) -> &'static str {
        self.tool_name
    }

    fn description(&self) -> &'static str {
        "Stub tool for policy routing tests"
    }

    fn input_schema(&self) -> Value {
        json!({ "type": "object" })
    }

    fn approval_kind(&self) -> Option<ApprovalKind> {
        None
    }

    async fn execute(
        &self,
        _input: Value,
        _ctx: &ToolContext,
    ) -> Result<ToolOutputEnvelope, CoreError> {
        Ok(ToolOutputEnvelope::from_output(
            Some(0),
            1,
            format!("ok:{}", self.tool_name),
            String::new(),
        ))
    }
}
