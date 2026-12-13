use std::fs;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use agent_core::{
    ChatMessage, ContextCompactor, CoreError, JsonlSessionStore, MessageRole, MockProvider,
    SessionRecord, StreamEvent, Tool, ToolContext, ToolRegistry,
};
use agent_harness::{ApprovalBroker, HarnessConfig, HarnessRuntime, PolicyEngine, SandboxPolicy};
use agent_protocol::{
    ApprovalDecision, ApprovalId, ApprovalKind, ApprovalRequest, FrameStatus, HarnessEvent, ItemId,
    ThreadId, ThreadRecoveryState, ToolOutputEnvelope, TurnId,
};
use async_trait::async_trait;
use chrono::Utc;
use serde_json::{Value, json};
use tempfile::tempdir;

use crate::common::TestResult;

struct CountingShellTool {
    executions: Arc<AtomicUsize>,
}

#[async_trait]
impl Tool for CountingShellTool {
    fn name(&self) -> &'static str {
        "shell"
    }

    fn description(&self) -> &'static str {
        "Mutating shell tool stub"
    }

    fn input_schema(&self) -> Value {
        json!({"type": "object", "properties": {"command": {"type": "string"}}})
    }

    fn approval_kind(&self) -> Option<ApprovalKind> {
        Some(ApprovalKind::ShellCommand)
    }

    async fn execute(
        &self,
        _input: Value,
        _ctx: &ToolContext,
    ) -> Result<ToolOutputEnvelope, CoreError> {
        self.executions.fetch_add(1, Ordering::SeqCst);
        Ok(ToolOutputEnvelope::from_output(
            Some(0),
            1,
            "ran".to_owned(),
            String::new(),
        ))
    }
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn recovery_rehydrates_approvals_marks_in_flight_tools_and_resumes_mid_stream() -> TestResult
{
    let dir = tempdir()?;
    let workspace = dir.path().join("ws");
    let sessions_dir = dir.path().join("sessions");
    fs::create_dir_all(&workspace)?;

    let sessions = JsonlSessionStore::new(sessions_dir.clone());

    let approval_thread_id = ThreadId::new_v4();
    let approval_turn_id = TurnId::new_v4();
    let pending_approval_id = ApprovalId::new_v4();
    let now = Utc::now();
    sessions.create_thread(agent_protocol::ThreadSummary {
        thread_id: approval_thread_id.clone(),
        title: Some("Pending Approval Thread".to_owned()),
        workspace_dir: Some(workspace.to_string_lossy().into_owned()),
        created_at: now,
        updated_at: now,
        turn_count: 1,
    })?;
    sessions.append(
        &approval_thread_id,
        &SessionRecord::Event(HarnessEvent::TurnStarted {
            thread_id: approval_thread_id.clone(),
            turn_id: approval_turn_id.clone(),
            started_at: now,
        }),
    )?;
    sessions.append(
        &approval_thread_id,
        &SessionRecord::Event(HarnessEvent::ApprovalRequested {
            thread_id: approval_thread_id.clone(),
            turn_id: approval_turn_id.clone(),
            request: ApprovalRequest {
                id: pending_approval_id.clone(),
                kind: ApprovalKind::ShellCommand,
                summary: "Run cargo test".to_owned(),
                details: json!({"command": "cargo test"}),
                created_at: now,
            },
        }),
    )?;

    let tool_thread_id = ThreadId::new_v4();
    let tool_turn_id = TurnId::new_v4();
    let tool_item_id = ItemId::new("call-shell-1");
    sessions.create_thread(agent_protocol::ThreadSummary {
        thread_id: tool_thread_id.clone(),
        title: Some("Mid-Tool Thread".to_owned()),
        workspace_dir: Some(workspace.to_string_lossy().into_owned()),
        created_at: now,
        updated_at: now,
        turn_count: 1,
    })?;
    sessions.append(
        &tool_thread_id,
        &SessionRecord::Event(HarnessEvent::TurnStarted {
            thread_id: tool_thread_id.clone(),
            turn_id: tool_turn_id.clone(),
            started_at: now,
        }),
    )?;
    sessions.append(
        &tool_thread_id,
        &SessionRecord::Event(HarnessEvent::ToolCallStarted {
            thread_id: tool_thread_id.clone(),
            turn_id: tool_turn_id.clone(),
            item_id: tool_item_id.clone(),
            tool_name: "shell".to_owned(),
            arguments: json!({"command": "echo mutating"}),
        }),
    )?;

    let stream_thread_id = ThreadId::new_v4();
    let stream_turn_id = TurnId::new_v4();
    sessions.create_thread(agent_protocol::ThreadSummary {
        thread_id: stream_thread_id.clone(),
        title: Some("Mid-Stream Thread".to_owned()),
        workspace_dir: Some(workspace.to_string_lossy().into_owned()),
        created_at: now,
        updated_at: now,
        turn_count: 1,
    })?;
    sessions.append(
        &stream_thread_id,
        &SessionRecord::Event(HarnessEvent::TurnStarted {
            thread_id: stream_thread_id.clone(),
            turn_id: stream_turn_id.clone(),
            started_at: now,
        }),
    )?;
    sessions.append(
        &stream_thread_id,
        &SessionRecord::Message(ChatMessage::user("continue my thought")),
    )?;

    let tool_executions = Arc::new(AtomicUsize::new(0));
    let mut tools = ToolRegistry::new();
    tools.register(Arc::new(CountingShellTool {
        executions: Arc::clone(&tool_executions),
    }));

    let make_reply = || {
        vec![
            Ok(StreamEvent::TextDelta("Auto-resumed response".to_owned())),
            Ok(StreamEvent::Finished {
                stop_reason: Some("end_turn".to_owned()),
            }),
        ]
    };
    let provider = Arc::new(MockProvider::new(vec![make_reply(), make_reply()]));

    let policy = Arc::new(PolicyEngine::new(SandboxPolicy::workspace_default(
        workspace.clone(),
    ))?);
    let runtime = Arc::new(HarnessRuntime::new(
        provider,
        Arc::new(tools),
        policy,
        Arc::new(ApprovalBroker::new(Duration::from_secs(5))),
        JsonlSessionStore::new(sessions_dir),
        ContextCompactor::new(8_000, 8),
        HarnessConfig::new(workspace, "mock-model"),
    ));

    let summary = runtime.recover_sessions()?;

    assert_eq!(summary.rehydrated_approvals, 1);
    assert_eq!(summary.interrupted_tools, 1);
    assert_eq!(summary.auto_resumed_turns, 1);

    assert!(
        runtime
            .approvals()
            .pending_ids()
            .contains(&pending_approval_id)
    );
    assert!(runtime.resolve_approval(&pending_approval_id, ApprovalDecision::ApproveOnce));

    assert_eq!(tool_executions.load(Ordering::SeqCst), 0);
    let tool_summary = summary
        .threads
        .iter()
        .find(|t| t.thread_id == tool_thread_id)
        .ok_or("missing tool thread summary")?;
    assert_eq!(tool_summary.state, ThreadRecoveryState::Interrupted);
    assert_eq!(tool_summary.interrupted_tools.len(), 1);
    assert_eq!(
        tool_summary.interrupted_tools[0].status,
        FrameStatus::InterruptedByRestart
    );

    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    let mut stream_records = sessions.load(&stream_thread_id)?;
    while !stream_records.iter().any(|r| {
        matches!(
            r,
            SessionRecord::Message(m)
                if m.role == MessageRole::Assistant && m.content == "Auto-resumed response"
        )
    }) && tokio::time::Instant::now() < deadline
    {
        tokio::time::sleep(Duration::from_millis(20)).await;
        stream_records = sessions.load(&stream_thread_id)?;
    }
    let user_msg_count = stream_records
        .iter()
        .filter(|r| matches!(r, SessionRecord::Message(m) if m.role == MessageRole::User))
        .count();
    let assistant_replied = stream_records.iter().any(|r| {
        matches!(
            r,
            SessionRecord::Message(m)
                if m.role == MessageRole::Assistant && m.content == "Auto-resumed response"
        )
    });
    assert_eq!(
        user_msg_count, 1,
        "should not duplicate committed user message"
    );
    assert!(
        assistant_replied,
        "auto-resumed turn should commit assistant reply"
    );

    let remaining = sessions.scan_incomplete_turns()?;
    assert!(
        remaining
            .iter()
            .all(|scan| scan.thread_id != tool_thread_id && scan.thread_id != stream_thread_id)
    );

    Ok(())
}
