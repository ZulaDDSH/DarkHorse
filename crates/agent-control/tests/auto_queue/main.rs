use std::sync::Arc;

use agent_control::{
    AutoQueueConfig, AutoQueueWorker, ControlConfig, MasterController, VerificationGate,
};
use agent_core::{
    BoardStore, HierarchyStore, MockProvider, ProviderBudgetStore, StreamEvent, ToolRegistry,
};
use agent_harness::{ApprovalBroker, PolicyEngine, SandboxPolicy};
use agent_protocol::{BoardCard, BoardColumn, BudgetEnforcementMode, ProviderBudgetLimit};
use agent_swarm::SwarmCoordinator;
use tokio::sync::broadcast;

type ControllerFixture = (
    Arc<MasterController>,
    Arc<BoardStore>,
    broadcast::Sender<agent_protocol::HarnessEvent>,
);

fn build_controller(
    dir: &std::path::Path,
) -> Result<ControllerFixture, Box<dyn std::error::Error>> {
    let hierarchy = HierarchyStore::new(dir.join("hierarchy"));
    let board = Arc::new(BoardStore::from_hierarchy(&hierarchy));
    let (event_tx, _) = broadcast::channel(64);
    let turns: Vec<Vec<Result<StreamEvent, agent_core::CoreError>>> = (0..6)
        .map(|_| {
            vec![
                Ok(StreamEvent::TextDelta("done".to_owned())),
                Ok(StreamEvent::Finished {
                    stop_reason: Some("end_turn".to_owned()),
                }),
            ]
        })
        .collect();
    let policy = PolicyEngine::new(SandboxPolicy::workspace_default(dir.to_path_buf()))?;
    let coordinator = SwarmCoordinator::new(
        Arc::new(MockProvider::new(turns)),
        Arc::new(ToolRegistry::new()),
        Arc::new(policy),
        Arc::new(ApprovalBroker::default()),
        event_tx.clone(),
        "mock-model",
    );
    let mut cfg = ControlConfig::new("mock-model", dir);
    cfg.gate = VerificationGate::default();
    let controller = Arc::new(MasterController::new(
        hierarchy,
        coordinator,
        event_tx.clone(),
        dir.to_path_buf(),
        cfg,
    ));
    Ok((controller, board, event_tx))
}

#[tokio::test]
async fn auto_queue_processes_auto_cards_and_respects_budget_pause()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let (controller, board, event_tx) = build_controller(dir.path())?;
    let project = controller.ensure_project("auto-proj", dir.path())?;

    let card = board.create_card(
        BoardCard::new(project.id.clone(), "Auto card", "Run via auto lane")
            .with_column(BoardColumn::Auto),
    )?;

    let budgets = Arc::new(ProviderBudgetStore::open(dir.path().join("budget.json"))?);
    let mut limit = ProviderBudgetLimit::new("mock");
    limit.max_tokens = Some(100);
    limit.mode = BudgetEnforcementMode::Pause;
    budgets.set_limit(limit)?;
    budgets.record_usage("mock", 150, 0)?;
    assert!(budgets.is_dispatch_paused(Some("mock")));

    let worker = AutoQueueWorker::new(
        Arc::clone(&controller),
        Arc::clone(&board),
        event_tx,
        AutoQueueConfig {
            max_concurrency: 2,
            poll_interval_ms: 100,
            provider_name: Some("mock".to_owned()),
        },
    )
    .with_budget_store(Arc::clone(&budgets));

    let skipped = worker.process_once(&project.id).await?;
    assert_eq!(skipped.len(), 0);
    assert_eq!(
        board.get_card(&project.id, &card.id)?.column,
        BoardColumn::Auto
    );

    budgets.acknowledge_pause("mock")?;
    let processed = worker.process_once(&project.id).await?;
    assert_eq!(processed.len(), 1);
    assert_eq!(processed[0].column, BoardColumn::InTesting);
    assert!(processed[0].implementation_summary.is_some());

    Ok(())
}
