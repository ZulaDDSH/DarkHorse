use std::fs;
use std::sync::Arc;
use std::time::Duration;

use agent_core::{
    ContextCompactor, JsonlSessionStore, MockProvider, StreamEvent, ToolCallRequest, ToolRegistry,
};
use agent_harness::{ApprovalBroker, HarnessConfig, HarnessRuntime, PolicyEngine, SandboxPolicy};
use agent_protocol::{
    ApprovalDecision, HarnessEvent, ThreadCreateParams, ThreadListParams, TurnId,
};
use serde_json::json;
use tempfile::tempdir;

use crate::common::{TestResult, WriteStubTool};

#[tokio::test]
async fn runtime_turn_tool_loop_approval_and_jsonl_persistence() -> TestResult {
    let dir = tempdir()?;
    let workspace = dir.path().join("ws");
    let sessions_dir = dir.path().join("sessions");
    fs::create_dir_all(&workspace)?;
    fs::write(
        workspace.join("AGENTS.md"),
        "Follow strict workspace rules.",
    )?;

    let provider = Arc::new(MockProvider::new(vec![
        vec![
            Ok(StreamEvent::TextDelta("Creating file...".to_owned())),
            Ok(StreamEvent::ToolCall(ToolCallRequest {
                id: "tc_1".to_owned(),
                name: "write_file".to_owned(),
                arguments: json!({"path": "hello.txt", "content": "darkhorse"}),
            })),
            Ok(StreamEvent::Finished {
                stop_reason: Some("tool_use".to_owned()),
            }),
        ],
        vec![
            Ok(StreamEvent::TextDelta("All done!".to_owned())),
            Ok(StreamEvent::Finished {
                stop_reason: Some("stop".to_owned()),
            }),
        ],
    ]));

    let mut registry = ToolRegistry::new();
    registry.register(Arc::new(WriteStubTool));

    let policy = Arc::new(PolicyEngine::new(SandboxPolicy::workspace_default(
        workspace.clone(),
    ))?);
    let approvals = Arc::new(ApprovalBroker::new(Duration::from_secs(5)));
    let sessions = JsonlSessionStore::new(sessions_dir);
    let compactor = ContextCompactor::new(100_000, 4);
    let config = HarnessConfig::new(workspace.clone(), "mock-model");

    let runtime = Arc::new(HarnessRuntime::new(
        provider.clone(),
        Arc::new(registry),
        policy,
        approvals,
        sessions,
        compactor,
        config,
    ));

    let thread = runtime.create_thread(ThreadCreateParams {
        title: Some("Integration".to_owned()),
        workspace_dir: None,
        model: None,
    })?;
    assert_eq!(runtime.list_threads(&ThreadListParams::default())?.len(), 1);

    let mut events = runtime.subscribe();
    let rt_approver = Arc::clone(&runtime);
    let approver = tokio::spawn(async move {
        let mut saw_delta = false;
        let mut saw_completed = false;
        while let Ok(ev) = events.recv().await {
            match ev {
                HarnessEvent::ApprovalRequested { request, .. } => {
                    rt_approver.resolve_approval(&request.id, ApprovalDecision::ApproveOnce);
                }
                HarnessEvent::TextDelta { .. } => saw_delta = true,
                HarnessEvent::TurnCompleted { .. } => {
                    saw_completed = true;
                    break;
                }
                _ => {}
            }
        }
        (saw_delta, saw_completed)
    });

    let turn_id = TurnId::new_v4();
    let output = runtime
        .run_turn(
            &thread.thread_id,
            &turn_id,
            "Write hello.txt".to_owned(),
            None,
        )
        .await?;
    assert_eq!(output, "All done!");
    assert_eq!(
        fs::read_to_string(workspace.join("hello.txt"))?,
        "darkhorse"
    );

    let (saw_delta, saw_completed) = approver.await?;
    assert!(saw_delta);
    assert!(saw_completed);

    let recorded = provider.recorded_requests().await;
    assert_eq!(recorded.len(), 2);
    assert!(
        recorded[0]
            .system
            .as_deref()
            .is_some_and(|s| s.contains("Follow strict workspace rules."))
    );

    let (resumed, history) = runtime.resume_thread(&thread.thread_id)?;
    assert_eq!(resumed.thread_id, thread.thread_id);
    assert!(history.len() >= 5);

    Ok(())
}
