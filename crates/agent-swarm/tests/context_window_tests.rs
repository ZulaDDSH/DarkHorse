#![forbid(unsafe_code)]

use std::collections::VecDeque;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use agent_core::{
    CompletionRequest, CoreError, LlmProvider, ProviderEventStream, StreamEvent, TokenUsage, Tool,
    ToolCallRequest, ToolContext, ToolRegistry,
};
use agent_harness::{ApprovalBroker, HarnessError, PolicyEngine, SandboxPolicy};
use agent_protocol::{
    AccessMode, ApprovalKind, HarnessEvent, ProviderKind, ThreadId, ToolOutputEnvelope, TurnId,
};
use agent_swarm::{AgentRole, AgentScope, SubAgentTask, SwarmBudget, SwarmCoordinator, SwarmError};
use async_trait::async_trait;
use serde_json::{Value, json};
use tempfile::tempdir;
use tokio::sync::{Mutex, broadcast};

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// Scripted provider that reports a context window and records each request.
struct WindowedProvider {
    window: Option<u64>,
    turns: Mutex<VecDeque<Vec<StreamEvent>>>,
    requests: Mutex<Vec<CompletionRequest>>,
}

impl WindowedProvider {
    fn new(window: Option<u64>, turns: Vec<Vec<StreamEvent>>) -> Self {
        Self {
            window,
            turns: Mutex::new(turns.into()),
            requests: Mutex::new(Vec::new()),
        }
    }
}

#[async_trait]
impl LlmProvider for WindowedProvider {
    fn provider_kind(&self) -> ProviderKind {
        ProviderKind::Custom("windowed".to_owned())
    }

    async fn context_window(&self, _model: &str) -> Option<u64> {
        self.window
    }

    async fn stream_completion(
        &self,
        request: CompletionRequest,
    ) -> Result<ProviderEventStream, CoreError> {
        self.requests.lock().await.push(request);
        let events = self
            .turns
            .lock()
            .await
            .pop_front()
            .unwrap_or_else(|| text_reply("done"));
        let items: Vec<Result<StreamEvent, CoreError>> = events.into_iter().map(Ok).collect();
        Ok(Box::pin(futures_util::stream::iter(items)))
    }
}

fn text_reply(text: &str) -> Vec<StreamEvent> {
    vec![
        StreamEvent::TextDelta(text.to_owned()),
        StreamEvent::Finished {
            stop_reason: Some("stop".to_owned()),
        },
    ]
}

fn reply_with_usage(text: &str, input_tokens: u64, output_tokens: u64) -> Vec<StreamEvent> {
    vec![
        StreamEvent::TextDelta(text.to_owned()),
        StreamEvent::Usage(TokenUsage {
            input_tokens,
            output_tokens,
            total_tokens: input_tokens + output_tokens,
            ..TokenUsage::default()
        }),
        StreamEvent::Finished {
            stop_reason: Some("stop".to_owned()),
        },
    ]
}

struct WriteFileStub;

#[async_trait]
impl Tool for WriteFileStub {
    fn name(&self) -> &'static str {
        "write_file"
    }

    fn description(&self) -> &'static str {
        "Writes a file in workspace"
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
        let rel = input.get("path").and_then(Value::as_str).unwrap_or("x.txt");
        let body = input
            .get("content")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let target = ctx.workspace_dir.join(rel);
        fs::write(&target, body)?;
        Ok(ToolOutputEnvelope::from_output(
            Some(0),
            1,
            format!("wrote {}", target.display()),
            String::new(),
        ))
    }
}

fn coordinator_for(
    provider: Arc<WindowedProvider>,
    tools: ToolRegistry,
    root: &Path,
) -> Result<(SwarmCoordinator, broadcast::Receiver<HarnessEvent>), Box<dyn std::error::Error>> {
    let policy = Arc::new(PolicyEngine::new(SandboxPolicy::workspace_default(
        root.to_path_buf(),
    ))?);
    let (event_tx, rx) = broadcast::channel(256);
    let coordinator = SwarmCoordinator::new(
        provider,
        Arc::new(tools),
        policy,
        Arc::new(ApprovalBroker::default()),
        event_tx,
        "mock",
    )
    .with_access_mode_provider(Arc::new(|| AccessMode::FullAccess));
    Ok((coordinator, rx))
}

fn explorer(objective: &str) -> SubAgentTask {
    SubAgentTask::new(
        AgentRole::Explorer,
        objective.to_owned(),
        AgentScope::ReadOnlySlice {
            allowed_paths: Vec::new(),
        },
    )
}

fn budget(max_steps_per_agent: usize) -> SwarmBudget {
    SwarmBudget {
        max_concurrency: 1,
        max_steps_per_agent,
        max_total_tokens: 1_000_000,
        timeout_ms: 10_000,
    }
}

#[tokio::test]
async fn provider_window_is_enforced_before_the_request_is_sent() -> TestResult {
    let dir = tempdir()?;
    let provider = Arc::new(WindowedProvider::new(Some(4_000), Vec::new()));
    let (coordinator, _rx) =
        coordinator_for(Arc::clone(&provider), ToolRegistry::new(), dir.path())?;

    let result = coordinator
        .run_subagent(
            &ThreadId::new_v4(),
            &TurnId::new_v4(),
            explorer(&"x".repeat(40_000)),
            String::new(),
            budget(2),
        )
        .await;

    assert!(matches!(
        result,
        Err(SwarmError::Harness(HarnessError::ContextWindowExceeded {
            window: 4_000,
            ..
        }))
    ));
    assert_eq!(provider.requests.lock().await.len(), 0);
    Ok(())
}

#[tokio::test]
async fn lead_thread_window_override_applies_to_subagents() -> TestResult {
    let dir = tempdir()?;
    let provider = Arc::new(WindowedProvider::new(Some(1_000_000), Vec::new()));
    let (coordinator, _rx) =
        coordinator_for(Arc::clone(&provider), ToolRegistry::new(), dir.path())?;
    let coordinator =
        coordinator.with_context_window_provider(Arc::new(|_: &ThreadId| Some(4_000_u64)));

    let result = coordinator
        .run_subagent(
            &ThreadId::new_v4(),
            &TurnId::new_v4(),
            explorer(&"x".repeat(40_000)),
            String::new(),
            budget(2),
        )
        .await;

    assert!(matches!(
        result,
        Err(SwarmError::Harness(HarnessError::ContextWindowExceeded {
            window: 4_000,
            ..
        }))
    ));
    assert_eq!(provider.requests.lock().await.len(), 0);
    Ok(())
}

#[tokio::test]
async fn window_the_server_does_not_report_is_not_enforced() -> TestResult {
    let dir = tempdir()?;
    let provider = Arc::new(WindowedProvider::new(None, Vec::new()));
    let (coordinator, _rx) =
        coordinator_for(Arc::clone(&provider), ToolRegistry::new(), dir.path())?;

    let result = coordinator
        .run_subagent(
            &ThreadId::new_v4(),
            &TurnId::new_v4(),
            explorer(&"x".repeat(40_000)),
            String::new(),
            budget(2),
        )
        .await?;

    assert!(result.succeeded);
    assert_eq!(provider.requests.lock().await.len(), 1);
    Ok(())
}

#[tokio::test]
async fn reply_that_fills_the_window_emits_an_overflow_warning() -> TestResult {
    let dir = tempdir()?;
    let provider = Arc::new(WindowedProvider::new(
        Some(8_000),
        vec![reply_with_usage("done", 7_900, 200)],
    ));
    let (coordinator, mut rx) = coordinator_for(provider, ToolRegistry::new(), dir.path())?;

    let result = coordinator
        .run_subagent(
            &ThreadId::new_v4(),
            &TurnId::new_v4(),
            explorer("Scan"),
            String::new(),
            budget(2),
        )
        .await?;

    assert!(result.succeeded);
    let mut notices = Vec::new();
    while let Ok(event) = rx.try_recv() {
        if let HarnessEvent::SwarmProgress {
            message: Some(message),
            ..
        } = event
        {
            notices.push(message);
        }
    }
    assert!(
        notices
            .iter()
            .any(|message| message.contains("dropped part of this sub-agent's context"))
    );
    Ok(())
}

#[tokio::test]
async fn long_subagent_history_is_compacted_to_the_window() -> TestResult {
    let dir = tempdir()?;
    let workspace = dir.path().to_path_buf();
    let content = "a".repeat(8_000);
    let mut turns = Vec::new();
    for i in 0..5 {
        turns.push(vec![
            StreamEvent::ToolCall(ToolCallRequest {
                id: format!("c{i}"),
                name: "write_file".to_owned(),
                arguments: json!({"path": format!("f{i}.txt"), "content": content}),
            }),
            StreamEvent::Finished {
                stop_reason: Some("tool_use".to_owned()),
            },
        ]);
    }
    turns.push(text_reply("all written"));
    let provider = Arc::new(WindowedProvider::new(Some(8_000), turns));
    let mut tools = ToolRegistry::new();
    tools.register(Arc::new(WriteFileStub));
    let (coordinator, _rx) = coordinator_for(Arc::clone(&provider), tools, &workspace)?;

    let task = SubAgentTask::new(
        AgentRole::Implementer,
        "Write five files".to_owned(),
        AgentScope::WorkspaceScoped {
            root: workspace.clone(),
        },
    );
    let result = coordinator
        .run_subagent(
            &ThreadId::new_v4(),
            &TurnId::new_v4(),
            task,
            String::new(),
            budget(12),
        )
        .await?;

    assert!(result.succeeded);
    let requests = provider.requests.lock().await;
    assert_eq!(requests.len(), 6);
    let last_len = requests.last().map_or(0, |request| request.messages.len());
    assert!(
        last_len < 11,
        "history was not compacted: last request kept {last_len} messages"
    );
    Ok(())
}
