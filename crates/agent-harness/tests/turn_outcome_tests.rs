#![forbid(unsafe_code)]

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use agent_core::{
    ChatMessage, CompletionRequest, ContextCompactor, CoreError, JsonlSessionStore, LlmProvider,
    MessageRole, MockProvider, ProviderEventStream, SessionRecord, StreamEvent, TokenUsage,
    ToolCallRequest, ToolRegistry,
};
use agent_harness::{
    ApprovalBroker, HarnessConfig, HarnessError, HarnessRuntime, PolicyEngine, SandboxPolicy,
};
use agent_protocol::methods::names;
use agent_protocol::{
    HarnessEvent, JsonRpcRequest, ProviderKind, RequestId, ThreadCreateParams, ThreadId, TurnId,
};
use async_trait::async_trait;
use serde_json::{Value, json};
use tempfile::tempdir;

type TestResult = Result<(), Box<dyn std::error::Error>>;
type Script = Vec<Result<StreamEvent, CoreError>>;

struct WindowedProvider {
    inner: MockProvider,
    window: u64,
}

#[async_trait]
impl LlmProvider for WindowedProvider {
    fn provider_kind(&self) -> ProviderKind {
        self.inner.provider_kind()
    }

    async fn stream_completion(
        &self,
        request: CompletionRequest,
    ) -> Result<ProviderEventStream, CoreError> {
        self.inner.stream_completion(request).await
    }

    async fn context_window(&self, _model: &str) -> Option<u64> {
        Some(self.window)
    }
}

fn runtime(
    root: &Path,
    provider: Arc<dyn LlmProvider>,
) -> Result<Arc<HarnessRuntime>, Box<dyn std::error::Error>> {
    let policy = PolicyEngine::new(SandboxPolicy::workspace_default(root.to_path_buf()))?;
    Ok(Arc::new(HarnessRuntime::new(
        provider,
        Arc::new(ToolRegistry::new()),
        Arc::new(policy),
        Arc::new(ApprovalBroker::default()),
        JsonlSessionStore::new(root.join("sessions")),
        ContextCompactor::new(64_000, 12),
        HarnessConfig::new(root.to_path_buf(), "mock-model"),
    )))
}

fn scripted(mock: &MockProvider, window: u64) -> Arc<WindowedProvider> {
    Arc::new(WindowedProvider {
        inner: mock.clone(),
        window,
    })
}

fn reply(text: &str) -> Script {
    vec![Ok(StreamEvent::TextDelta(text.to_owned()))]
}

fn finished(reason: &str) -> StreamEvent {
    StreamEvent::Finished {
        stop_reason: Some(reason.to_owned()),
    }
}

async fn run(
    rt: &HarnessRuntime,
    thread_id: &ThreadId,
    input: String,
) -> Result<String, HarnessError> {
    rt.run_turn(thread_id, &TurnId::new_v4(), input, None).await
}

fn journal(root: &Path, thread_id: &ThreadId) -> Result<Vec<SessionRecord>, CoreError> {
    JsonlSessionStore::new(root.join("sessions")).load(thread_id)
}

fn messages_with(records: &[SessionRecord], role: MessageRole) -> Vec<&ChatMessage> {
    records
        .iter()
        .filter_map(|record| match record {
            SessionRecord::Message(message) if message.role == role => Some(message),
            _ => None,
        })
        .collect()
}

fn assert_turn_failed(records: &[SessionRecord]) {
    assert!(
        records
            .iter()
            .any(|r| matches!(r, SessionRecord::Event(HarnessEvent::TurnFailed { .. })))
    );
    assert!(
        !records
            .iter()
            .any(|r| matches!(r, SessionRecord::Event(HarnessEvent::TurnCompleted { .. })))
    );
}

#[tokio::test]
async fn cut_off_turn_fails_keeps_its_text_and_runs_no_tools() -> TestResult {
    let dir = tempdir()?;
    let mock = MockProvider::new(vec![vec![
        Ok(StreamEvent::TextDelta("partial".to_owned())),
        Ok(StreamEvent::ToolCall(ToolCallRequest {
            id: "call_1".to_owned(),
            name: "write_file".to_owned(),
            arguments: json!({}),
        })),
        Ok(finished("length")),
        Ok(StreamEvent::Finished { stop_reason: None }),
    ]]);
    let rt = runtime(dir.path(), Arc::new(mock.clone()))?;
    let thread = rt.create_thread(ThreadCreateParams::default())?;

    let result = run(&rt, &thread.thread_id, "go".to_owned()).await;

    assert!(matches!(
        &result,
        Err(HarnessError::ResponseTruncated { stop_reason, .. }) if stop_reason == "length"
    ));
    let records = journal(dir.path(), &thread.thread_id)?;
    let assistant = messages_with(&records, MessageRole::Assistant);
    assert_eq!(assistant.len(), 1);
    assert_eq!(assistant[0].content, "partial");
    assert_eq!(assistant[0].tool_calls.len(), 0);
    assert_eq!(messages_with(&records, MessageRole::Tool).len(), 0);
    assert_turn_failed(&records);
    assert_eq!(mock.recorded_requests().await.len(), 1);
    Ok(())
}

#[tokio::test]
async fn empty_reply_fails_the_turn() -> TestResult {
    let dir = tempdir()?;
    let mock = MockProvider::new(vec![vec![
        Ok(StreamEvent::TextDelta(" \n".to_owned())),
        Ok(finished("stop")),
    ]]);
    let rt = runtime(dir.path(), Arc::new(mock))?;
    let thread = rt.create_thread(ThreadCreateParams::default())?;

    let result = run(&rt, &thread.thread_id, "go".to_owned()).await;

    assert!(matches!(result, Err(HarnessError::EmptyResponse)));
    let records = journal(dir.path(), &thread.thread_id)?;
    assert_eq!(messages_with(&records, MessageRole::Assistant).len(), 0);
    assert_turn_failed(&records);
    Ok(())
}

#[tokio::test]
async fn stream_error_keeps_the_partial_reply() -> TestResult {
    let dir = tempdir()?;
    let mock = MockProvider::new(vec![vec![
        Ok(StreamEvent::TextDelta("half".to_owned())),
        Err(CoreError::StreamParse("connection reset".to_owned())),
    ]]);
    let rt = runtime(dir.path(), Arc::new(mock))?;
    let thread = rt.create_thread(ThreadCreateParams::default())?;

    let result = run(&rt, &thread.thread_id, "go".to_owned()).await;

    assert!(matches!(
        result,
        Err(HarnessError::Core(CoreError::StreamParse(_)))
    ));
    let records = journal(dir.path(), &thread.thread_id)?;
    let assistant = messages_with(&records, MessageRole::Assistant);
    assert_eq!(assistant.len(), 1);
    assert_eq!(assistant[0].content, "half");
    assert_turn_failed(&records);
    Ok(())
}

#[tokio::test]
async fn history_is_compacted_to_the_server_window() -> TestResult {
    let dir = tempdir()?;
    let mut script = reply("done");
    script.push(Ok(StreamEvent::Usage(TokenUsage {
        input_tokens: 16_000,
        ..TokenUsage::default()
    })));
    let mock = MockProvider::new(vec![script]);
    let rt = runtime(dir.path(), scripted(&mock, 16_000))?;
    let thread = rt.create_thread(ThreadCreateParams::default())?;
    let store = JsonlSessionStore::new(dir.path().join("sessions"));
    for index in 0..8 {
        let content = "x".repeat(12_000);
        let message = if index % 2 == 0 {
            ChatMessage::user(content)
        } else {
            ChatMessage::assistant(content)
        };
        store.append(&thread.thread_id, &SessionRecord::Message(message))?;
    }
    let mut events = rt.subscribe();

    assert_eq!(
        run(&rt, &thread.thread_id, "next".to_owned()).await?,
        "done"
    );

    let requests = mock.recorded_requests().await;
    let request = requests.first().ok_or("no provider request")?;
    let sent =
        ContextCompactor::estimate_total_tokens(request.system.as_deref(), &request.messages);
    assert!(sent <= 16_000, "sent about {sent} tokens");
    assert_eq!(
        request.messages.last().map(|m| m.content.as_str()),
        Some("next")
    );
    let mut reported = None;
    while let Ok(event) = events.try_recv() {
        if let HarnessEvent::UsageUpdated {
            context_window,
            context_overflowed,
            ..
        } = event
        {
            reported = Some((context_window, context_overflowed));
        }
    }
    assert_eq!(reported, Some((Some(16_000), true)));
    Ok(())
}

fn tool_step(id: &str, arguments: Value) -> Script {
    vec![Ok(StreamEvent::ToolCall(ToolCallRequest {
        id: id.to_owned(),
        name: "read_file".to_owned(),
        arguments,
    }))]
}

#[tokio::test]
async fn tool_step_keeps_a_long_prompt_that_still_fits() -> TestResult {
    let dir = tempdir()?;
    let mock = MockProvider::new(vec![tool_step("call_1", json!({})), reply("done")]);
    let rt = runtime(dir.path(), scripted(&mock, 40_000))?;
    let thread = rt.create_thread(ThreadCreateParams::default())?;
    let prompt = "x".repeat(136_000);

    assert_eq!(run(&rt, &thread.thread_id, prompt.clone()).await?, "done");

    let requests = mock.recorded_requests().await;
    let second = requests.get(1).ok_or("no second request")?;
    assert_eq!(second.messages.len(), 3);
    assert_eq!(second.messages[0].content, prompt);
    Ok(())
}

#[tokio::test]
async fn over_window_turn_drops_old_steps_but_not_its_prompt() -> TestResult {
    let dir = tempdir()?;
    let big = json!({ "note": "y".repeat(48_000) });
    let mock = MockProvider::new(vec![
        tool_step("call_1", big.clone()),
        tool_step("call_2", big),
        reply("done"),
    ]);
    let rt = runtime(dir.path(), scripted(&mock, 40_000))?;
    let thread = rt.create_thread(ThreadCreateParams::default())?;
    let prompt = "x".repeat(80_000);

    assert_eq!(run(&rt, &thread.thread_id, prompt.clone()).await?, "done");

    let requests = mock.recorded_requests().await;
    let third = requests.get(2).ok_or("no third request")?;
    assert!(third.messages.iter().any(|m| m.content == prompt));
    let calls: Vec<&str> = third
        .messages
        .iter()
        .flat_map(|m| m.tool_calls.iter().map(|call| call.id.as_str()))
        .collect();
    assert_eq!(calls, ["call_2"]);
    Ok(())
}

#[tokio::test]
async fn nearly_full_turn_keeps_room_for_the_reply() -> TestResult {
    let dir = tempdir()?;
    let big = json!({ "note": "y".repeat(34_000) });
    let mock = MockProvider::new(vec![
        tool_step("call_1", big.clone()),
        tool_step("call_2", big),
        reply("done"),
    ]);
    let rt = runtime(dir.path(), scripted(&mock, 40_000))?;
    let thread = rt.create_thread(ThreadCreateParams::default())?;
    let prompt = "x".repeat(80_000);

    assert_eq!(run(&rt, &thread.thread_id, prompt.clone()).await?, "done");

    let requests = mock.recorded_requests().await;
    let third = requests.get(2).ok_or("no third request")?;
    let sent = ContextCompactor::estimate_total_tokens(third.system.as_deref(), &third.messages);
    assert!(sent <= 36_000, "sent about {sent} tokens");
    assert!(third.messages.iter().any(|m| m.content == prompt));
    Ok(())
}

#[tokio::test]
async fn older_turns_summary_gives_way_to_the_prompt() -> TestResult {
    for (prompt_len, summaries, limit) in [(140_000, 1, 36_000), (157_000, 0, 40_000)] {
        let dir = tempdir()?;
        let mock = MockProvider::new(vec![reply("done")]);
        let rt = runtime(dir.path(), scripted(&mock, 40_000))?;
        let thread = rt.create_thread(ThreadCreateParams::default())?;
        let store = JsonlSessionStore::new(dir.path().join("sessions"));
        for _ in 0..40 {
            let message = ChatMessage::user("y".repeat(200));
            store.append(&thread.thread_id, &SessionRecord::Message(message))?;
        }
        let prompt = "x".repeat(prompt_len);

        assert_eq!(run(&rt, &thread.thread_id, prompt.clone()).await?, "done");

        let requests = mock.recorded_requests().await;
        let request = requests.first().ok_or("no provider request")?;
        let sent =
            ContextCompactor::estimate_total_tokens(request.system.as_deref(), &request.messages);
        assert!(sent <= limit, "sent about {sent} tokens");
        let system_messages = request
            .messages
            .iter()
            .filter(|m| m.role == MessageRole::System)
            .count();
        assert_eq!(system_messages, summaries);
        assert_eq!(
            request.messages.last().map(|m| m.content.as_str()),
            Some(prompt.as_str())
        );
    }
    Ok(())
}

#[tokio::test]
async fn oversized_request_is_never_sent() -> TestResult {
    let dir = tempdir()?;
    let mock = MockProvider::new(vec![reply("unused")]);
    let rt = runtime(dir.path(), scripted(&mock, 100))?;
    let thread = rt.create_thread(ThreadCreateParams::default())?;

    let result = run(&rt, &thread.thread_id, "x".repeat(4_000)).await;

    assert!(matches!(
        result,
        Err(HarnessError::ContextWindowExceeded { window: 100, .. })
    ));
    assert_eq!(mock.recorded_requests().await.len(), 0);
    assert_turn_failed(&journal(dir.path(), &thread.thread_id)?);
    Ok(())
}

#[tokio::test]
async fn thread_window_overrides_the_server_until_cleared() -> TestResult {
    let dir = tempdir()?;
    let mock = MockProvider::new(vec![reply("ok")]);
    let rt = runtime(dir.path(), scripted(&mock, 100))?;
    let thread = rt.create_thread(ThreadCreateParams::default())?;

    rt.set_thread_context_window(&thread.thread_id, Some(100_000));
    assert_eq!(run(&rt, &thread.thread_id, "x".repeat(4_000)).await?, "ok");

    rt.set_thread_context_window(&thread.thread_id, Some(0));
    let result = run(&rt, &thread.thread_id, "x".repeat(4_000)).await;

    assert!(matches!(
        result,
        Err(HarnessError::ContextWindowExceeded { window: 100, .. })
    ));
    Ok(())
}

#[tokio::test]
async fn rpc_context_window_reaches_turns_and_goals() -> TestResult {
    let dir = tempdir()?;
    let mock = MockProvider::new(vec![reply("unused")]);
    let rt = runtime(dir.path(), Arc::new(mock))?;
    let long = "x".repeat(4_000);

    for (method, text_field) in [(names::TURN_START, "input"), (names::GOAL_START, "goal")] {
        let thread = rt.create_thread(ThreadCreateParams::default())?;
        let mut events = rt.subscribe();
        let mut params = json!({ "thread_id": thread.thread_id, "context_window": 100 });
        params[text_field] = Value::String(long.clone());
        let response = agent_harness::dispatch_request(
            &rt,
            JsonRpcRequest::new(RequestId::new(method), method, Some(params)),
        );
        assert!(!response.is_error());

        let error = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                match events.recv().await {
                    Ok(HarnessEvent::TurnFailed { error, .. }) => return Some(error),
                    Ok(HarnessEvent::TurnCompleted { .. }) | Err(_) => return None,
                    Ok(_) => {}
                }
            }
        })
        .await?
        .ok_or("turn did not fail")?;
        assert!(error.contains("context window is 100"), "{error}");
    }
    Ok(())
}

#[tokio::test]
async fn cut_off_prompt_enhancement_keeps_the_draft() -> TestResult {
    let dir = tempdir()?;
    let mut script = reply("half a prom");
    script.push(Ok(finished("length")));
    let rt = runtime(dir.path(), Arc::new(MockProvider::new(vec![script])))?;

    assert_eq!(rt.enhance_prompt("draft", None).await?, "draft");
    Ok(())
}
