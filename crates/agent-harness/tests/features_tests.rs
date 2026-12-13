#![forbid(unsafe_code)]

use std::fs;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use agent_core::{
    ChatMessage, CompletionRequest, ContextCompactor, CoreError, HierarchyStore, JsonlSessionStore,
    LlmProvider, MessageRole, MockProvider, ProviderEventStream, SessionRecord, StreamEvent,
    ThreadRecord, Tool, ToolContext, ToolRegistry,
};
use agent_harness::{
    ApprovalBroker, HarnessConfig, HarnessRuntime, PolicyEngine, SandboxPolicy, dispatch_request,
};
use agent_protocol::methods::names;
use agent_protocol::{
    ApprovalDecision, ApprovalId, ApprovalKind, ApprovalRequest, FrameStatus, HarnessEvent, ItemId,
    JsonRpcRequest, ProjectCreateParams, ProviderKind, RequestId, SessionCreateParams,
    ThreadCreateParams, ThreadForkParams, ThreadForkResult, ThreadId, ThreadInfo,
    ThreadRecoveryState, ThreadRole, ThreadSetModelParams, ThreadSetModelResult,
    ToolOutputEnvelope, TurnId,
};
use async_trait::async_trait;
use chrono::Utc;
use futures_util::stream;
use serde_json::{Value, json};
use tempfile::tempdir;
use tokio::sync::Notify;

type TestResult = Result<(), Box<dyn std::error::Error>>;

struct RecordingSlowProvider {
    recorded_models: Arc<Mutex<Vec<String>>>,
    recorded_systems: Arc<Mutex<Vec<Option<String>>>>,
    gate: Arc<Notify>,
    entered: Arc<Notify>,
    pause_first: Arc<AtomicUsize>,
    should_pause: bool,
}

#[async_trait]
impl LlmProvider for RecordingSlowProvider {
    fn provider_kind(&self) -> ProviderKind {
        ProviderKind::OpenAi
    }

    async fn stream_completion(
        &self,
        request: CompletionRequest,
    ) -> Result<ProviderEventStream, CoreError> {
        if let Ok(mut guard) = self.recorded_models.lock() {
            guard.push(request.model.clone());
        }
        if let Ok(mut guard) = self.recorded_systems.lock() {
            guard.push(request.system.clone());
        }
        let call_idx = self.pause_first.fetch_add(1, Ordering::SeqCst);
        if self.should_pause && call_idx == 0 {
            self.entered.notify_one();
            self.gate.notified().await;
        }
        let events: Vec<Result<StreamEvent, CoreError>> = vec![
            Ok(StreamEvent::TextDelta(format!(
                "reply-from-{}",
                request.model
            ))),
            Ok(StreamEvent::Finished {
                stop_reason: Some("end_turn".to_owned()),
            }),
        ];
        Ok(Box::pin(stream::iter(events)) as Pin<Box<dyn futures_util::Stream<Item = _> + Send>>)
    }
}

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
async fn thread_fork_copies_jsonl_byte_for_byte_and_records_parent_lineage() -> TestResult {
    let dir = tempdir()?;
    let workspace = dir.path().join("ws");
    let sessions_dir = dir.path().join("sessions");
    let projects_dir = dir.path().join("projects");
    fs::create_dir_all(&workspace)?;

    let provider = Arc::new(MockProvider::new(vec![]));
    let policy = Arc::new(PolicyEngine::new(SandboxPolicy::workspace_default(
        workspace.clone(),
    ))?);
    let sessions = JsonlSessionStore::new(sessions_dir);
    let runtime = Arc::new(
        HarnessRuntime::new(
            provider,
            Arc::new(ToolRegistry::new()),
            policy,
            Arc::new(ApprovalBroker::default()),
            sessions.clone(),
            ContextCompactor::new(8_000, 8),
            HarnessConfig::new(workspace.clone(), "model-base"),
        )
        .with_hierarchy_store(HierarchyStore::new(projects_dir)),
    );

    let hierarchy = runtime.hierarchy().ok_or("missing hierarchy")?;
    let project = hierarchy.create_project(ProjectCreateParams {
        name: "demo".to_owned(),
        workspace_root: workspace.to_string_lossy().into_owned(),
        rules_files: Vec::new(),
    })?;
    let session = hierarchy.create_session(SessionCreateParams {
        project_id: project.id.clone(),
        title: "main-session".to_owned(),
    })?;

    let parent_info = ThreadInfo::new(
        project.id.clone(),
        session.id.clone(),
        ThreadRole::Master,
        "Original Thread",
    );
    hierarchy.store().create_thread(&parent_info)?;

    let turn_1 = TurnId::new_v4();
    let turn_2 = TurnId::new_v4();

    hierarchy.store().append(
        &parent_info,
        &ThreadRecord::Event(HarnessEvent::TurnStarted {
            thread_id: parent_info.id.clone(),
            turn_id: turn_1.clone(),
            started_at: Utc::now(),
        }),
    )?;
    hierarchy.store().append(
        &parent_info,
        &ThreadRecord::Message(ChatMessage::user("first prompt")),
    )?;
    hierarchy.store().append(
        &parent_info,
        &ThreadRecord::Event(HarnessEvent::TurnCompleted {
            thread_id: parent_info.id.clone(),
            turn_id: turn_1.clone(),
            completed_at: Utc::now(),
        }),
    )?;
    let parent_prefix_bytes = fs::read(hierarchy.store().thread_path(&parent_info))?;

    hierarchy.store().append(
        &parent_info,
        &ThreadRecord::Event(HarnessEvent::TurnStarted {
            thread_id: parent_info.id.clone(),
            turn_id: turn_2.clone(),
            started_at: Utc::now(),
        }),
    )?;
    hierarchy.store().append(
        &parent_info,
        &ThreadRecord::Message(ChatMessage::user("second prompt after fork point")),
    )?;

    let req = JsonRpcRequest::typed(
        RequestId::new("1"),
        names::THREAD_FORK,
        &ThreadForkParams {
            thread_id: parent_info.id.clone(),
            fork_from_frame_id: Some(turn_1.as_str().to_owned()),
            title: Some("Branched Exploration".to_owned()),
        },
    )?;
    let resp = dispatch_request(&runtime, req);
    let result: ThreadForkResult = serde_json::from_value(resp.result.ok_or("missing result")?)?;

    assert_eq!(result.thread.project_id, project.id);
    assert_eq!(result.thread.session_id, session.id);
    assert_eq!(result.thread.parent_thread_id, Some(parent_info.id.clone()));
    assert_eq!(
        result.thread.fork_from_frame_id.as_deref(),
        Some(turn_1.as_str())
    );
    assert_eq!(result.thread.title, "Branched Exploration");
    assert_eq!(result.copied_frames, 4);

    let child_bytes = fs::read(hierarchy.store().thread_path(&result.thread))?;
    assert!(
        child_bytes.starts_with(&parent_prefix_bytes),
        "child JSONL must copy parent frames byte-for-byte up through fork point"
    );
    let child_text = String::from_utf8(child_bytes)?;
    assert!(child_text.contains("first prompt"));
    assert!(!child_text.contains("second prompt after fork point"));

    Ok(())
}

#[tokio::test]
async fn mid_turn_model_switch_defers_until_next_turn_without_cancelling_stream() -> TestResult {
    let dir = tempdir()?;
    let workspace = dir.path().join("ws");
    let sessions_dir = dir.path().join("sessions");
    fs::create_dir_all(&workspace)?;

    let recorded_models = Arc::new(Mutex::new(Vec::new()));
    let gate = Arc::new(Notify::new());
    let entered = Arc::new(Notify::new());
    let provider = Arc::new(RecordingSlowProvider {
        recorded_models: Arc::clone(&recorded_models),
        recorded_systems: Arc::new(Mutex::new(Vec::new())),
        gate: Arc::clone(&gate),
        entered: Arc::clone(&entered),
        pause_first: Arc::new(AtomicUsize::new(0)),
        should_pause: true,
    });

    let policy = Arc::new(PolicyEngine::new(SandboxPolicy::workspace_default(
        workspace.clone(),
    ))?);
    let runtime = Arc::new(HarnessRuntime::new(
        provider,
        Arc::new(ToolRegistry::new()),
        policy,
        Arc::new(ApprovalBroker::default()),
        JsonlSessionStore::new(sessions_dir),
        ContextCompactor::new(8_000, 8),
        HarnessConfig::new(workspace, "model-default"),
    ));

    let thread = runtime.create_thread(ThreadCreateParams {
        title: Some("Model Switch Test".to_owned()),
        workspace_dir: None,
        model: None,
        session_id: None,
    })?;

    let idle_req = JsonRpcRequest::typed(
        RequestId::new("1"),
        names::THREAD_SET_MODEL,
        &ThreadSetModelParams {
            thread_id: thread.thread_id.clone(),
            model: "model-alpha".to_owned(),
        },
    )?;
    let idle_resp = dispatch_request(&runtime, idle_req);
    let idle_payload: ThreadSetModelResult =
        serde_json::from_value(idle_resp.result.ok_or("missing idle result")?)?;
    assert!(idle_payload.applied_immediately);
    assert_eq!(idle_payload.active_model.as_deref(), Some("model-alpha"));
    assert_eq!(idle_payload.pending_model, None);

    let rt_turn1 = Arc::clone(&runtime);
    let tid1 = thread.thread_id.clone();
    let turn1_handle = tokio::spawn(async move {
        rt_turn1
            .run_turn(&tid1, &TurnId::new_v4(), "turn one".to_owned(), None)
            .await
    });

    entered.notified().await;

    let mid_req = JsonRpcRequest::typed(
        RequestId::new("2"),
        names::THREAD_SET_MODEL,
        &ThreadSetModelParams {
            thread_id: thread.thread_id.clone(),
            model: "model-beta".to_owned(),
        },
    )?;
    let mid_resp = dispatch_request(&runtime, mid_req);
    let mid_payload: ThreadSetModelResult =
        serde_json::from_value(mid_resp.result.ok_or("missing mid-turn result")?)?;
    assert!(!mid_payload.applied_immediately);
    assert_eq!(mid_payload.active_model.as_deref(), Some("model-alpha"));
    assert_eq!(mid_payload.pending_model.as_deref(), Some("model-beta"));

    gate.notify_one();
    let turn1_reply = turn1_handle.await??;
    assert_eq!(turn1_reply, "reply-from-model-alpha");

    let turn2_reply = runtime
        .run_turn(
            &thread.thread_id,
            &TurnId::new_v4(),
            "turn two".to_owned(),
            None,
        )
        .await?;
    assert_eq!(turn2_reply, "reply-from-model-beta");

    let state = runtime.thread_model_state(&thread.thread_id);
    assert_eq!(state.active_model.as_deref(), Some("model-beta"));
    assert_eq!(state.pending_model, None);

    let models_used = recorded_models.lock().map_err(|_| "lock poisoned")?.clone();
    assert_eq!(models_used, vec!["model-alpha", "model-beta"]);

    Ok(())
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
