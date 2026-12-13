use agent_core::{Tool, ToolContext};
use agent_protocol::{ThreadId, TurnId};
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::memory::delete::MemoryDeleteTool;
use crate::memory::pin::MemoryPinTool;
use crate::memory::save::MemorySaveTool;
use crate::memory::search::MemorySearchTool;

fn test_ctx(workspace: &TempDir) -> ToolContext {
    ToolContext::new(
        workspace.path().to_path_buf(),
        ThreadId::new("test-thread"),
        TurnId::new("test-turn"),
    )
}

#[tokio::test]
async fn memory_tools_save_search_pin_and_delete_roundtrip() {
    let workspace = TempDir::new().expect("workspace tempdir");
    let global = TempDir::new().expect("global tempdir");
    let ctx = test_ctx(&workspace);

    let save_tool = MemorySaveTool::with_global_dir(global.path().to_path_buf());
    let search_tool = MemorySearchTool::with_global_dir(global.path().to_path_buf());
    let pin_tool = MemoryPinTool::with_global_dir(global.path().to_path_buf());
    let delete_tool = MemoryDeleteTool::with_global_dir(global.path().to_path_buf());

    let saved_out = save_tool
        .execute(
            json!({
                "id": "deploy-notes",
                "scope": "project",
                "title": "Deployment Checklist",
                "content": "Verify staging healthcheck before promoting canary.",
                "tags": ["ops", "deploy"],
                "pinned": false
            }),
            &ctx,
        )
        .await
        .expect("save tool");
    assert_eq!(saved_out.exit_code, Some(0));
    assert!(saved_out.stdout.contains("deploy-notes"));

    let pin_out = pin_tool
        .execute(
            json!({ "id": "deploy-notes", "scope": "project", "pinned": true }),
            &ctx,
        )
        .await
        .expect("pin tool");
    let pin_parsed: Value = serde_json::from_str(&pin_out.stdout).expect("parse pin json");
    assert_eq!(pin_parsed["entry"]["id"], "deploy-notes");
    assert_eq!(pin_parsed["entry"]["pinned"], true);

    let unpin_out = pin_tool
        .execute(json!({ "id": "deploy-notes", "pinned": false }), &ctx)
        .await
        .expect("unpin tool");
    let unpin_parsed: Value = serde_json::from_str(&unpin_out.stdout).expect("parse unpin json");
    assert_eq!(unpin_parsed["entry"]["pinned"], false);

    let missing_pin = pin_tool
        .execute(
            json!({ "id": "does-not-exist", "scope": "project", "pinned": true }),
            &ctx,
        )
        .await;
    assert!(missing_pin.is_err());

    let search_out = search_tool
        .execute(json!({ "query": "canary healthcheck", "limit": 5 }), &ctx)
        .await
        .expect("search tool");
    let parsed: Value = serde_json::from_str(&search_out.stdout).expect("parse search json");
    assert_eq!(parsed["count"], 1);
    assert_eq!(parsed["hits"][0]["entry"]["id"], "deploy-notes");

    let del_out = delete_tool
        .execute(json!({ "id": "deploy-notes", "scope": "project" }), &ctx)
        .await
        .expect("delete tool");
    let del_parsed: Value = serde_json::from_str(&del_out.stdout).expect("parse delete json");
    assert_eq!(del_parsed["deleted"], true);

    let after_search = search_tool
        .execute(json!({ "query": "canary" }), &ctx)
        .await
        .expect("search after delete");
    let after_parsed: Value = serde_json::from_str(&after_search.stdout).expect("parse after json");
    assert_eq!(after_parsed["count"], 0);
}

#[tokio::test]
async fn memory_save_enforces_content_byte_bounds() {
    let workspace = TempDir::new().expect("workspace tempdir");
    let global = TempDir::new().expect("global tempdir");
    let ctx = test_ctx(&workspace);

    let save_tool =
        MemorySaveTool::with_global_dir(global.path().to_path_buf()).with_max_content_bytes(16);
    let res = save_tool
        .execute(
            json!({
                "title": "Oversized",
                "content": "This content is definitely longer than sixteen bytes."
            }),
            &ctx,
        )
        .await;
    assert!(res.is_err());
}
