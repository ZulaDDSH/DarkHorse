use std::fs;
use std::sync::Arc;

use agent_core::{MockProvider, StreamEvent, ToolCallRequest, ToolRegistry};
use agent_harness::{ApprovalBroker, PolicyEngine, SandboxPolicy};
use agent_protocol::{ThreadId, TurnId};
use agent_swarm::{
    AgentRole, AgentScope, SubAgentTask, SwarmBudget, SwarmCoordinator, SwarmError, SwarmPlan,
    derive_child_policy,
};
use serde_json::json;
use tempfile::tempdir;
use tokio::sync::broadcast;

use crate::common::{TestResult, WriteFileStub};

#[tokio::test]
async fn explorer_cannot_bypass_read_only_policy_or_widen_scope() -> TestResult {
    let outer = tempdir()?;
    let workspace = outer.path().join("ws");
    let outside = outer.path().join("outside");
    fs::create_dir_all(&workspace)?;
    fs::create_dir_all(&outside)?;

    let parent_cfg = SandboxPolicy::workspace_default(workspace.clone());
    assert!(matches!(
        derive_child_policy(
            &parent_cfg,
            AgentRole::Implementer,
            &AgentScope::WorkspaceScoped { root: outside }
        ),
        Err(SwarmError::PolicyViolation { .. })
    ));

    let provider = Arc::new(MockProvider::new(vec![vec![
        Ok(StreamEvent::ToolCall(ToolCallRequest {
            id: "c1".to_owned(),
            name: "write_file".to_owned(),
            arguments: json!({"path": "hack.txt", "content": "nope"}),
        })),
        Ok(StreamEvent::Finished {
            stop_reason: Some("tool_use".to_owned()),
        }),
    ]]));

    let mut tools = ToolRegistry::new();
    tools.register(Arc::new(WriteFileStub));

    let policy = Arc::new(PolicyEngine::new(parent_cfg)?);
    let (event_tx, _rx) = broadcast::channel(64);
    let coordinator = SwarmCoordinator::new(
        provider,
        Arc::new(tools),
        policy,
        Arc::new(ApprovalBroker::default()),
        event_tx,
        "mock",
    );

    let plan = SwarmPlan {
        objective: "Try unauthorized write".to_owned(),
        explorers: vec![SubAgentTask::new(
            AgentRole::Explorer,
            "Read only scout".to_owned(),
            AgentScope::WorkspaceScoped {
                root: workspace.clone(),
            },
        )],
        implementer: None,
        verifier: None,
        budget: SwarmBudget::default(),
    };

    let res = coordinator
        .run_plan(&ThreadId::new_v4(), &TurnId::new_v4(), plan)
        .await;
    assert!(matches!(res, Err(SwarmError::PolicyViolation { .. })));
    assert!(!workspace.join("hack.txt").exists());

    Ok(())
}
