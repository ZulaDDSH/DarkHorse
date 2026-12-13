#![forbid(unsafe_code)]
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use std::sync::Arc;

use agent_core::{
    ContextCompactor, HierarchyStore, JsonlSessionStore, MemoryStore, MockProvider,
    SaveMemoryRequest, StreamEvent, ToolRegistry,
};
use agent_harness::{
    ApprovalBroker, HarnessConfig, HarnessRuntime, PolicyEngine, SandboxPolicy,
    dispatch_request_async,
};
use agent_protocol::{
    CommitmentAction, CommitmentStatus, JsonRpcRequest, MemoryAskResult,
    MemoryCommitmentsListResult, MemoryCommitmentsUpdateResult, MemoryGraphResult, MemoryKind,
    MemoryOrganizeResult, MemoryScope, Project, RequestId, ThreadListParams, error_codes,
    methods::names,
};
use serde_json::json;
use tempfile::TempDir;

fn build_test_runtime(
    workspace: &TempDir,
    global_mem: &TempDir,
    hierarchy_dir: &TempDir,
    provider: MockProvider,
) -> Arc<HarnessRuntime> {
    let sessions = JsonlSessionStore::new(workspace.path().join(".sessions"));
    let policy = Arc::new(
        PolicyEngine::new(SandboxPolicy::workspace_default(
            workspace.path().to_path_buf(),
        ))
        .expect("policy"),
    );
    let approvals = Arc::new(ApprovalBroker::default());
    let tools = Arc::new(ToolRegistry::new());
    let config = HarnessConfig::new(workspace.path().to_path_buf(), "mock-fast");
    let mem_store = MemoryStore::new(
        global_mem.path().to_path_buf(),
        Some(workspace.path().join(".darkhorse").join("memory")),
    );
    let hierarchy = HierarchyStore::new(hierarchy_dir.path().to_path_buf());
    Arc::new(
        HarnessRuntime::new(
            Arc::new(provider),
            tools,
            policy,
            approvals,
            sessions,
            ContextCompactor::new(8000, 4),
            config,
        )
        .with_memory_store(mem_store)
        .with_hierarchy_store(hierarchy),
    )
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn cited_memory_ask_graph_organize_and_commitments_rpcs() {
    let workspace = TempDir::new().expect("ws");
    let global_mem = TempDir::new().expect("global mem");
    let hierarchy_dir = TempDir::new().expect("hierarchy");

    let provider = MockProvider::new(vec![vec![Ok(StreamEvent::TextDelta(
        "We chose Canvas 2D for 60fps rendering [canvas-choice | Canvas Decision | 2026-12-13]."
            .to_owned(),
    ))]]);
    let runtime = build_test_runtime(&workspace, &global_mem, &hierarchy_dir, provider);

    let project = Project::new("DarkHorse", workspace.path().to_string_lossy().into_owned());
    runtime
        .hierarchy()
        .expect("hierarchy")
        .store()
        .create_project(&project)
        .expect("create project");

    runtime
        .memory()
        .save(
            SaveMemoryRequest::new(
                MemoryScope::Project,
                "Canvas Decision",
                "Use HTML5 Canvas 2D for DarkHorse constellation graph.\n- [ ] Add 4 layout modes",
            )
            .with_id("canvas-choice")
            .with_kind(MemoryKind::Decision),
        )
        .expect("save memory");

    let ask_resp = dispatch_request_async(
        &runtime,
        JsonRpcRequest::new(
            RequestId::new("req-1"),
            names::MEMORY_ASK,
            Some(json!({ "question": "Why did we choose Canvas 2D?" })),
        ),
    )
    .await;
    assert!(ask_resp.error.is_none());
    let ask_res: MemoryAskResult =
        serde_json::from_value(ask_resp.result.expect("ask result")).expect("decode ask");
    assert!(ask_res.answer.contains("Canvas 2D"));
    assert_eq!(ask_res.citations.len(), 1);
    assert_eq!(ask_res.citations[0].note_id, "canvas-choice");

    let threads = runtime
        .list_threads(&ThreadListParams::default())
        .expect("list threads");
    assert_eq!(threads.len(), 0);

    let org_dry = dispatch_request_async(
        &runtime,
        JsonRpcRequest::new(
            RequestId::new("req-2"),
            names::MEMORY_ORGANIZE,
            Some(json!({ "apply": false })),
        ),
    )
    .await;
    let dry_res: MemoryOrganizeResult =
        serde_json::from_value(org_dry.result.expect("dry result")).expect("decode dry");
    assert!(!dry_res.applied);
    assert_eq!(dry_res.suggestions.len(), 1);
    assert_eq!(
        dry_res.suggestions[0].suggested_project_id,
        Some(project.id.clone())
    );

    let org_apply = dispatch_request_async(
        &runtime,
        JsonRpcRequest::new(
            RequestId::new("req-3"),
            names::MEMORY_ORGANIZE,
            Some(json!({ "apply": true })),
        ),
    )
    .await;
    let apply_res: MemoryOrganizeResult =
        serde_json::from_value(org_apply.result.expect("apply result")).expect("decode apply");
    assert!(apply_res.applied);
    assert!(apply_res.rollback_snapshot_id.is_some());

    let graph_resp = dispatch_request_async(
        &runtime,
        JsonRpcRequest::new(
            RequestId::new("req-4"),
            names::MEMORY_GRAPH,
            Some(json!({})),
        ),
    )
    .await;
    let graph_res: MemoryGraphResult =
        serde_json::from_value(graph_resp.result.expect("graph result")).expect("decode graph");
    assert_eq!(graph_res.snapshot.nodes.len(), 1);
    assert_eq!(
        graph_res.snapshot.nodes[0].project_name.as_deref(),
        Some("DarkHorse")
    );

    let cmt_list_resp = dispatch_request_async(
        &runtime,
        JsonRpcRequest::new(
            RequestId::new("req-5"),
            names::MEMORY_COMMITMENTS_LIST,
            Some(json!({})),
        ),
    )
    .await;
    let cmt_list: MemoryCommitmentsListResult =
        serde_json::from_value(cmt_list_resp.result.expect("cmt list")).expect("decode cmt list");
    assert_eq!(cmt_list.commitments.len(), 1);

    let cmt_upd_resp = dispatch_request_async(
        &runtime,
        JsonRpcRequest::new(
            RequestId::new("req-6"),
            names::MEMORY_COMMITMENTS_UPDATE,
            Some(json!({
                "id": cmt_list.commitments[0].id,
                "action": "done"
            })),
        ),
    )
    .await;
    let cmt_upd: MemoryCommitmentsUpdateResult =
        serde_json::from_value(cmt_upd_resp.result.expect("cmt upd")).expect("decode cmt upd");
    assert_eq!(cmt_upd.commitment.status, CommitmentStatus::Done);
    let _ = CommitmentAction::Done;
}

#[tokio::test]
async fn voice_ingest_returns_explicit_stt_not_configured_error() {
    let workspace = TempDir::new().expect("ws");
    let global_mem = TempDir::new().expect("global mem");
    let hierarchy_dir = TempDir::new().expect("hierarchy");
    let runtime = build_test_runtime(
        &workspace,
        &global_mem,
        &hierarchy_dir,
        MockProvider::new(vec![]),
    );

    let resp = dispatch_request_async(
        &runtime,
        JsonRpcRequest::new(
            RequestId::new("req-10"),
            names::MEMORY_VOICE_INGEST,
            Some(json!({ "audio_base64": "UklGRg==" })),
        ),
    )
    .await;

    let err = resp.error.expect("expected stt error");
    assert_eq!(err.code, error_codes::STT_NOT_CONFIGURED);
    assert_eq!(
        err.data
            .as_ref()
            .and_then(|d| d.get("error_kind"))
            .and_then(|v| v.as_str()),
        Some("stt_not_configured")
    );
}

#[tokio::test]
async fn organize_use_llm_classifies_uncategorized_notes_into_real_projects() {
    let workspace = TempDir::new().expect("ws");
    let global_mem = TempDir::new().expect("global mem");
    let hierarchy_dir = TempDir::new().expect("hierarchy");
    let project = Project::new("Zephyr", workspace.path().to_string_lossy().into_owned());
    let pid_str = project.id.as_str().to_owned();

    let llm_json = json!([
        {
            "note_id": "ambiguous-1",
            "project_id": pid_str,
            "topic": "perf",
            "reason": "matches telemetry latency goals"
        },
        {
            "note_id": "ambiguous-2",
            "project_id": "nonexistent-proj",
            "topic": null,
            "reason": "hallucinated"
        }
    ])
    .to_string();

    let runtime = build_test_runtime(
        &workspace,
        &global_mem,
        &hierarchy_dir,
        MockProvider::new(vec![vec![Ok(StreamEvent::TextDelta(llm_json))]]),
    );
    runtime
        .hierarchy()
        .expect("hierarchy")
        .store()
        .create_project(&project)
        .expect("create project");

    runtime
        .memory()
        .save(
            SaveMemoryRequest::new(
                MemoryScope::Global,
                "Latency Budget",
                "Keep p99 under 40ms across frames.",
            )
            .with_id("ambiguous-1"),
        )
        .expect("save ambiguous-1");

    runtime
        .memory()
        .save(
            SaveMemoryRequest::new(MemoryScope::Global, "Unrelated", "Grocery list for dinner.")
                .with_id("ambiguous-2"),
        )
        .expect("save ambiguous-2");

    let resp = dispatch_request_async(
        &runtime,
        JsonRpcRequest::new(
            RequestId::new("req-llm-org"),
            names::MEMORY_ORGANIZE,
            Some(json!({ "apply": false, "use_llm": true })),
        ),
    )
    .await;
    assert!(resp.error.is_none());
    let result: MemoryOrganizeResult =
        serde_json::from_value(resp.result.expect("org result")).expect("decode org");
    assert_eq!(result.suggestions.len(), 1);
    assert_eq!(result.suggestions[0].note_id, "ambiguous-1");
    assert_eq!(result.suggestions[0].suggested_project_id, Some(project.id));
    assert_eq!(
        result.suggestions[0].suggested_topic.as_deref(),
        Some("perf")
    );
}
