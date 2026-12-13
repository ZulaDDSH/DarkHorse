#![forbid(unsafe_code)]
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use agent_core::{Tool, ToolContext};
use agent_protocol::{ThreadId, TurnId};
use agent_tools::{MemoryCommitmentsTool, MemoryReadTool, MemorySaveTool, MemorySearchTool};
use serde_json::{Value, json};
use tempfile::TempDir;

#[tokio::test]
async fn pull_based_memory_tools_search_read_commitments_and_save() {
    let global_dir = TempDir::new().expect("global dir");
    let workspace = TempDir::new().expect("workspace");
    let ctx = ToolContext::new(
        workspace.path().to_path_buf(),
        ThreadId::new("thread-tool-1"),
        TurnId::new("turn-1"),
    );

    let save = MemorySaveTool::with_global_dir(global_dir.path().to_path_buf());
    let search = MemorySearchTool::with_global_dir(global_dir.path().to_path_buf());
    let read = MemoryReadTool::with_global_dir(global_dir.path().to_path_buf());
    let commitments = MemoryCommitmentsTool::with_global_dir(global_dir.path().to_path_buf());

    save.execute(
        json!({
            "id": "base-note",
            "scope": "project",
            "title": "Base Graph Spec",
            "content": "Canvas 2D renders up to 5000 nodes smoothly.",
            "kind": "decision",
            "project_id": "proj-dh"
        }),
        &ctx,
    )
    .await
    .expect("save base");

    let long_tail = "x".repeat(1200);
    let save_out = save
        .execute(
            json!({
                "id": "followup-note",
                "scope": "project",
                "title": "Constellation Followup",
                "content": format!("Links to [[base-note]].\n- [ ] Verify 60fps canvas animation\n{long_tail}"),
                "kind": "note",
                "project_id": "proj-dh"
            }),
            &ctx,
        )
        .await
        .expect("save followup");

    let save_json: Value = serde_json::from_str(&save_out.stdout).expect("parse save");
    assert_eq!(save_json["entry"]["source_thread_id"], "thread-tool-1");

    let search_out = search
        .execute(
            json!({
                "query": "Constellation",
                "project": "proj-dh",
                "limit": 5
            }),
            &ctx,
        )
        .await
        .expect("search");
    let search_json: Value = serde_json::from_str(&search_out.stdout).expect("parse search");
    assert_eq!(search_json["count"], 1);
    let hit = &search_json["hits"][0];
    assert!(hit.get("content").is_none());
    assert!(hit.get("body").is_none());
    assert!(
        hit["citation"]
            .as_str()
            .is_some_and(|c| c.starts_with("[followup-note | Constellation Followup | "))
    );

    let read_out = read
        .execute(json!({ "ids": ["followup-note"] }), &ctx)
        .await
        .expect("read");
    let read_json: Value = serde_json::from_str(&read_out.stdout).expect("parse read");
    assert_eq!(read_json["count"], 1);
    assert!(
        read_json["notes"][0]["note"]["body"]
            .as_str()
            .is_some_and(|b| b.contains(&long_tail))
    );
    assert_eq!(
        read_json["notes"][0]["linked_neighbors"][0]["id"],
        "base-note"
    );
    assert_eq!(
        read_json["notes"][0]["linked_neighbors"][0]["title"],
        "Base Graph Spec"
    );

    let cmt_out = commitments
        .execute(json!({ "project": "proj-dh" }), &ctx)
        .await
        .expect("commitments");
    let cmt_json: Value = serde_json::from_str(&cmt_out.stdout).expect("parse commitments");
    assert_eq!(cmt_json["count"], 1);
    assert_eq!(
        cmt_json["commitments"][0]["text"],
        "Verify 60fps canvas animation"
    );
}
