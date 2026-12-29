use std::path::PathBuf;
use std::sync::Arc;

use agent_control::{
    AutoQueueConfig, AutoQueueWorker, ControlConfig, MasterController, VerificationGate,
    cancel_stored_session,
};
use agent_core::{
    BoardStore, CompletionRequest, CoreError, HierarchyStore, LlmProvider, MockProvider,
    ProviderBudgetStore, ProviderEventStream, StreamEvent, ToolRegistry,
};
use agent_harness::{ApprovalBroker, PolicyEngine, SandboxPolicy};
use agent_protocol::{
    BoardCard, BoardColumn, BudgetEnforcementMode, ProviderBudgetLimit, ProviderKind,
};
use agent_swarm::SwarmCoordinator;
use async_trait::async_trait;
use tokio::sync::broadcast;

type ControllerFixture = (
    Arc<MasterController>,
    Arc<BoardStore>,
    broadcast::Sender<agent_protocol::HarnessEvent>,
);

fn done_turns() -> Vec<Vec<Result<StreamEvent, CoreError>>> {
    (0..6)
        .map(|_| {
            vec![
                Ok(StreamEvent::TextDelta("done".to_owned())),
                Ok(StreamEvent::Finished {
                    stop_reason: Some("end_turn".to_owned()),
                }),
            ]
        })
        .collect()
}

fn build_controller(
    dir: &std::path::Path,
) -> Result<ControllerFixture, Box<dyn std::error::Error>> {
    build_controller_with(dir, Arc::new(MockProvider::new(done_turns())))
}

fn build_controller_with(
    dir: &std::path::Path,
    provider: Arc<dyn LlmProvider>,
) -> Result<ControllerFixture, Box<dyn std::error::Error>> {
    let hierarchy = HierarchyStore::new(dir.join("hierarchy"));
    let board = Arc::new(BoardStore::from_hierarchy(&hierarchy));
    let (event_tx, _) = broadcast::channel(64);
    let policy = PolicyEngine::new(SandboxPolicy::workspace_default(dir.to_path_buf()))?;
    let coordinator = SwarmCoordinator::new(
        provider,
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

struct CancelOnDispatch {
    inner: MockProvider,
    store_root: PathBuf,
}

#[async_trait]
impl LlmProvider for CancelOnDispatch {
    fn provider_kind(&self) -> ProviderKind {
        self.inner.provider_kind()
    }

    async fn stream_completion(
        &self,
        request: CompletionRequest,
    ) -> Result<ProviderEventStream, CoreError> {
        let store = HierarchyStore::new(self.store_root.clone());
        for project in store.list_projects(None)? {
            for session in store.list_sessions(&project.id, None)? {
                cancel_stored_session(&store, &session.id)
                    .map_err(|err| CoreError::InvalidConfig(err.to_string()))?;
            }
        }
        self.inner.stream_completion(request).await
    }
}

#[tokio::test]
async fn cancelled_auto_card_returns_to_pending_instead_of_review()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let provider = Arc::new(CancelOnDispatch {
        inner: MockProvider::new(done_turns()),
        store_root: dir.path().join("hierarchy"),
    });
    let (controller, board, event_tx) = build_controller_with(dir.path(), provider)?;
    let project = controller.ensure_project("auto-proj", dir.path())?;
    let card = board.create_card(
        BoardCard::new(project.id.clone(), "Auto card", "Cancelled mid run")
            .with_column(BoardColumn::Auto),
    )?;
    let worker = AutoQueueWorker::new(
        controller,
        Arc::clone(&board),
        event_tx,
        AutoQueueConfig::default(),
    );

    let processed = worker.process_once(&project.id).await?;

    assert_eq!(processed.len(), 0);
    let stored = board.get_card(&project.id, &card.id)?;
    assert_eq!(stored.column, BoardColumn::Pending);
    assert!(stored.implementation_summary.is_none());
    assert!(
        stored
            .rejection_reason
            .is_some_and(|reason| reason.contains("was cancelled"))
    );
    Ok(())
}
