use std::sync::Arc;

use agent_core::{
    BoardStore, ContextCompactor, CoreError, JsonlSessionStore, MockProvider, ProviderBudgetStore,
    StreamEvent, TokenUsage, Tool, ToolContext, ToolRegistry,
};
use agent_harness::{
    ApprovalBroker, HarnessConfig, HarnessError, HarnessRuntime, PolicyEngine, SandboxPolicy,
    dispatch_request,
};
use agent_protocol::methods::names;
use agent_protocol::{
    AccessMode, ApprovalKind, BoardColumn, BudgetEnforcementMode, HarnessEvent, ItemId,
    JsonRpcRequest, ProviderBudgetLimit, RequestId, ThreadCreateParams, ToolOutputEnvelope, TurnId,
};
use async_trait::async_trait;
use serde_json::{Value, json};

#[derive(Debug)]
struct StubTaskClaimTool;

#[async_trait]
impl Tool for StubTaskClaimTool {
    fn name(&self) -> &'static str {
        "task_claim"
    }

    fn description(&self) -> &'static str {
        "stub"
    }

    fn input_schema(&self) -> Value {
        json!({ "type": "object" })
    }

    fn approval_kind(&self) -> Option<ApprovalKind> {
        None
    }

    async fn execute(
        &self,
        _input: Value,
        _ctx: &ToolContext,
    ) -> Result<ToolOutputEnvelope, CoreError> {
        Ok(ToolOutputEnvelope::from_output(
            Some(0),
            0,
            "{}".to_owned(),
            String::new(),
        ))
    }
}

type RuntimeFixture = (
    Arc<HarnessRuntime>,
    Arc<BoardStore>,
    Arc<ProviderBudgetStore>,
);

fn make_runtime(
    dir: &std::path::Path,
    turns: Vec<Vec<Result<StreamEvent, agent_core::CoreError>>>,
) -> Result<RuntimeFixture, Box<dyn std::error::Error>> {
    let board = Arc::new(BoardStore::new(dir.join("board")));
    let budgets = Arc::new(ProviderBudgetStore::open(dir.join("budget.json"))?);
    let mut registry = ToolRegistry::new();
    registry.register(Arc::new(StubTaskClaimTool));
    let policy = PolicyEngine::new(SandboxPolicy::workspace_default(dir.to_path_buf()))?;
    let runtime = HarnessRuntime::new(
        Arc::new(MockProvider::new(turns)),
        Arc::new(registry),
        Arc::new(policy),
        Arc::new(ApprovalBroker::default()),
        JsonlSessionStore::new(dir.join("sessions")),
        ContextCompactor::new(32_000, 8),
        HarnessConfig::new(dir.to_path_buf(), "mock-model"),
    )
    .with_board_store(Arc::clone(&board))
    .with_budget_store(Arc::clone(&budgets));
    Ok((Arc::new(runtime), board, budgets))
}

#[tokio::test]
async fn board_rpcs_and_read_only_policy_work_end_to_end() -> Result<(), Box<dyn std::error::Error>>
{
    let dir = tempfile::tempdir()?;
    let (runtime, _board, _budgets) = make_runtime(dir.path(), Vec::new())?;
    let mut rx = runtime.subscribe();

    let created = dispatch_request(
        &runtime,
        JsonRpcRequest::new(
            RequestId::new("1"),
            names::BOARD_CARD_CREATE,
            Some(json!({
                "title": "Card A",
                "description": "Test RPC flow",
                "column": "pending"
            })),
        ),
    );
    assert!(created.error.is_none());
    let card_id = created
        .result
        .as_ref()
        .and_then(|v| v.pointer("/card/id"))
        .and_then(serde_json::Value::as_str)
        .ok_or("missing card id")?
        .to_owned();

    let event = rx.try_recv()?;
    assert!(matches!(event, HarnessEvent::BoardUpdated { .. }));

    let moved = dispatch_request(
        &runtime,
        JsonRpcRequest::new(
            RequestId::new("2"),
            names::BOARD_CARD_MOVE,
            Some(json!({
                "card_id": card_id,
                "column": "in_testing"
            })),
        ),
    );
    assert!(moved.error.is_none());

    let rejected = dispatch_request(
        &runtime,
        JsonRpcRequest::new(
            RequestId::new("3"),
            names::BOARD_CARD_REJECT,
            Some(json!({
                "card_id": card_id,
                "reason": "Needs test",
                "target_column": "pending"
            })),
        ),
    );
    assert!(rejected.error.is_none());

    let moved_back = dispatch_request(
        &runtime,
        JsonRpcRequest::new(
            RequestId::new("4"),
            names::BOARD_CARD_MOVE,
            Some(json!({
                "card_id": card_id,
                "column": "in_testing"
            })),
        ),
    );
    assert!(moved_back.error.is_none());

    let approved = dispatch_request(
        &runtime,
        JsonRpcRequest::new(
            RequestId::new("5"),
            names::BOARD_CARD_APPROVE_MERGE,
            Some(json!({ "card_id": card_id })),
        ),
    );
    assert!(approved.error.is_none());
    assert_eq!(
        approved
            .result
            .as_ref()
            .and_then(|v| v.pointer("/card/column"))
            .and_then(serde_json::Value::as_str),
        Some("completed")
    );

    runtime.set_access_mode(AccessMode::ReadOnly);
    let thread = runtime.create_thread(ThreadCreateParams::default())?;
    let denied = runtime
        .execute_tool_with_policy(
            &thread.thread_id,
            &TurnId::new("turn-ro"),
            &ItemId::new("item-ro"),
            "task_claim",
            json!({ "card_id": card_id }),
        )
        .await;
    assert!(matches!(denied, Err(HarnessError::PolicyDenied { .. })));

    let listed = runtime.board_list(&agent_protocol::BoardListParams {
        project_id: None,
        column: Some(BoardColumn::Completed),
    })?;
    assert_eq!(listed.len(), 1);
    Ok(())
}

#[tokio::test]
async fn provider_quota_enforces_notify_pause_and_stop_modes()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let turns = vec![
        vec![
            Ok(StreamEvent::Usage(TokenUsage {
                input_tokens: 600,
                output_tokens: 300,
                total_tokens: 900,
                cache_read_input_tokens: 0,
                cache_creation_input_tokens: 0,
                cost_micro_usd: Some(500),
            })),
            Ok(StreamEvent::TextDelta("first".to_owned())),
            Ok(StreamEvent::Finished {
                stop_reason: Some("end_turn".to_owned()),
            }),
        ],
        vec![
            Ok(StreamEvent::Usage(TokenUsage {
                input_tokens: 200,
                output_tokens: 200,
                total_tokens: 400,
                cache_read_input_tokens: 0,
                cache_creation_input_tokens: 0,
                cost_micro_usd: Some(200),
            })),
            Ok(StreamEvent::TextDelta("second".to_owned())),
            Ok(StreamEvent::Finished {
                stop_reason: Some("end_turn".to_owned()),
            }),
        ],
    ];

    let (runtime, _board, budgets) = make_runtime(dir.path(), turns)?;
    let mut rx = runtime.subscribe();

    let mut limit = ProviderBudgetLimit::new("mock");
    limit.max_tokens = Some(1_000);
    limit.warn_pct = 80;
    limit.mode = BudgetEnforcementMode::Pause;
    budgets.set_limit(limit)?;

    let thread = runtime.create_thread(ThreadCreateParams::default())?;
    let first = runtime
        .run_turn(&thread.thread_id, &TurnId::new("t1"), "hi".to_owned(), None)
        .await?;
    assert_eq!(first, "first");

    let mut saw_warning = false;
    while let Ok(evt) = rx.try_recv() {
        if matches!(evt, HarnessEvent::BudgetWarning { pct_used: 90, .. }) {
            saw_warning = true;
        }
    }
    assert!(saw_warning);
    assert!(!budgets.is_dispatch_paused(Some("mock")));

    let second = runtime
        .run_turn(
            &thread.thread_id,
            &TurnId::new("t2"),
            "more".to_owned(),
            None,
        )
        .await?;
    assert_eq!(second, "second");
    assert!(budgets.is_dispatch_paused(Some("mock")));

    budgets.acknowledge_pause("mock")?;
    assert!(!budgets.is_dispatch_paused(Some("mock")));

    let mut stop_limit = ProviderBudgetLimit::new("mock");
    stop_limit.max_tokens = Some(1_000);
    stop_limit.mode = BudgetEnforcementMode::Stop;
    budgets.set_limit(stop_limit)?;

    let blocked = runtime
        .run_turn(
            &thread.thread_id,
            &TurnId::new("t3"),
            "blocked".to_owned(),
            None,
        )
        .await;
    assert!(matches!(
        blocked,
        Err(HarnessError::Core(
            agent_core::CoreError::ProviderQuotaExceeded { .. }
        ))
    ));
    Ok(())
}
