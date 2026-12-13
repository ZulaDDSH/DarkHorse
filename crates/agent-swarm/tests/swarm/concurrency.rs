use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use agent_core::ToolRegistry;
use agent_harness::{ApprovalBroker, PolicyEngine, SandboxPolicy};
use agent_protocol::{ThreadId, TurnId};
use agent_swarm::{AgentRole, AgentScope, SubAgentTask, SwarmBudget, SwarmCoordinator, SwarmPlan};
use tempfile::tempdir;
use tokio::sync::broadcast;

use crate::common::{ConcurrencyTrackingProvider, TestResult};

#[tokio::test]
async fn concurrency_cap_enforced_across_parallel_explorers() -> TestResult {
    let dir = tempdir()?;
    let in_flight = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));

    let provider = Arc::new(ConcurrencyTrackingProvider {
        in_flight,
        peak: Arc::clone(&peak),
    });
    let policy = Arc::new(PolicyEngine::new(SandboxPolicy::workspace_default(
        dir.path().to_path_buf(),
    ))?);
    let (event_tx, _rx) = broadcast::channel(128);
    let coordinator = SwarmCoordinator::new(
        provider,
        Arc::new(ToolRegistry::new()),
        policy,
        Arc::new(ApprovalBroker::default()),
        event_tx,
        "mock",
    );

    let explorers: Vec<SubAgentTask> = (0..6)
        .map(|i| {
            SubAgentTask::new(
                AgentRole::Explorer,
                format!("Inspect module {i}"),
                AgentScope::ReadOnlySlice {
                    allowed_paths: Vec::new(),
                },
            )
        })
        .collect();

    let plan = SwarmPlan {
        objective: "Parallel scan".to_owned(),
        explorers,
        implementer: None,
        verifier: None,
        budget: SwarmBudget {
            max_concurrency: 2,
            max_steps_per_agent: 2,
            max_total_tokens: 10_000,
            timeout_ms: 10_000,
        },
    };

    let report = coordinator
        .run_plan(&ThreadId::new_v4(), &TurnId::new_v4(), plan)
        .await?;
    assert!(report.succeeded);
    assert_eq!(report.explorer_results.len(), 6);
    assert!(peak.load(Ordering::SeqCst) <= 2);
    assert!(peak.load(Ordering::SeqCst) >= 1);

    Ok(())
}
