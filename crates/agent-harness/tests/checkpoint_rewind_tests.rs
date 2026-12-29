#![forbid(unsafe_code)]

use std::fs;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use agent_core::{
    ChatMessage, CompletionRequest, ContextCompactor, CoreError, JsonlSessionStore, LlmProvider,
    ProviderEventStream, SessionRecord, StreamEvent, Tool, ToolCallRequest, ToolContext,
    ToolRegistry,
};
use agent_harness::{
    ApprovalBroker, HarnessConfig, HarnessRuntime, PolicyEngine, SandboxPolicy, WsServer,
    dispatch_request,
};
use agent_protocol::methods::names;
use agent_protocol::{
    ApprovalDecision, ApprovalKind, HarnessEvent, JsonRpcRequest, ProviderKind, RequestId,
    ThreadCreateParams, ThreadRewindParams, ThreadRewindResult, ToolOutputEnvelope, TurnId,
    error_codes,
};
use async_trait::async_trait;
use chrono::Utc;
use futures_util::stream;
use serde_json::{Value, json};
use tempfile::tempdir;

type TestResult = Result<(), Box<dyn std::error::Error>>;

struct WriteFileTool;

#[async_trait]
impl Tool for WriteFileTool {
    fn name(&self) -> &'static str {
        "write_file"
    }

    fn description(&self) -> &'static str {
        "Writes content to a file inside the workspace"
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
        arguments: Value,
        ctx: &ToolContext,
    ) -> Result<ToolOutputEnvelope, CoreError> {
        let rel = arguments
            .get("path")
            .and_then(Value::as_str)
            .ok_or_else(|| CoreError::InvalidConfig("missing path".to_owned()))?;
        let content = arguments
            .get("content")
            .and_then(Value::as_str)
            .ok_or_else(|| CoreError::InvalidConfig("missing content".to_owned()))?;
        let target = ctx.workspace_dir.join(rel);
        fs::write(&target, content)?;
        Ok(ToolOutputEnvelope::from_output(
            Some(0),
            1,
            format!("wrote {rel}"),
            String::new(),
        ))
    }
}

struct MutatingToolProvider {
    calls: AtomicUsize,
}

#[async_trait]
impl LlmProvider for MutatingToolProvider {
    fn provider_kind(&self) -> ProviderKind {
        ProviderKind::OpenAi
    }

    async fn stream_completion(
        &self,
        _request: CompletionRequest,
    ) -> Result<ProviderEventStream, CoreError> {
        let step = self.calls.fetch_add(1, Ordering::SeqCst);
        let events: Vec<Result<StreamEvent, CoreError>> = if step == 0 {
            vec![
                Ok(StreamEvent::ToolCall(ToolCallRequest {
                    id: "call-write-1".to_owned(),
                    name: "write_file".to_owned(),
                    arguments: json!({ "path": "hello.txt", "content": "mutated-v2" }),
                })),
                Ok(StreamEvent::Finished {
                    stop_reason: Some("tool_use".to_owned()),
                }),
            ]
        } else {
            vec![
                Ok(StreamEvent::TextDelta("updated hello.txt".to_owned())),
                Ok(StreamEvent::Finished {
                    stop_reason: Some("end_turn".to_owned()),
                }),
            ]
        };
        Ok(Box::pin(stream::iter(events)) as Pin<Box<dyn futures_util::Stream<Item = _> + Send>>)
    }
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn checkpoint_captured_before_mutating_turn_and_rewind_enforces_dirty_conflict() -> TestResult
{
    let dir = tempdir()?;
    let ws = dir.path().join("workspace");
    fs::create_dir_all(&ws)?;
    fs::write(ws.join("hello.txt"), "initial-v1")?;

    let mut tools = ToolRegistry::new();
    tools.register(Arc::new(WriteFileTool));

    let provider = Arc::new(MutatingToolProvider {
        calls: AtomicUsize::new(0),
    });
    let policy = Arc::new(PolicyEngine::new(SandboxPolicy::workspace_default(
        ws.clone(),
    ))?);
    let approvals = Arc::new(ApprovalBroker::new(Duration::from_secs(5)));
    let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
    let runtime = Arc::new(HarnessRuntime::new(
        provider,
        Arc::new(tools),
        policy,
        approvals,
        sessions.clone(),
        ContextCompactor::new(8_192, 6),
        HarnessConfig::new(ws.clone(), "gpt-4o"),
    ));

    let mut events = runtime.subscribe();
    let mut approval_events = runtime.subscribe();
    let rt_approver = Arc::clone(&runtime);
    let approver = tokio::spawn(async move {
        while let Ok(ev) = approval_events.recv().await {
            if let HarnessEvent::ApprovalRequested { request, .. } = ev {
                let _ = rt_approver.resolve_approval(&request.id, ApprovalDecision::ApproveOnce);
            }
        }
    });

    let thread = runtime.create_thread(ThreadCreateParams {
        title: Some("rewind-test".to_owned()),
        workspace_dir: Some(ws.to_string_lossy().into_owned()),
        model: None,
        session_id: None,
    })?;

    let turn_id = TurnId::new_v4();
    let reply = runtime
        .run_turn(
            &thread.thread_id,
            &turn_id,
            "edit hello.txt".to_owned(),
            None,
        )
        .await?;
    approver.abort();
    assert_eq!(reply, "updated hello.txt");
    assert_eq!(fs::read_to_string(ws.join("hello.txt"))?, "mutated-v2");

    let checkpoints = runtime.list_checkpoints(&thread.thread_id)?;
    let pre_turn_frame = checkpoints
        .first()
        .ok_or("expected at least one checkpoint")?
        .frame_id;
    assert_eq!(pre_turn_frame, 0);

    let frames_before_rewind = sessions.load(&thread.thread_id)?.len();
    assert!(frames_before_rewind > 1);

    fs::write(ws.join("untracked_conflict.txt"), "local unsaved work")?;

    let conflict_req = JsonRpcRequest::typed(
        RequestId::new("1"),
        names::THREAD_REWIND,
        &ThreadRewindParams {
            thread_id: thread.thread_id.clone(),
            frame_id: pre_turn_frame,
            force: false,
        },
    )?;
    let conflict_resp = dispatch_request(&runtime, conflict_req);
    assert!(conflict_resp.is_error());
    let rpc_err = conflict_resp
        .error
        .ok_or("expected dirty_workspace_conflict error")?;
    assert_eq!(rpc_err.code, error_codes::DIRTY_WORKSPACE_CONFLICT);
    assert_eq!(
        rpc_err
            .data
            .as_ref()
            .and_then(|d| d.get("code"))
            .and_then(Value::as_str),
        Some("dirty_workspace_conflict")
    );
    assert_eq!(fs::read_to_string(ws.join("hello.txt"))?, "mutated-v2");
    assert_eq!(
        sessions.load(&thread.thread_id)?.len(),
        frames_before_rewind
    );

    let force_req = JsonRpcRequest::typed(
        RequestId::new("2"),
        names::THREAD_REWIND,
        &ThreadRewindParams {
            thread_id: thread.thread_id.clone(),
            frame_id: pre_turn_frame,
            force: true,
        },
    )?;
    let force_resp = dispatch_request(&runtime, force_req);
    assert!(
        !force_resp.is_error(),
        "expected rewind success: {force_resp:?}"
    );
    let rewind_result: ThreadRewindResult =
        serde_json::from_value(force_resp.result.ok_or("missing rewind result")?)?;
    assert_eq!(rewind_result.thread_id, thread.thread_id);
    assert_eq!(rewind_result.frame_id, pre_turn_frame);
    assert_eq!(
        rewind_result.truncated_frames,
        frames_before_rewind.saturating_sub(1)
    );
    assert!(rewind_result.restored_files >= 1);

    assert_eq!(fs::read_to_string(ws.join("hello.txt"))?, "initial-v1");
    assert!(!ws.join("untracked_conflict.txt").exists());
    assert_eq!(sessions.load(&thread.thread_id)?.len(), 1);

    let mut saw_rewound = false;
    while let Ok(ev) = events.try_recv() {
        if let HarnessEvent::ThreadRewound {
            thread_id,
            frame_id,
            truncated_frames,
            ..
        } = ev
            && thread_id == thread.thread_id
            && frame_id == pre_turn_frame
            && truncated_frames == rewind_result.truncated_frames
        {
            saw_rewound = true;
        }
    }
    assert!(saw_rewound, "expected HarnessEvent::ThreadRewound");
    Ok(())
}

#[tokio::test]
async fn ws_server_boot_marks_incomplete_turns_interrupted_without_calling_the_model() -> TestResult
{
    let dir = tempdir()?;
    let ws = dir.path().join("workspace");
    fs::create_dir_all(&ws)?;

    let sessions = JsonlSessionStore::new(dir.path().join("sessions"));
    let provider = Arc::new(agent_core::MockProvider::new(vec![vec![
        Ok(StreamEvent::TextDelta("auto-resumed-ok".to_owned())),
        Ok(StreamEvent::Finished {
            stop_reason: Some("end_turn".to_owned()),
        }),
    ]]));
    let runtime = Arc::new(HarnessRuntime::new(
        provider,
        Arc::new(ToolRegistry::new()),
        Arc::new(PolicyEngine::new(SandboxPolicy::workspace_default(
            ws.clone(),
        ))?),
        Arc::new(ApprovalBroker::new(Duration::from_secs(5))),
        sessions.clone(),
        ContextCompactor::new(8_192, 6),
        HarnessConfig::new(ws.clone(), "mock-model"),
    ));

    let thread = runtime.create_thread(ThreadCreateParams {
        title: Some("startup-recovery".to_owned()),
        workspace_dir: Some(ws.to_string_lossy().into_owned()),
        model: None,
        session_id: None,
    })?;
    let crashed_turn = TurnId::new_v4();
    sessions.append(
        &thread.thread_id,
        &SessionRecord::Event(HarnessEvent::TurnStarted {
            thread_id: thread.thread_id.clone(),
            turn_id: crashed_turn,
            started_at: Utc::now(),
        }),
    )?;
    sessions.append(
        &thread.thread_id,
        &SessionRecord::Message(ChatMessage::user("finish this after restart")),
    )?;

    let mut events = runtime.subscribe();
    let (_addr, _token, handle) = WsServer::bind("127.0.0.1:0", Arc::clone(&runtime)).await?;

    let mut saw_recovered = false;
    let mut saw_interrupted = false;
    let mut saw_completed = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    while tokio::time::Instant::now() < deadline && !(saw_recovered && saw_interrupted) {
        match tokio::time::timeout(Duration::from_millis(250), events.recv()).await {
            Ok(Ok(HarnessEvent::SessionRecovered { summary })) => {
                if summary.auto_resumed_turns == 0 {
                    saw_recovered = true;
                }
            }
            Ok(Ok(HarnessEvent::TurnInterrupted { thread_id, .. }))
                if thread_id == thread.thread_id =>
            {
                saw_interrupted = true;
            }
            Ok(Ok(HarnessEvent::TurnCompleted { thread_id, .. }))
                if thread_id == thread.thread_id =>
            {
                saw_completed = true;
            }
            Ok(Ok(_)) => {}
            _ => break,
        }
    }

    while let Ok(Ok(event)) = tokio::time::timeout(Duration::from_millis(150), events.recv()).await
    {
        if matches!(
            event,
            HarnessEvent::TurnCompleted { ref thread_id, .. } if *thread_id == thread.thread_id
        ) {
            saw_completed = true;
        }
    }

    handle.abort();
    assert!(saw_recovered, "WsServer::bind must invoke startup recovery");
    assert!(
        saw_interrupted,
        "incomplete mid-LLM turn must be marked interrupted on server boot"
    );
    assert!(
        !saw_completed,
        "server boot must not call the model again without a user action"
    );
    Ok(())
}

struct TextOnlyProvider;

#[async_trait]
impl LlmProvider for TextOnlyProvider {
    fn provider_kind(&self) -> ProviderKind {
        ProviderKind::OpenAi
    }

    async fn stream_completion(
        &self,
        _request: CompletionRequest,
    ) -> Result<ProviderEventStream, CoreError> {
        let events: Vec<Result<StreamEvent, CoreError>> = vec![
            Ok(StreamEvent::TextDelta("ok".to_owned())),
            Ok(StreamEvent::Finished {
                stop_reason: Some("end_turn".to_owned()),
            }),
        ];
        Ok(Box::pin(stream::iter(events)) as Pin<Box<dyn futures_util::Stream<Item = _> + Send>>)
    }
}

#[tokio::test]
async fn turn_checkpoints_capture_the_thread_workspace_not_the_runtime_default() -> TestResult {
    let dir = tempdir()?;
    let runtime_default = dir.path().join("app-default");
    let thread_ws = dir.path().join("project");
    fs::create_dir_all(&runtime_default)?;
    fs::create_dir_all(&thread_ws)?;
    fs::write(runtime_default.join("unrelated.txt"), "not this project")?;
    fs::write(thread_ws.join("main.rs"), "fn main() {}\n")?;

    let policy = Arc::new(PolicyEngine::new(SandboxPolicy::workspace_default(
        runtime_default.clone(),
    ))?);
    let runtime = HarnessRuntime::new(
        Arc::new(TextOnlyProvider),
        Arc::new(ToolRegistry::new()),
        policy,
        Arc::new(ApprovalBroker::new(Duration::from_secs(5))),
        JsonlSessionStore::new(dir.path().join("sessions")),
        ContextCompactor::new(8_192, 6),
        HarnessConfig::new(runtime_default.clone(), "gpt-4o"),
    );

    let thread = runtime.create_thread(ThreadCreateParams {
        title: Some("thread-workspace".to_owned()),
        workspace_dir: Some(thread_ws.to_string_lossy().into_owned()),
        model: None,
        session_id: None,
    })?;
    let reply = runtime
        .run_turn(&thread.thread_id, &TurnId::new_v4(), "hi".to_owned(), None)
        .await?;
    assert_eq!(reply, "ok");

    let checkpoints = runtime.list_checkpoints(&thread.thread_id)?;
    assert!(!checkpoints.is_empty(), "turn must record a checkpoint");
    for info in &checkpoints {
        assert_eq!(
            std::path::PathBuf::from(&info.workspace_dir),
            thread_ws,
            "checkpoint must snapshot the thread's workspace"
        );
    }
    Ok(())
}
