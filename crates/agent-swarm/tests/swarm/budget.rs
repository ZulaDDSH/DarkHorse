use std::sync::Arc;

use agent_core::{MockProvider, StreamEvent, TokenUsage, ToolCallRequest, ToolRegistry};
use agent_harness::{ApprovalBroker, PolicyEngine, SandboxPolicy};
use agent_protocol::{ApprovalDecision, HarnessEvent, ThreadId, TurnId};
use agent_swarm::{
    AgentRole, AgentScope, SubAgentTask, SwarmBudget, SwarmCoordinator, SwarmError, SwarmPlan,
};
use serde_json::json;
use tempfile::tempdir;
use tokio::sync::broadcast;

use crate::common::{TestResult, WriteFileStub};

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn budget_exhaustion_returns_explicit_error() -> TestResult {
    let dir = tempdir()?;
    let policy = Arc::new(PolicyEngine::new(SandboxPolicy::workspace_default(
        dir.path().to_path_buf(),
    ))?);
    let (event_tx, _rx) = broadcast::channel(64);

    let token_provider = Arc::new(MockProvider::new(vec![vec![
        Ok(StreamEvent::TextDelta("big response".to_owned())),
        Ok(StreamEvent::Usage(TokenUsage {
            input_tokens: 800,
            output_tokens: 400,
            total_tokens: 1200,
        })),
        Ok(StreamEvent::Finished {
            stop_reason: Some("stop".to_owned()),
        }),
    ]]));
    let token_coord = SwarmCoordinator::new(
        token_provider,
        Arc::new(ToolRegistry::new()),
        Arc::clone(&policy),
        Arc::new(ApprovalBroker::default()),
        event_tx.clone(),
        "mock",
    );
    let token_plan = SwarmPlan {
        objective: "Exceed tokens".to_owned(),
        explorers: vec![SubAgentTask::new(
            AgentRole::Explorer,
            "Scan".to_owned(),
            AgentScope::ReadOnlySlice {
                allowed_paths: Vec::new(),
            },
        )],
        implementer: None,
        verifier: None,
        budget: SwarmBudget {
            max_concurrency: 1,
            max_steps_per_agent: 2,
            max_total_tokens: 500,
            timeout_ms: 5_000,
        },
    };
    let err = token_coord
        .run_plan(&ThreadId::new_v4(), &TurnId::new_v4(), token_plan)
        .await;
    assert!(matches!(
        err,
        Err(SwarmError::BudgetExceeded { ref kind, .. }) if kind == "tokens"
    ));

    let step_provider = Arc::new(MockProvider::new(vec![vec![
        Ok(StreamEvent::ToolCall(ToolCallRequest {
            id: "s1".to_owned(),
            name: "write_file".to_owned(),
            arguments: json!({"path": "a.txt", "content": "1"}),
        })),
        Ok(StreamEvent::Finished {
            stop_reason: Some("tool_use".to_owned()),
        }),
    ]]));
    let mut tools = ToolRegistry::new();
    tools.register(Arc::new(WriteFileStub));
    let approvals = Arc::new(ApprovalBroker::default());
    let mut rx = event_tx.subscribe();
    let app_clone = Arc::clone(&approvals);
    tokio::spawn(async move {
        while let Ok(ev) = rx.recv().await {
            if let HarnessEvent::ApprovalRequested { request, .. } = ev {
                app_clone.resolve(&request.id, ApprovalDecision::ApproveForSession);
            }
        }
    });
    let step_coord = SwarmCoordinator::new(
        step_provider,
        Arc::new(tools),
        policy,
        approvals,
        event_tx,
        "mock",
    );
    let step_plan = SwarmPlan {
        objective: "Exceed steps".to_owned(),
        explorers: Vec::new(),
        implementer: Some(SubAgentTask::new(
            AgentRole::Implementer,
            "Write loop".to_owned(),
            AgentScope::WorkspaceScoped {
                root: dir.path().to_path_buf(),
            },
        )),
        verifier: None,
        budget: SwarmBudget {
            max_concurrency: 1,
            max_steps_per_agent: 1,
            max_total_tokens: 10_000,
            timeout_ms: 5_000,
        },
    };
    let step_err = step_coord
        .run_plan(&ThreadId::new_v4(), &TurnId::new_v4(), step_plan)
        .await;
    assert!(matches!(
        step_err,
        Err(SwarmError::BudgetExceeded { ref kind, .. }) if kind == "steps_per_agent"
    ));

    Ok(())
}
