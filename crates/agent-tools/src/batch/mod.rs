use agent_core::{CoreError, Tool, ToolContext};
use agent_protocol::{ApprovalKind, ToolOutputEnvelope};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::error::ToolsError;

pub const BATCH_TOOL_NAME: &str = "batch_tool";
pub const MAX_BATCH_INVOCATIONS: usize = 12;
pub const BATCH_TOOL_DESCRIPTION: &str = "Execute multiple independent tool calls in parallel in a single turn to avoid round-trip overhead.";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchInvocation {
    pub tool_name: String,
    #[serde(default = "default_empty_object")]
    pub arguments: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchToolInput {
    pub invocations: Vec<BatchInvocation>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchInvocationResult {
    pub index: usize,
    pub tool_name: String,
    pub is_error: bool,
    pub output: Value,
}

fn default_empty_object() -> Value {
    Value::Object(Map::new())
}

pub fn batch_tool_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "invocations": {
                "type": "array",
                "description": "Independent tool invocations to execute in parallel (1 to 12 items; recursive batch_tool calls are forbidden).",
                "minItems": 1,
                "maxItems": MAX_BATCH_INVOCATIONS,
                "items": {
                    "type": "object",
                    "properties": {
                        "tool_name": {
                            "type": "string",
                            "description": "Name of the registered tool to invoke (cannot be `batch_tool`)."
                        },
                        "arguments": {
                            "type": "object",
                            "description": "JSON object of arguments for the target tool.",
                            "additionalProperties": true
                        }
                    },
                    "required": ["tool_name", "arguments"],
                    "additionalProperties": false
                }
            }
        },
        "required": ["invocations"],
        "additionalProperties": false
    })
}

pub fn parse_and_validate_batch_input(input: Value) -> Result<Vec<BatchInvocation>, ToolsError> {
    let parsed: BatchToolInput = serde_json::from_value(input)
        .map_err(|err| ToolsError::InvalidInput(format!("invalid batch_tool input: {err}")))?;

    if parsed.invocations.is_empty() {
        return Err(ToolsError::InvalidInput(
            "batch_tool `invocations` must contain at least one tool invocation".to_owned(),
        ));
    }

    if parsed.invocations.len() > MAX_BATCH_INVOCATIONS {
        return Err(ToolsError::InvalidInput(format!(
            "batch_tool supports at most {MAX_BATCH_INVOCATIONS} invocations per batch, got {}",
            parsed.invocations.len()
        )));
    }

    let mut validated = Vec::with_capacity(parsed.invocations.len());
    for (index, invocation) in parsed.invocations.into_iter().enumerate() {
        let trimmed = invocation.tool_name.trim();
        if trimmed.is_empty() {
            return Err(ToolsError::InvalidInput(format!(
                "batch_tool invocation[{index}] has an empty `tool_name`"
            )));
        }
        if trimmed.eq_ignore_ascii_case(BATCH_TOOL_NAME) {
            return Err(ToolsError::InvalidInput(format!(
                "recursive `{BATCH_TOOL_NAME}` invocation is not allowed (invocation[{index}])"
            )));
        }
        if !invocation.arguments.is_object() {
            return Err(ToolsError::InvalidInput(format!(
                "batch_tool invocation[{index}] (`{trimmed}`) `arguments` must be a JSON object"
            )));
        }
        validated.push(BatchInvocation {
            tool_name: trimmed.to_owned(),
            arguments: invocation.arguments,
        });
    }

    Ok(validated)
}

#[derive(Debug, Default, Clone, Copy)]
pub struct BatchTool;

impl BatchTool {
    pub fn new() -> Self {
        Self
    }
}

#[async_trait]
impl Tool for BatchTool {
    fn name(&self) -> &'static str {
        BATCH_TOOL_NAME
    }

    fn description(&self) -> &'static str {
        BATCH_TOOL_DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        batch_tool_input_schema()
    }

    fn approval_kind(&self) -> Option<ApprovalKind> {
        None
    }

    async fn execute(
        &self,
        input: Value,
        _ctx: &ToolContext,
    ) -> Result<ToolOutputEnvelope, CoreError> {
        let _ = parse_and_validate_batch_input(input)
            .map_err(|err| err.into_core_error(BATCH_TOOL_NAME))?;
        Err(CoreError::ToolExecution {
            tool: BATCH_TOOL_NAME.to_owned(),
            message: "batch_tool must be dispatched through HarnessRuntime so every inner invocation passes through policy and approval checks".to_owned(),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use agent_core::{Tool, ToolContext};
    use agent_protocol::{ThreadId, TurnId};
    use serde_json::json;

    use super::{
        BATCH_TOOL_NAME, BatchTool, MAX_BATCH_INVOCATIONS, batch_tool_input_schema,
        parse_and_validate_batch_input,
    };

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    #[test]
    fn batch_schema_defines_invocations_bounds_and_fields() {
        let tool = BatchTool::new();
        assert_eq!(tool.name(), BATCH_TOOL_NAME);
        assert!(tool.approval_kind().is_none());

        let schema = batch_tool_input_schema();
        assert_eq!(schema["type"], "object");
        assert_eq!(schema["required"], json!(["invocations"]));
        assert_eq!(schema["properties"]["invocations"]["minItems"], 1);
        assert_eq!(
            schema["properties"]["invocations"]["maxItems"],
            MAX_BATCH_INVOCATIONS
        );
        assert_eq!(
            schema["properties"]["invocations"]["items"]["required"],
            json!(["tool_name", "arguments"])
        );
    }

    #[test]
    fn parse_valid_batch_invocations_and_default_arguments() -> TestResult {
        let parsed = parse_and_validate_batch_input(json!({
            "invocations": [
                { "tool_name": "read_file", "arguments": { "path": "Cargo.toml" } },
                { "tool_name": "git_status" }
            ]
        }))?;
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].tool_name, "read_file");
        assert_eq!(parsed[0].arguments, json!({ "path": "Cargo.toml" }));
        assert_eq!(parsed[1].tool_name, "git_status");
        assert_eq!(parsed[1].arguments, json!({}));
        Ok(())
    }

    #[test]
    fn rejects_empty_invocations() {
        let err = parse_and_validate_batch_input(json!({ "invocations": [] }));
        assert!(err.is_err());
    }

    #[test]
    fn rejects_exceeding_max_invocations() {
        let items: Vec<_> = (0..=MAX_BATCH_INVOCATIONS)
            .map(|i| json!({ "tool_name": "read_file", "arguments": { "path": format!("f{i}.txt") } }))
            .collect();
        let err = parse_and_validate_batch_input(json!({ "invocations": items }));
        assert!(err.is_err());
    }

    #[test]
    fn rejects_recursive_batch_tool_invocation() {
        let err = parse_and_validate_batch_input(json!({
            "invocations": [
                { "tool_name": "read_file", "arguments": { "path": "a.txt" } },
                { "tool_name": "Batch_Tool", "arguments": { "invocations": [] } }
            ]
        }));
        assert!(err.is_err());
    }

    #[test]
    fn rejects_non_object_arguments_and_empty_tool_name() {
        let non_obj = parse_and_validate_batch_input(json!({
            "invocations": [
                { "tool_name": "read_file", "arguments": ["bad"] }
            ]
        }));
        assert!(non_obj.is_err());

        let empty_name = parse_and_validate_batch_input(json!({
            "invocations": [
                { "tool_name": "   ", "arguments": {} }
            ]
        }));
        assert!(empty_name.is_err());
    }

    #[tokio::test]
    async fn direct_execute_validates_and_requires_harness_dispatch() {
        let tool = BatchTool::new();
        let ctx = ToolContext::new(PathBuf::from("."), ThreadId::new_v4(), TurnId::new_v4());
        let res = tool
            .execute(
                json!({
                    "invocations": [
                        { "tool_name": "read_file", "arguments": { "path": "a.txt" } }
                    ]
                }),
                &ctx,
            )
            .await;
        assert!(res.is_err());
    }
}
