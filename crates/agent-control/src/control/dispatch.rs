use std::path::PathBuf;

use agent_protocol::{TaskNode, TaskScope, ThreadId, TurnId, WorkerRole};
use agent_swarm::{AgentRole, AgentScope, SubAgentTask, SwarmBudget, SwarmCoordinator, SwarmPlan};

use crate::error::ControlError;

#[derive(Debug, Clone)]
pub(crate) struct WorkerOutcome {
    pub(crate) succeeded: bool,
    pub(crate) tokens_used: u64,
    pub(crate) summary: String,
}

pub(crate) async fn dispatch_node(
    coordinator: &SwarmCoordinator,
    node: &TaskNode,
    thread_id: &ThreadId,
    turn_id: &TurnId,
    model: String,
    steps: usize,
    timeout_ms: u64,
) -> Result<WorkerOutcome, ControlError> {
    let role = match node.role {
        WorkerRole::Scout => AgentRole::Explorer,
        WorkerRole::Coder => AgentRole::Implementer,
        WorkerRole::Verifier => AgentRole::Verifier,
        _ => {
            return Err(ControlError::InvalidConfig(format!(
                "unsupported worker role `{}`",
                node.role.as_str()
            )));
        }
    };

    let scope = match &node.scope {
        TaskScope::ReadOnly { allowed_paths } => AgentScope::ReadOnlySlice {
            allowed_paths: allowed_paths.iter().map(PathBuf::from).collect(),
        },
        TaskScope::Workspace { root } => AgentScope::WorkspaceScoped {
            root: PathBuf::from(root),
        },
        TaskScope::Worktree { path, .. } => AgentScope::GitWorktree {
            path: PathBuf::from(path),
        },
        _ => return Err(ControlError::InvalidConfig("unknown task scope".to_owned())),
    };

    let task = SubAgentTask {
        model: Some(model),
        ..SubAgentTask::new(role, node.objective.clone(), scope)
    };
    let budget = SwarmBudget {
        max_concurrency: 1,
        max_steps_per_agent: steps.max(1),
        max_total_tokens: node.token_budget.max(1),
        timeout_ms: timeout_ms.max(1),
    };
    let objective = node.title.clone();

    let plan = match role {
        AgentRole::Implementer => SwarmPlan {
            objective,
            explorers: Vec::new(),
            implementer: Some(task),
            verifier: None,
            budget,
        },
        AgentRole::Verifier => SwarmPlan {
            objective,
            explorers: Vec::new(),
            implementer: None,
            verifier: Some(task),
            budget,
        },
        _ => SwarmPlan {
            objective,
            explorers: vec![task],
            implementer: None,
            verifier: None,
            budget,
        },
    };

    let report = coordinator.run_plan(thread_id, turn_id, plan).await?;
    let summary = report
        .implementer_result
        .as_ref()
        .map(|result| result.summary.clone())
        .or_else(|| report.verifier_result.as_ref().map(|r| r.summary.clone()))
        .or_else(|| report.explorer_results.first().map(|r| r.summary.clone()))
        .unwrap_or_default();

    Ok(WorkerOutcome {
        succeeded: report.succeeded,
        tokens_used: report.total_tokens,
        summary,
    })
}
