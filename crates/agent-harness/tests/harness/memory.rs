use std::fs;
use std::sync::Arc;

use agent_core::{
    ContextCompactor, DEFAULT_MAX_CONTENT_BYTES, DEFAULT_MAX_SNIPPET_BYTES, JsonlSessionStore,
    MemoryStore, MockProvider, SaveMemoryRequest, StreamEvent, ToolRegistry,
};
use agent_harness::{ApprovalBroker, HarnessConfig, HarnessRuntime, PolicyEngine, SandboxPolicy};
use agent_protocol::methods::names;
use agent_protocol::{
    JsonRpcRequest, MemoryDeleteResult, MemoryListResult, MemoryPinResult, MemorySaveResult,
    MemoryScope, MemorySearchResult, RequestId, ThreadCreateParams, TurnId,
};
use serde_json::json;
use tempfile::tempdir;

use crate::common::TestResult;

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn memory_rpcs_round_trip_and_typed_errors() -> TestResult {
    let dir = tempdir()?;
    let workspace = dir.path().join("ws");
    let global_mem = dir.path().join("global-memory");
    let project_mem = workspace.join(".darkhorse").join("memory");
    fs::create_dir_all(&workspace)?;

    let policy = Arc::new(PolicyEngine::new(SandboxPolicy::workspace_default(
        workspace.clone(),
    ))?);
    let runtime = Arc::new(
        HarnessRuntime::new(
            Arc::new(MockProvider::new(Vec::new())),
            Arc::new(ToolRegistry::new()),
            policy,
            Arc::new(ApprovalBroker::default()),
            JsonlSessionStore::new(dir.path().join("sessions")),
            ContextCompactor::new(64_000, 4),
            HarnessConfig::new(workspace, "mock-model"),
        )
        .with_memory_store(MemoryStore::new(global_mem, Some(project_mem))),
    );

    let save_global = agent_harness::dispatch_request(
        &runtime,
        JsonRpcRequest::new(
            RequestId::new("mem-1"),
            names::MEMORY_SAVE,
            Some(json!({
                "id": "global-style",
                "scope": "global",
                "title": "Coding Preferences",
                "content": "Prefer concise Rust functions with typed errors.",
                "tags": ["style", "rust"],
                "pinned": true
            })),
        ),
    );
    assert!(!save_global.is_error());
    let global_res: MemorySaveResult =
        serde_json::from_value(save_global.result.ok_or("missing save_global result")?)?;
    assert_eq!(global_res.entry.id, "global-style");
    assert_eq!(global_res.entry.scope, MemoryScope::Global);
    assert!(global_res.entry.pinned);

    let save_proj = agent_harness::dispatch_request(
        &runtime,
        JsonRpcRequest::new(
            RequestId::new("mem-2"),
            names::MEMORY_SAVE,
            Some(json!({
                "id": "deploy-checklist",
                "scope": "project",
                "title": "Release Runbook",
                "content": "Run canary smoke tests before production rollout.",
                "tags": ["ops"],
                "pinned": false
            })),
        ),
    );
    assert!(!save_proj.is_error());

    let list_pinned = agent_harness::dispatch_request(
        &runtime,
        JsonRpcRequest::new(
            RequestId::new("mem-3"),
            names::MEMORY_LIST,
            Some(json!({ "pinned_only": true })),
        ),
    );
    assert!(!list_pinned.is_error());
    let listed_pinned: MemoryListResult =
        serde_json::from_value(list_pinned.result.ok_or("missing list_pinned result")?)?;
    assert_eq!(listed_pinned.entries.len(), 1);
    assert_eq!(listed_pinned.entries[0].id, "global-style");

    let search_resp = agent_harness::dispatch_request(
        &runtime,
        JsonRpcRequest::new(
            RequestId::new("mem-4"),
            names::MEMORY_SEARCH,
            Some(json!({ "query": "canary rollout", "scope": "project", "limit": 5 })),
        ),
    );
    assert!(!search_resp.is_error());
    let search_res: MemorySearchResult =
        serde_json::from_value(search_resp.result.ok_or("missing search result")?)?;
    assert_eq!(search_res.hits.len(), 1);
    assert_eq!(search_res.hits[0].entry.id, "deploy-checklist");

    let pin_resp = agent_harness::dispatch_request(
        &runtime,
        JsonRpcRequest::new(
            RequestId::new("mem-5"),
            names::MEMORY_PIN,
            Some(json!({ "id": "deploy-checklist", "scope": "project", "pinned": true })),
        ),
    );
    assert!(!pin_resp.is_error());
    let pin_res: MemoryPinResult =
        serde_json::from_value(pin_resp.result.ok_or("missing pin result")?)?;
    assert!(pin_res.entry.pinned);

    let missing_pin = agent_harness::dispatch_request(
        &runtime,
        JsonRpcRequest::new(
            RequestId::new("mem-6"),
            names::MEMORY_PIN,
            Some(json!({ "id": "nonexistent-id", "scope": "project", "pinned": true })),
        ),
    );
    assert!(missing_pin.is_error());

    let del_resp = agent_harness::dispatch_request(
        &runtime,
        JsonRpcRequest::new(
            RequestId::new("mem-7"),
            names::MEMORY_DELETE,
            Some(json!({ "id": "deploy-checklist", "scope": "project" })),
        ),
    );
    assert!(!del_resp.is_error());
    let del_res: MemoryDeleteResult =
        serde_json::from_value(del_resp.result.ok_or("missing delete result")?)?;
    assert!(del_res.deleted);

    let invalid_id_save = agent_harness::dispatch_request(
        &runtime,
        JsonRpcRequest::new(
            RequestId::new("mem-8"),
            names::MEMORY_SAVE,
            Some(json!({
                "id": "../escape",
                "scope": "project",
                "title": "Bad",
                "content": "Should fail"
            })),
        ),
    );
    assert!(invalid_id_save.is_error());

    Ok(())
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn pinned_only_static_prefix_injection_is_deterministic_and_budget_capped() -> TestResult {
    let dir = tempdir()?;
    let workspace = dir.path().join("ws");
    let global_mem = dir.path().join("global-memory");
    let project_mem = workspace.join(".darkhorse").join("memory");
    fs::create_dir_all(&workspace)?;

    let budget_bytes = 220;
    let store = MemoryStore::new(global_mem, Some(project_mem)).with_limits(
        DEFAULT_MAX_CONTENT_BYTES,
        DEFAULT_MAX_SNIPPET_BYTES,
        budget_bytes,
    );

    store.save(
        SaveMemoryRequest::new(
            MemoryScope::Global,
            "Global Rule",
            "Always keep prompts cache-safe.",
        )
        .with_id("a-global")
        .with_pinned(true),
    )?;
    store.save(
        SaveMemoryRequest::new(
            MemoryScope::Project,
            "Project Convention",
            "Run cargo fmt and clippy before merge. ".repeat(10),
        )
        .with_id("b-project")
        .with_pinned(true),
    )?;
    store.save(
        SaveMemoryRequest::new(
            MemoryScope::Project,
            "Situational Note",
            "UNPINNED_SECRET_TOKEN_NEVER_IN_SYSTEM_PROMPT",
        )
        .with_id("c-situational")
        .with_pinned(false),
    )?;

    let provider = Arc::new(MockProvider::new(vec![
        vec![
            Ok(StreamEvent::TextDelta("Turn 1".to_owned())),
            Ok(StreamEvent::Finished {
                stop_reason: Some("stop".to_owned()),
            }),
        ],
        vec![
            Ok(StreamEvent::TextDelta("Turn 2".to_owned())),
            Ok(StreamEvent::Finished {
                stop_reason: Some("stop".to_owned()),
            }),
        ],
    ]));

    let policy = Arc::new(PolicyEngine::new(SandboxPolicy::workspace_default(
        workspace.clone(),
    ))?);
    let runtime = HarnessRuntime::new(
        provider.clone(),
        Arc::new(ToolRegistry::new()),
        policy,
        Arc::new(ApprovalBroker::default()),
        JsonlSessionStore::new(dir.path().join("sessions")),
        ContextCompactor::new(64_000, 4),
        HarnessConfig::new(workspace, "mock-model"),
    )
    .with_memory_store(store);

    let thread = runtime.create_thread(ThreadCreateParams {
        title: Some("Pinned Prefix".to_owned()),
        workspace_dir: None,
        model: None,
    })?;

    runtime
        .run_turn(
            &thread.thread_id,
            &TurnId::new_v4(),
            "First question".to_owned(),
            None,
        )
        .await?;
    runtime
        .run_turn(
            &thread.thread_id,
            &TurnId::new_v4(),
            "Second question".to_owned(),
            None,
        )
        .await?;

    let recorded = provider.recorded_requests().await;
    assert_eq!(recorded.len(), 2);
    let sys_1 = recorded[0]
        .system
        .as_deref()
        .ok_or("expected pinned memory system prefix on turn 1")?;
    let sys_2 = recorded[1]
        .system
        .as_deref()
        .ok_or("expected pinned memory system prefix on turn 2")?;

    assert_eq!(sys_1, sys_2);
    assert!(sys_1.contains("## Pinned Memory"));
    assert!(sys_1.contains("Global Rule"));
    assert!(!sys_1.contains("UNPINNED_SECRET_TOKEN_NEVER_IN_SYSTEM_PROMPT"));
    assert!(sys_1.len() <= budget_bytes);

    Ok(())
}
