use std::sync::Arc;

use agent_core::{BoardStore, ToolContext, ToolRegistry};
use agent_protocol::{BoardCard, BoardColumn, ProjectId, ThreadId, TurnId};
use agent_tools::register_board_tools;
use serde_json::json;

#[tokio::test]
async fn kanban_tools_complete_full_card_lifecycle() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let store = Arc::new(BoardStore::new(dir.path().join("board")));
    let project_id = ProjectId::new("proj-alpha");

    let card = store.create_card(BoardCard::new(
        project_id.clone(),
        "Implement Kanban",
        "Wire board store and tools",
    ))?;

    let mut registry = ToolRegistry::new();
    register_board_tools(&mut registry, Arc::clone(&store));

    let ctx = ToolContext::new(
        dir.path().to_path_buf(),
        ThreadId::new("thread-1"),
        TurnId::new("turn-1"),
    );

    let claimed = registry
        .execute("task_claim", json!({ "card_id": card.id }), &ctx)
        .await?;
    assert_eq!(claimed.exit_code, Some(0));
    let fetched = store.get_card(&project_id, &card.id)?;
    assert_eq!(fetched.column, BoardColumn::InProgress);
    assert_eq!(fetched.assigned_thread_id, Some(ThreadId::new("thread-1")));

    let double_claim = registry
        .execute("task_claim", json!({ "card_id": card.id }), &ctx)
        .await;
    assert!(double_claim.is_err());

    let planned = registry
        .execute(
            "task_set_plan",
            json!({ "card_id": card.id, "plan": "1. Add store\n2. Add tools" }),
            &ctx,
        )
        .await?;
    assert_eq!(planned.exit_code, Some(0));
    let fetched = store.get_card(&project_id, &card.id)?;
    assert_eq!(fetched.plan.as_deref(), Some("1. Add store\n2. Add tools"));

    let subtask = registry
        .execute(
            "task_create_subtask",
            json!({
                "parent_card_id": card.id,
                "title": "Write tests",
                "description": "Cover transitions"
            }),
            &ctx,
        )
        .await?;
    assert_eq!(subtask.exit_code, Some(0));
    let all_cards = store.list_cards(Some(&project_id), None)?;
    assert_eq!(all_cards.len(), 2);
    assert!(
        all_cards
            .iter()
            .any(|c| c.parent_card_id.as_ref() == Some(&card.id) && c.title == "Write tests")
    );

    let submitted = registry
        .execute(
            "task_submit_for_review",
            json!({
                "card_id": card.id,
                "summary": "Implemented board tools",
                "files_touched": ["crates/agent-tools/src/board/tools.rs"],
                "verification_results": [
                    { "label": "cargo test", "passed": true, "exit_code": 0, "duration_ms": 120 }
                ]
            }),
            &ctx,
        )
        .await?;
    assert_eq!(submitted.exit_code, Some(0));
    let fetched = store.get_card(&project_id, &card.id)?;
    assert_eq!(fetched.column, BoardColumn::InTesting);
    let summary = fetched
        .implementation_summary
        .ok_or("missing implementation summary")?;
    assert_eq!(summary.files_touched.len(), 1);
    assert_eq!(summary.verification_results.len(), 1);
    assert!(summary.verification_results[0].passed);

    Ok(())
}
