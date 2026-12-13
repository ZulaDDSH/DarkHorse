use std::fs;
use std::sync::Arc;

use agent_core::{MockProvider, StreamEvent, TokenUsage, ToolCallRequest, ToolRegistry};
use agent_harness::{ApprovalBroker, PolicyEngine, SandboxPolicy};
use agent_protocol::{ApprovalDecision, HarnessEvent, ThreadId, TurnId};
use agent_swarm::{AgentRole, AgentScope, SubAgentTask, SwarmBudget, SwarmCoordinator, SwarmPlan};
use serde_json::json;
use tempfile::tempdir;
use tokio::sync::broadcast;

use crate::common::{TestResult, WriteFileStub};

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn end_to_end_explorer_implementer_verifier_pipeline() -> TestResult {
    let dir = tempdir()?;
    let workspace = dir.path().to_path_buf();

    let provider = Arc::new(MockProvider::new(vec![
        vec![
            Ok(StreamEvent::TextDelta(
                "Found config in Cargo.toml".to_owned(),
            )),
            Ok(StreamEvent::Usage(TokenUsage {
                input_tokens: 20,
                output_tokens: 10,
                total_tokens: 30,
            })),
            Ok(StreamEvent::Finished {
                stop_reason: Some("stop".to_owned()),
            }),
        ],
        vec![
            Ok(StreamEvent::ToolCall(ToolCallRequest {
                id: "imp_1".to_owned(),
                name: "write_file".to_owned(),
                arguments: json!({"path": "result.txt", "content": "implemented"}),
            })),
            Ok(StreamEvent::Usage(TokenUsage {
                input_tokens: 30,
                output_tokens: 15,
                total_tokens: 45,
            })),
            Ok(StreamEvent::Finished {
                stop_reason: Some("tool_use".to_owned()),
            }),
        ],
        vec![
            Ok(StreamEvent::TextDelta("Wrote result.txt".to_owned())),
            Ok(StreamEvent::Usage(TokenUsage {
                input_tokens: 25,
                output_tokens: 10,
                total_tokens: 35,
            })),
            Ok(StreamEvent::Finished {
                stop_reason: Some("tool_use".to_owned()),
            }),
        ],
        vec![
            Ok(StreamEvent::TextDelta("Verified result.txt".to_owned())),
            Ok(StreamEvent::Usage(TokenUsage {
                input_tokens: 20,
                output_tokens: 10,
                total_tokens: 30,
            })),
            Ok(StreamEvent::Finished {
                stop_reason: Some("stop".to_owned()),
            }),
        ],
    ]));

    let mut tools = ToolRegistry::new();
    tools.register(Arc::new(WriteFileStub));

    let policy = Arc::new(PolicyEngine::new(SandboxPolicy::workspace_default(
        workspace.clone(),
    ))?);
    let approvals = Arc::new(ApprovalBroker::new(std::time::Duration::from_secs(5)));
    let (event_tx, mut rx) = broadcast::channel(128);

    let app_approver = Arc::clone(&approvals);
    let collector = tokio::spawn(async move {
        let mut progress_roles = Vec::new();
        while let Ok(ev) = rx.recv().await {
            match ev {
                HarnessEvent::ApprovalRequested { request, .. } => {
                    app_approver.resolve(&request.id, ApprovalDecision::ApproveOnce);
                }
                HarnessEvent::SwarmProgress { role, status, .. } => {
                    progress_roles.push((role, status));
                }
                _ => {}
            }
        }
        progress_roles
    });

    let coordinator = SwarmCoordinator::new(
        provider.clone(),
        Arc::new(tools),
        policy,
        approvals,
        event_tx,
        "mock-model",
    );

    let plan = SwarmPlan {
        objective: "Ship feature".to_owned(),
        explorers: vec![SubAgentTask::new(
            AgentRole::Explorer,
            "Inspect repo".to_owned(),
            AgentScope::ReadOnlySlice {
                allowed_paths: Vec::new(),
            },
        )],
        implementer: Some(SubAgentTask::new(
            AgentRole::Implementer,
            "Write result.txt".to_owned(),
            AgentScope::WorkspaceScoped {
                root: workspace.clone(),
            },
        )),
        verifier: Some(SubAgentTask::new(
            AgentRole::Verifier,
            "Verify result.txt".to_owned(),
            AgentScope::ReadOnlySlice {
                allowed_paths: Vec::new(),
            },
        )),
        budget: SwarmBudget::default(),
    };

    let report = coordinator
        .run_plan(&ThreadId::new_v4(), &TurnId::new_v4(), plan)
        .await?;
    drop(coordinator);

    assert!(report.succeeded);
    assert_eq!(report.explorer_results.len(), 1);
    assert_eq!(report.total_tokens, 140);
    assert_eq!(
        report
            .implementer_result
            .as_ref()
            .map(|r| r.summary.as_str()),
        Some("Wrote result.txt")
    );
    assert_eq!(
        report.verifier_result.as_ref().map(|r| r.summary.as_str()),
        Some("Verified result.txt")
    );
    assert_eq!(
        fs::read_to_string(workspace.join("result.txt"))?,
        "implemented"
    );

    let recorded = provider.recorded_requests().await;
    assert!(
        recorded[1]
            .system
            .as_deref()
            .is_some_and(|s| s.contains("Found config in Cargo.toml"))
    );

    let progress = collector.await?;
    assert!(progress.contains(&("explorer".to_owned(), "completed".to_owned())));
    assert!(progress.contains(&("implementer".to_owned(), "completed".to_owned())));
    assert!(progress.contains(&("verifier".to_owned(), "completed".to_owned())));

    Ok(())
}
