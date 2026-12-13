use std::time::Instant;

use agent_core::{SessionRecord, ToolSpec};
use agent_protocol::{AccessMode, HarnessEvent, ItemId, ThreadId, ToolOutputEnvelope, TurnId};
use futures_util::future::join_all;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::HarnessRuntime;
use crate::error::HarnessError;

pub(crate) const BATCH_TOOL_NAME: &str = "batch_tool";
pub(crate) const MAX_BATCH_INVOCATIONS: usize = 12;
pub(crate) const BATCH_TOOL_DESCRIPTION: &str = "Execute multiple independent tool calls in parallel in a single turn to avoid round-trip overhead.";
pub(crate) const BATCH_TOOL_SYSTEM_GUIDANCE: &str = "When making 2 or more independent tool calls (such as reading multiple files or running multiple searches), prefer calling `batch_tool` to execute them in parallel in a single turn instead of sequential round-trips. Up to 12 invocations are allowed per batch; do not nest `batch_tool` inside itself.";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct BatchInvocation {
    pub tool_name: String,
    #[serde(default = "default_empty_object")]
    pub arguments: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct BatchToolInput {
    invocations: Vec<BatchInvocation>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct BatchInvocationResult {
    pub index: usize,
    pub tool_name: String,
    pub is_error: bool,
    pub output: Value,
}

fn default_empty_object() -> Value {
    Value::Object(Map::new())
}

pub(crate) fn batch_tool_spec() -> ToolSpec {
    ToolSpec {
        name: BATCH_TOOL_NAME.to_owned(),
        description: BATCH_TOOL_DESCRIPTION.to_owned(),
        input_schema: json!({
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
        }),
    }
}

pub(crate) fn parse_and_validate_batch_input(input: Value) -> Result<Vec<BatchInvocation>, String> {
    let parsed: BatchToolInput =
        serde_json::from_value(input).map_err(|err| format!("invalid batch_tool input: {err}"))?;

    if parsed.invocations.is_empty() {
        return Err(
            "batch_tool `invocations` must contain at least one tool invocation".to_owned(),
        );
    }

    if parsed.invocations.len() > MAX_BATCH_INVOCATIONS {
        return Err(format!(
            "batch_tool supports at most {MAX_BATCH_INVOCATIONS} invocations per batch, got {}",
            parsed.invocations.len()
        ));
    }

    let mut validated = Vec::with_capacity(parsed.invocations.len());
    for (index, invocation) in parsed.invocations.into_iter().enumerate() {
        let trimmed = invocation.tool_name.trim();
        if trimmed.is_empty() {
            return Err(format!(
                "batch_tool invocation[{index}] has an empty `tool_name`"
            ));
        }
        if trimmed.eq_ignore_ascii_case(BATCH_TOOL_NAME) {
            return Err(format!(
                "recursive `{BATCH_TOOL_NAME}` invocation is not allowed (invocation[{index}])"
            ));
        }
        if !invocation.arguments.is_object() {
            return Err(format!(
                "batch_tool invocation[{index}] (`{trimmed}`) `arguments` must be a JSON object"
            ));
        }
        validated.push(BatchInvocation {
            tool_name: trimmed.to_owned(),
            arguments: invocation.arguments,
        });
    }

    Ok(validated)
}

impl HarnessRuntime {
    fn is_read_only_batch_invocation(&self, tool_name: &str) -> bool {
        if matches!(tool_name, "memory_save" | "memory_delete" | "memory_pin") {
            return false;
        }
        self.tools
            .get(tool_name)
            .is_none_or(|tool| tool.approval_kind().is_none())
    }

    async fn run_single_batch_entry(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        outer_item_id: &ItemId,
        index: usize,
        invocation: BatchInvocation,
        access_mode: AccessMode,
    ) -> BatchInvocationResult {
        let sub_item_id = ItemId::new(format!("{}:batch:{index}", outer_item_id.as_str()));
        let tool_name = invocation.tool_name;
        match self
            .execute_single_tool_with_access_mode(
                thread_id,
                turn_id,
                &sub_item_id,
                &tool_name,
                invocation.arguments,
                access_mode,
            )
            .await
        {
            Ok(env) => {
                let is_error = env.exit_code.is_some_and(|code| code != 0);
                let output = serde_json::to_value(&env)
                    .unwrap_or_else(|err| json!({ "error": err.to_string() }));
                BatchInvocationResult {
                    index,
                    tool_name,
                    is_error,
                    output,
                }
            }
            Err(err) => BatchInvocationResult {
                index,
                tool_name,
                is_error: true,
                output: json!({ "error": err.to_string() }),
            },
        }
    }

    pub(crate) async fn execute_batch_tool(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        item_id: &ItemId,
        arguments: Value,
        access_mode: AccessMode,
    ) -> Result<ToolOutputEnvelope, HarnessError> {
        let started = Instant::now();
        let started_event = HarnessEvent::ToolCallStarted {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            item_id: item_id.clone(),
            tool_name: BATCH_TOOL_NAME.to_owned(),
            arguments: arguments.clone(),
        };
        let _ = self.event_tx.send(started_event.clone());
        let _ = self
            .sessions
            .append(thread_id, &SessionRecord::Event(started_event));

        let invocations = match parse_and_validate_batch_input(arguments) {
            Ok(list) => list,
            Err(msg) => {
                let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
                let err_env = self.bound_tool_output(ToolOutputEnvelope::from_output(
                    Some(1),
                    duration_ms,
                    String::new(),
                    msg,
                ));
                let completed_event = HarnessEvent::ToolCallCompleted {
                    thread_id: thread_id.clone(),
                    turn_id: turn_id.clone(),
                    item_id: item_id.clone(),
                    tool_name: BATCH_TOOL_NAME.to_owned(),
                    output: err_env.clone(),
                    is_error: true,
                };
                let _ = self.event_tx.send(completed_event.clone());
                let _ = self
                    .sessions
                    .append(thread_id, &SessionRecord::Event(completed_event));
                return Ok(err_env);
            }
        };

        let mut results: Vec<BatchInvocationResult> = Vec::with_capacity(invocations.len());
        let mut read_only_run: Vec<(usize, BatchInvocation)> = Vec::new();

        for (index, invocation) in invocations.into_iter().enumerate() {
            if self.is_read_only_batch_invocation(&invocation.tool_name) {
                read_only_run.push((index, invocation));
            } else {
                if !read_only_run.is_empty() {
                    let futs = read_only_run.drain(..).map(|(idx, inv)| {
                        self.run_single_batch_entry(
                            thread_id,
                            turn_id,
                            item_id,
                            idx,
                            inv,
                            access_mode,
                        )
                    });
                    results.extend(join_all(futs).await);
                }
                let res = self
                    .run_single_batch_entry(
                        thread_id,
                        turn_id,
                        item_id,
                        index,
                        invocation,
                        access_mode,
                    )
                    .await;
                results.push(res);
            }
        }

        if !read_only_run.is_empty() {
            let futs = read_only_run.into_iter().map(|(idx, inv)| {
                self.run_single_batch_entry(thread_id, turn_id, item_id, idx, inv, access_mode)
            });
            results.extend(join_all(futs).await);
        }

        let any_error = results.iter().any(|entry| entry.is_error);
        let serialized = serde_json::to_string(&results)?;
        let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        let envelope = self.bound_tool_output(ToolOutputEnvelope::from_output(
            Some(i32::from(any_error)),
            duration_ms,
            serialized,
            String::new(),
        ));

        let completed_event = HarnessEvent::ToolCallCompleted {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            item_id: item_id.clone(),
            tool_name: BATCH_TOOL_NAME.to_owned(),
            output: envelope.clone(),
            is_error: any_error,
        };
        let _ = self.event_tx.send(completed_event.clone());
        let _ = self
            .sessions
            .append(thread_id, &SessionRecord::Event(completed_event));

        Ok(envelope)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::pin::Pin;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use agent_core::{
        CompletionRequest, ContextCompactor, CoreError, JsonlSessionStore, LlmProvider,
        MockProvider, StreamEvent, Tool, ToolCallRequest, ToolContext, ToolRegistry,
    };
    use agent_protocol::{
        AccessMode, ApprovalDecision, ApprovalKind, HarnessEvent, ItemId, ProviderKind,
        ThreadCreateParams, ToolOutputEnvelope, TurnId,
    };
    use async_trait::async_trait;
    use futures_util::{Stream, stream};
    use serde_json::{Value, json};
    use tokio::sync::Barrier;

    use super::{
        BATCH_TOOL_NAME, BatchInvocationResult, MAX_BATCH_INVOCATIONS,
        parse_and_validate_batch_input,
    };
    use crate::approval::ApprovalBroker;
    use crate::policy::{PolicyEngine, SandboxPolicy};
    use crate::runtime::{HarnessConfig, HarnessRuntime};

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    struct BarrierReadTool {
        barrier: Arc<Barrier>,
    }

    #[async_trait]
    impl Tool for BarrierReadTool {
        fn name(&self) -> &'static str {
            "parallel_read"
        }

        fn description(&self) -> &'static str {
            "Test read-only tool that requires concurrent peers at a barrier"
        }

        fn input_schema(&self) -> Value {
            json!({
                "type": "object",
                "properties": { "label": { "type": "string" } },
                "required": ["label"]
            })
        }

        fn approval_kind(&self) -> Option<ApprovalKind> {
            None
        }

        async fn execute(
            &self,
            input: Value,
            _ctx: &ToolContext,
        ) -> Result<ToolOutputEnvelope, CoreError> {
            let label = input
                .get("label")
                .and_then(Value::as_str)
                .unwrap_or("unknown");
            let _ = self.barrier.wait().await;
            Ok(ToolOutputEnvelope::from_output(
                Some(0),
                1,
                format!("read:{label}"),
                String::new(),
            ))
        }
    }

    struct WriteFileStubTool;

    #[async_trait]
    impl Tool for WriteFileStubTool {
        fn name(&self) -> &'static str {
            "write_file"
        }

        fn description(&self) -> &'static str {
            "Writes a file in the workspace"
        }

        fn input_schema(&self) -> Value {
            json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "content": { "type": "string" }
                },
                "required": ["path", "content"]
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
            let path = input
                .get("path")
                .and_then(Value::as_str)
                .unwrap_or("out.txt");
            let content = input
                .get("content")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let target = ctx.workspace_dir.join(path);
            fs::write(&target, content)?;
            Ok(ToolOutputEnvelope::from_output(
                Some(0),
                1,
                format!("wrote:{path}"),
                String::new(),
            ))
        }
    }

    struct CapturingProvider {
        captured: Arc<Mutex<Vec<CompletionRequest>>>,
    }

    #[async_trait]
    impl LlmProvider for CapturingProvider {
        fn provider_kind(&self) -> ProviderKind {
            ProviderKind::Anthropic
        }

        async fn stream_completion(
            &self,
            req: CompletionRequest,
        ) -> Result<Pin<Box<dyn Stream<Item = Result<StreamEvent, CoreError>> + Send>>, CoreError>
        {
            if let Ok(mut guard) = self.captured.lock() {
                guard.push(req);
            }
            let events = vec![
                Ok(StreamEvent::TextDelta("done".to_owned())),
                Ok(StreamEvent::Finished {
                    stop_reason: Some("end_turn".to_owned()),
                }),
            ];
            Ok(Box::pin(stream::iter(events)))
        }
    }

    fn make_runtime(
        root: &std::path::Path,
        provider: Arc<dyn LlmProvider>,
        tools: ToolRegistry,
    ) -> Result<HarnessRuntime, Box<dyn std::error::Error>> {
        let policy = PolicyEngine::new(SandboxPolicy::workspace_default(root.to_path_buf()))?;
        Ok(HarnessRuntime::new(
            provider,
            Arc::new(tools),
            Arc::new(policy),
            Arc::new(ApprovalBroker::default()),
            JsonlSessionStore::new(root.join("sessions")),
            ContextCompactor::new(32_000, 8),
            HarnessConfig::new(root.to_path_buf(), "test-model"),
        ))
    }

    #[tokio::test]
    async fn registers_batch_tool_and_injects_system_prompt_guidance() -> TestResult {
        let tmp = tempfile::tempdir()?;
        let captured = Arc::new(Mutex::new(Vec::new()));
        let provider = Arc::new(CapturingProvider {
            captured: Arc::clone(&captured),
        });
        let mut tools = ToolRegistry::new();
        tools.register(Arc::new(BarrierReadTool {
            barrier: Arc::new(Barrier::new(1)),
        }));
        let rt = make_runtime(tmp.path(), provider, tools)?;
        let thread = rt.create_thread(ThreadCreateParams {
            title: Some("batch-spec".to_owned()),
            workspace_dir: None,
            session_id: None,
            model: None,
        })?;
        let _ = rt
            .run_turn(&thread.thread_id, &TurnId::new_v4(), "hi".to_owned(), None)
            .await?;

        let reqs = captured
            .lock()
            .map_err(|_| "captured mutex poisoned")?
            .clone();
        assert_eq!(reqs.len(), 1);
        assert!(reqs[0].tools.iter().any(|t| t.name == BATCH_TOOL_NAME));
        let sys = reqs[0].system.as_deref().unwrap_or_default();
        assert!(sys.contains(BATCH_TOOL_NAME));
        Ok(())
    }

    #[tokio::test]
    async fn executes_read_only_invocations_concurrently_in_order() -> TestResult {
        let tmp = tempfile::tempdir()?;
        let mut tools = ToolRegistry::new();
        tools.register(Arc::new(BarrierReadTool {
            barrier: Arc::new(Barrier::new(3)),
        }));

        let provider = Arc::new(MockProvider::new(vec![
            vec![
                Ok(StreamEvent::ToolCall(ToolCallRequest {
                    id: "call_batch_1".to_owned(),
                    name: BATCH_TOOL_NAME.to_owned(),
                    arguments: json!({
                        "invocations": [
                            { "tool_name": "parallel_read", "arguments": { "label": "a" } },
                            { "tool_name": "parallel_read", "arguments": { "label": "b" } },
                            { "tool_name": "parallel_read", "arguments": { "label": "c" } }
                        ]
                    }),
                })),
                Ok(StreamEvent::Finished {
                    stop_reason: Some("tool_use".to_owned()),
                }),
            ],
            vec![
                Ok(StreamEvent::TextDelta("all three read".to_owned())),
                Ok(StreamEvent::Finished {
                    stop_reason: Some("end_turn".to_owned()),
                }),
            ],
        ]));

        let rt = make_runtime(tmp.path(), provider, tools)?;
        let thread = rt.create_thread(ThreadCreateParams {
            title: Some("parallel-batch".to_owned()),
            workspace_dir: None,
            session_id: None,
            model: None,
        })?;

        let reply = tokio::time::timeout(
            Duration::from_secs(5),
            rt.run_turn(
                &thread.thread_id,
                &TurnId::new_v4(),
                "read 3 files".to_owned(),
                None,
            ),
        )
        .await??;
        assert_eq!(reply, "all three read");

        let (_, records) = rt.resume_thread(&thread.thread_id)?;
        let batch_completed = records.into_iter().find_map(|rec| match rec {
            agent_core::SessionRecord::Event(HarnessEvent::ToolCallCompleted {
                tool_name,
                output,
                is_error,
                ..
            }) if tool_name == BATCH_TOOL_NAME => Some((output, is_error)),
            _ => None,
        });
        let (env, is_error) =
            batch_completed.ok_or("missing batch_tool ToolCallCompleted event")?;
        assert!(!is_error);
        let parsed: Vec<BatchInvocationResult> = serde_json::from_str(&env.stdout)?;
        assert_eq!(parsed.len(), 3);
        assert_eq!(parsed[0].index, 0);
        assert_eq!(parsed[0].output["stdout"], "read:a");
        assert_eq!(parsed[1].index, 1);
        assert_eq!(parsed[1].output["stdout"], "read:b");
        assert_eq!(parsed[2].index, 2);
        assert_eq!(parsed[2].output["stdout"], "read:c");
        Ok(())
    }

    #[tokio::test]
    async fn routes_inner_invocations_through_policy_and_approvals() -> TestResult {
        let tmp = tempfile::tempdir()?;
        let mut tools = ToolRegistry::new();
        tools.register(Arc::new(BarrierReadTool {
            barrier: Arc::new(Barrier::new(1)),
        }));
        tools.register(Arc::new(WriteFileStubTool));

        let rt = Arc::new(make_runtime(
            tmp.path(),
            Arc::new(MockProvider::new(Vec::new())),
            tools,
        )?);
        let thread = rt.create_thread(ThreadCreateParams {
            title: Some("policy-batch".to_owned()),
            workspace_dir: None,
            session_id: None,
            model: None,
        })?;

        rt.set_access_mode(AccessMode::ReadOnly);
        let env = rt
            .execute_tool_with_policy(
                &thread.thread_id,
                &TurnId::new_v4(),
                &ItemId::new_v4(),
                BATCH_TOOL_NAME,
                json!({
                    "invocations": [
                        { "tool_name": "parallel_read", "arguments": { "label": "ok" } },
                        { "tool_name": "write_file", "arguments": { "path": "blocked.txt", "content": "nope" } }
                    ]
                }),
            )
            .await?;
        assert_eq!(env.exit_code, Some(1));
        let results: Vec<BatchInvocationResult> = serde_json::from_str(&env.stdout)?;
        assert_eq!(results.len(), 2);
        assert!(!results[0].is_error);
        assert!(results[1].is_error);
        assert!(!tmp.path().join("blocked.txt").exists());

        rt.set_access_mode(AccessMode::WorkspaceWrite);
        let mut rx = rt.subscribe();
        let rt_approver = Arc::clone(&rt);
        let approver = tokio::spawn(async move {
            while let Ok(ev) = rx.recv().await {
                if let HarnessEvent::ApprovalRequested { request, .. } = ev {
                    let _ =
                        rt_approver.resolve_approval(&request.id, ApprovalDecision::ApproveOnce);
                    break;
                }
            }
        });

        let env_approved = rt
            .execute_tool_with_policy(
                &thread.thread_id,
                &TurnId::new_v4(),
                &ItemId::new_v4(),
                BATCH_TOOL_NAME,
                json!({
                    "invocations": [
                        { "tool_name": "write_file", "arguments": { "path": "allowed.txt", "content": "hello" } }
                    ]
                }),
            )
            .await?;
        approver.await?;
        assert_eq!(env_approved.exit_code, Some(0));
        assert_eq!(fs::read_to_string(tmp.path().join("allowed.txt"))?, "hello");
        Ok(())
    }

    #[tokio::test]
    async fn rejects_recursive_and_over_limit_batches() -> TestResult {
        let tmp = tempfile::tempdir()?;
        let rt = make_runtime(
            tmp.path(),
            Arc::new(MockProvider::new(Vec::new())),
            ToolRegistry::new(),
        )?;
        let thread = rt.create_thread(ThreadCreateParams {
            title: Some("validation-batch".to_owned()),
            workspace_dir: None,
            session_id: None,
            model: None,
        })?;

        let recursive_env = rt
            .execute_tool_with_policy(
                &thread.thread_id,
                &TurnId::new_v4(),
                &ItemId::new_v4(),
                BATCH_TOOL_NAME,
                json!({
                    "invocations": [
                        { "tool_name": "batch_tool", "arguments": { "invocations": [] } }
                    ]
                }),
            )
            .await?;
        assert_eq!(recursive_env.exit_code, Some(1));
        assert!(recursive_env.stderr.contains("recursive"));

        let over_limit: Vec<_> = (0..=MAX_BATCH_INVOCATIONS)
            .map(|i| json!({ "tool_name": "read_file", "arguments": { "path": format!("f{i}.txt") } }))
            .collect();
        let over_env = rt
            .execute_tool_with_policy(
                &thread.thread_id,
                &TurnId::new_v4(),
                &ItemId::new_v4(),
                BATCH_TOOL_NAME,
                json!({ "invocations": over_limit }),
            )
            .await?;
        assert_eq!(over_env.exit_code, Some(1));
        assert!(over_env.stderr.contains("at most 12"));

        assert!(parse_and_validate_batch_input(json!({ "invocations": [] })).is_err());
        Ok(())
    }
}
