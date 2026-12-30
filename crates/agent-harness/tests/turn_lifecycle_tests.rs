#![forbid(unsafe_code)]

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use agent_core::{
    ChatMessage, ContextCompactor, CoreError, JsonlSessionStore, MessageRole, MockProvider,
    SessionRecord, StreamEvent, Tool, ToolCallRequest, ToolContext, ToolRegistry,
};
use agent_harness::{
    ApprovalBroker, HarnessConfig, HarnessError, HarnessRuntime, PolicyEngine, SandboxPolicy,
};
use agent_protocol::{
    ApprovalKind, GoalStartParams, HarnessEvent, ThreadCreateParams, ThreadId, ToolOutputEnvelope,
    TurnId,
};
use async_trait::async_trait;
use serde_json::{Value, json};
use tempfile::tempdir;
use tokio::sync::broadcast;

type TestResult = Result<(), Box<dyn std::error::Error>>;

struct SlowTool;

#[async_trait]
impl Tool for SlowTool {
    fn name(&self) -> &'static str {
        "slow_tool"
    }

    fn description(&self) -> &'static str {
        "Sleeps for a long time"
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
        tokio::time::sleep(Duration::from_mins(2)).await;
        Ok(ToolOutputEnvelope::from_output(
            Some(0),
            0,
            "slept".to_owned(),
            String::new(),
        ))
    }
}

struct GatedWriteTool;

#[async_trait]
impl Tool for GatedWriteTool {
    fn name(&self) -> &'static str {
        "write_file"
    }

    fn description(&self) -> &'static str {
        "Writes a file after approval"
    }

    fn input_schema(&self) -> Value {
        json!({ "type": "object", "properties": { "path": { "type": "string" } } })
    }

    fn approval_kind(&self) -> Option<ApprovalKind> {
        Some(ApprovalKind::FileWrite)
    }

    async fn execute(
        &self,
        _input: Value,
        ctx: &ToolContext,
    ) -> Result<ToolOutputEnvelope, CoreError> {
        std::fs::write(ctx.workspace_dir.join("written.txt"), "x")?;
        Ok(ToolOutputEnvelope::from_output(
            Some(0),
            0,
            "written".to_owned(),
            String::new(),
        ))
    }
}

fn tool_call(id: &str, name: &str, arguments: Value) -> Vec<Result<StreamEvent, CoreError>> {
    vec![Ok(StreamEvent::ToolCall(ToolCallRequest {
        id: id.to_owned(),
        name: name.to_owned(),
        arguments,
    }))]
}

fn text(reply: &str) -> Vec<Result<StreamEvent, CoreError>> {
    vec![Ok(StreamEvent::TextDelta(reply.to_owned()))]
}

fn assert_every_tool_call_answered(messages: &[ChatMessage]) {
    for (index, msg) in messages.iter().enumerate() {
        for call in &msg.tool_calls {
            assert!(
                messages[index + 1..].iter().any(|later| {
                    later.role == MessageRole::Tool
                        && later.tool_call_id.as_deref() == Some(call.id.as_str())
                }),
                "tool call `{}` has no tool result",
                call.id
            );
        }
    }
}

fn make_runtime(
    root: &Path,
    script: Vec<Vec<Result<StreamEvent, CoreError>>>,
) -> Result<Arc<HarnessRuntime>, Box<dyn std::error::Error>> {
    make_runtime_with(root, Arc::new(MockProvider::new(script)))
}

fn make_runtime_with(
    root: &Path,
    provider: Arc<MockProvider>,
) -> Result<Arc<HarnessRuntime>, Box<dyn std::error::Error>> {
    make_runtime_with_broker(root, provider, ApprovalBroker::default())
}

fn make_runtime_with_broker(
    root: &Path,
    provider: Arc<MockProvider>,
    broker: ApprovalBroker,
) -> Result<Arc<HarnessRuntime>, Box<dyn std::error::Error>> {
    let mut tools = ToolRegistry::new();
    tools.register(Arc::new(SlowTool));
    tools.register(Arc::new(GatedWriteTool));
    let policy = PolicyEngine::new(SandboxPolicy::workspace_default(root.to_path_buf()))?;
    Ok(Arc::new(HarnessRuntime::new(
        provider,
        Arc::new(tools),
        Arc::new(policy),
        Arc::new(broker),
        JsonlSessionStore::new(root.join("sessions")),
        ContextCompactor::new(64_000, 4),
        HarnessConfig::new(root.to_path_buf(), "mock-model"),
    )))
}

async fn wait_for_event<F>(
    rx: &mut broadcast::Receiver<HarnessEvent>,
    mut pred: F,
) -> Result<HarnessEvent, Box<dyn std::error::Error>>
where
    F: FnMut(&HarnessEvent) -> bool,
{
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        let ev = tokio::time::timeout(remaining, rx.recv()).await??;
        if pred(&ev) {
            return Ok(ev);
        }
    }
}

fn spawn_turn(
    rt: &Arc<HarnessRuntime>,
    thread_id: &ThreadId,
    turn_id: &TurnId,
    input: &str,
) -> tokio::task::JoinHandle<Result<String, HarnessError>> {
    let rt = Arc::clone(rt);
    let thread_id = thread_id.clone();
    let turn_id = turn_id.clone();
    let input = input.to_owned();
    tokio::spawn(async move { rt.run_turn(&thread_id, &turn_id, input, None).await })
}

#[tokio::test]
async fn cancel_interrupts_a_turn_waiting_on_approval() -> TestResult {
    let dir = tempdir()?;
    let rt = make_runtime(
        dir.path(),
        vec![tool_call(
            "call_w",
            "write_file",
            json!({ "path": "a.txt" }),
        )],
    )?;
    let thread = rt.create_thread(ThreadCreateParams::default())?;
    let mut events = rt.subscribe();
    let turn_id = TurnId::new_v4();
    let handle = spawn_turn(&rt, &thread.thread_id, &turn_id, "write");

    wait_for_event(&mut events, |ev| {
        matches!(ev, HarnessEvent::ApprovalRequested { .. })
    })
    .await?;
    assert_eq!(rt.approvals().pending_ids().len(), 1);
    assert!(rt.cancel_turn(&turn_id));

    let result = tokio::time::timeout(Duration::from_secs(5), handle).await??;
    assert!(matches!(result, Err(HarnessError::TurnCancelled { .. })));
    assert_eq!(rt.approvals().pending_ids().len(), 0);
    assert!(!rt.is_thread_running(&thread.thread_id));
    Ok(())
}

#[tokio::test]
async fn cancel_interrupts_a_running_tool() -> TestResult {
    let dir = tempdir()?;
    let provider = Arc::new(MockProvider::new(vec![
        tool_call("call_s", "slow_tool", json!({})),
        text("next turn ok"),
    ]));
    let rt = make_runtime_with(dir.path(), provider.clone())?;
    let thread = rt.create_thread(ThreadCreateParams::default())?;
    let mut events = rt.subscribe();
    let turn_id = TurnId::new_v4();
    let handle = spawn_turn(&rt, &thread.thread_id, &turn_id, "sleep");

    wait_for_event(&mut events, |ev| {
        matches!(ev, HarnessEvent::ToolCallStarted { .. })
    })
    .await?;
    assert!(rt.cancel_turn(&turn_id));

    let result = tokio::time::timeout(Duration::from_secs(5), handle).await??;
    assert!(matches!(result, Err(HarnessError::TurnCancelled { .. })));

    let reply = rt
        .run_turn(
            &thread.thread_id,
            &TurnId::new_v4(),
            "again".to_owned(),
            None,
        )
        .await?;
    assert_eq!(reply, "next turn ok");
    let requests = provider.recorded_requests().await;
    let last = requests.last().ok_or("no provider request")?;
    assert_every_tool_call_answered(&last.messages);
    Ok(())
}

#[tokio::test]
async fn goal_stop_lets_the_running_turn_finish_its_cleanup() -> TestResult {
    let dir = tempdir()?;
    let rt = make_runtime(
        dir.path(),
        vec![tool_call("call_s", "slow_tool", json!({}))],
    )?;
    let thread = rt.create_thread(ThreadCreateParams::default())?;
    let mut events = rt.subscribe();
    rt.start_goal(GoalStartParams {
        thread_id: thread.thread_id.clone(),
        goal: "sleep a while".to_owned(),
        model: None,
        compact_at_tokens: None,
        access_mode: None,
        max_iterations: Some(1),
        team_mode: None,
        context_window: None,
    })?;

    let started = wait_for_event(&mut events, |ev| {
        matches!(ev, HarnessEvent::ToolCallStarted { .. })
    })
    .await?;
    let HarnessEvent::ToolCallStarted { turn_id, .. } = started else {
        return Err("expected ToolCallStarted".into());
    };
    assert!(rt.has_active_goals());
    assert!(rt.stop_goal(&thread.thread_id));
    wait_for_event(&mut events, |ev| {
        matches!(ev, HarnessEvent::GoalStopped { .. })
    })
    .await?;

    assert!(!rt.has_active_goals());
    assert!(!rt.is_thread_running(&thread.thread_id));
    let (_, records) = rt.resume_thread(&thread.thread_id)?;
    assert!(records.iter().any(|rec| matches!(
        rec,
        SessionRecord::Event(HarnessEvent::TurnFailed { turn_id: t, .. }) if *t == turn_id
    )));
    Ok(())
}

#[tokio::test]
async fn approved_rehydrated_call_runs_before_the_turn_resumes() -> TestResult {
    let dir = tempdir()?;
    let first = make_runtime(
        dir.path(),
        vec![tool_call(
            "call_w",
            "write_file",
            json!({ "path": "a.txt" }),
        )],
    )?;
    let thread = first.create_thread(ThreadCreateParams::default())?;
    let mut events = first.subscribe();
    let handle = spawn_turn(&first, &thread.thread_id, &TurnId::new_v4(), "write");
    wait_for_event(&mut events, |ev| {
        matches!(ev, HarnessEvent::ApprovalRequested { .. })
    })
    .await?;
    handle.abort();
    let _ = handle.await;

    let provider = Arc::new(MockProvider::new(vec![text("resumed")]));
    let second = make_runtime_with(dir.path(), provider.clone())?;
    let mut events = second.subscribe();
    let summary = second.recover_incomplete_turns()?;
    assert_eq!(summary.rehydrated_approvals, 1);
    let pending = second.approvals().pending_ids();
    let approval_id = pending.first().ok_or("no rehydrated approval")?;
    assert!(second.resolve_approval(approval_id, agent_protocol::ApprovalDecision::ApproveOnce));

    wait_for_event(&mut events, |ev| {
        matches!(ev, HarnessEvent::TurnCompleted { .. })
    })
    .await?;
    assert!(dir.path().join("written.txt").exists());
    let requests = provider.recorded_requests().await;
    let last = requests.last().ok_or("no provider request")?;
    assert_every_tool_call_answered(&last.messages);
    Ok(())
}

#[tokio::test]
async fn new_turn_closes_tool_calls_left_open_by_an_interrupted_turn() -> TestResult {
    let dir = tempdir()?;
    let first = make_runtime(
        dir.path(),
        vec![tool_call(
            "call_w",
            "write_file",
            json!({ "path": "a.txt" }),
        )],
    )?;
    let thread = first.create_thread(ThreadCreateParams::default())?;
    let mut events = first.subscribe();
    let handle = spawn_turn(&first, &thread.thread_id, &TurnId::new_v4(), "write");
    wait_for_event(&mut events, |ev| {
        matches!(ev, HarnessEvent::ApprovalRequested { .. })
    })
    .await?;
    handle.abort();
    let _ = handle.await;

    let provider = Arc::new(MockProvider::new(vec![text("fresh")]));
    let second = make_runtime_with(dir.path(), provider.clone())?;
    let reply = second
        .run_turn(
            &thread.thread_id,
            &TurnId::new_v4(),
            "start over".to_owned(),
            None,
        )
        .await?;
    assert_eq!(reply, "fresh");
    assert!(!dir.path().join("written.txt").exists());
    let requests = provider.recorded_requests().await;
    let last = requests.last().ok_or("no provider request")?;
    assert_every_tool_call_answered(&last.messages);
    Ok(())
}

#[tokio::test]
async fn second_turn_on_a_busy_thread_is_rejected() -> TestResult {
    let dir = tempdir()?;
    let rt = make_runtime(
        dir.path(),
        vec![tool_call("call_s", "slow_tool", json!({}))],
    )?;
    let thread = rt.create_thread(ThreadCreateParams::default())?;
    let mut events = rt.subscribe();
    let first = TurnId::new_v4();
    let handle = spawn_turn(&rt, &thread.thread_id, &first, "sleep");
    wait_for_event(&mut events, |ev| {
        matches!(ev, HarnessEvent::ToolCallStarted { .. })
    })
    .await?;

    let second = rt
        .run_turn(
            &thread.thread_id,
            &TurnId::new_v4(),
            "again".to_owned(),
            None,
        )
        .await;
    assert!(matches!(second, Err(HarnessError::InvalidState(_))));

    let busy = agent_harness::dispatch_request(
        &rt,
        agent_protocol::JsonRpcRequest::new(
            agent_protocol::RequestId::new("t2"),
            agent_protocol::methods::names::TURN_START,
            Some(json!({ "thread_id": thread.thread_id, "input": "again" })),
        ),
    );
    assert!(busy.is_error());

    assert!(rt.cancel_turn(&first));
    let result = tokio::time::timeout(Duration::from_secs(5), handle).await??;
    assert!(matches!(result, Err(HarnessError::TurnCancelled { .. })));
    Ok(())
}

#[tokio::test]
async fn unanswered_rehydrated_approval_is_not_rehydrated_again() -> TestResult {
    let dir = tempdir()?;
    let first = make_runtime(
        dir.path(),
        vec![tool_call(
            "call_w",
            "write_file",
            json!({ "path": "a.txt" }),
        )],
    )?;
    let thread = first.create_thread(ThreadCreateParams::default())?;
    let mut events = first.subscribe();
    let handle = spawn_turn(&first, &thread.thread_id, &TurnId::new_v4(), "write");
    wait_for_event(&mut events, |ev| {
        matches!(ev, HarnessEvent::ApprovalRequested { .. })
    })
    .await?;
    handle.abort();
    let _ = handle.await;

    let second = make_runtime_with_broker(
        dir.path(),
        Arc::new(MockProvider::new(Vec::new())),
        ApprovalBroker::new(Duration::from_millis(50)),
    )?;
    let mut events = second.subscribe();
    assert_eq!(second.recover_incomplete_turns()?.rehydrated_approvals, 1);
    assert_eq!(second.approvals().pending_replay_events().len(), 1);
    wait_for_event(&mut events, |ev| {
        matches!(ev, HarnessEvent::TurnInterrupted { .. })
    })
    .await?;
    assert_eq!(second.approvals().pending_replay_events().len(), 0);

    let third = make_runtime(dir.path(), Vec::new())?;
    assert_eq!(third.recover_incomplete_turns()?.rehydrated_approvals, 0);
    Ok(())
}

#[tokio::test]
async fn back_to_back_turn_starts_reserve_the_thread() -> TestResult {
    let dir = tempdir()?;
    let rt = make_runtime(
        dir.path(),
        vec![tool_call("call_s", "slow_tool", json!({}))],
    )?;
    let thread = rt.create_thread(ThreadCreateParams::default())?;
    let start = |request: &str| {
        agent_harness::dispatch_request(
            &rt,
            agent_protocol::JsonRpcRequest::new(
                agent_protocol::RequestId::new(request),
                agent_protocol::methods::names::TURN_START,
                Some(json!({ "thread_id": thread.thread_id, "input": "go" })),
            ),
        )
    };

    assert!(!start("t1").is_error());
    assert!(start("t2").is_error());
    Ok(())
}

#[tokio::test]
async fn goal_waits_for_a_user_turn_instead_of_failing() -> TestResult {
    let dir = tempdir()?;
    let rt = make_runtime(
        dir.path(),
        vec![
            tool_call("call_s", "slow_tool", json!({})),
            tool_call("call_g", "slow_tool", json!({})),
        ],
    )?;
    let thread = rt.create_thread(ThreadCreateParams::default())?;
    let mut events = rt.subscribe();
    let user_turn = TurnId::new_v4();
    let handle = spawn_turn(&rt, &thread.thread_id, &user_turn, "sleep");
    wait_for_event(&mut events, |ev| {
        matches!(ev, HarnessEvent::ToolCallStarted { .. })
    })
    .await?;

    rt.start_goal(GoalStartParams {
        thread_id: thread.thread_id.clone(),
        goal: "sleep a while".to_owned(),
        model: None,
        compact_at_tokens: None,
        access_mode: None,
        max_iterations: Some(1),
        team_mode: None,
        context_window: None,
    })?;
    let early = tokio::time::timeout(
        Duration::from_millis(400),
        wait_for_event(&mut events, |ev| {
            matches!(ev, HarnessEvent::GoalStopped { .. })
        }),
    )
    .await;
    assert!(early.is_err(), "goal stopped while the thread was busy");

    assert!(rt.cancel_turn(&user_turn));
    let result = tokio::time::timeout(Duration::from_secs(5), handle).await??;
    assert!(matches!(result, Err(HarnessError::TurnCancelled { .. })));
    wait_for_event(
        &mut events,
        |ev| matches!(ev, HarnessEvent::TurnStarted { turn_id, .. } if *turn_id != user_turn),
    )
    .await?;
    assert!(rt.stop_goal(&thread.thread_id));
    wait_for_event(&mut events, |ev| {
        matches!(ev, HarnessEvent::GoalStopped { .. })
    })
    .await?;
    Ok(())
}
