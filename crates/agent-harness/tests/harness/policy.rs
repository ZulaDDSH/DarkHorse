use std::fs;
use std::path::Path;
use std::sync::Arc;

use agent_core::{ContextCompactor, JsonlSessionStore, MockProvider, ToolRegistry};
use agent_harness::{
    HarnessConfig, HarnessError, HarnessRuntime, PolicyDecision, PolicyEngine, SandboxPolicy,
};
use agent_protocol::{ApprovalKind, ItemId, ThreadId, TurnId};
use serde_json::json;
use tempfile::tempdir;

use crate::common::{NamedStubTool, TestResult};

#[test]
fn policy_blocks_path_traversal_and_enforces_read_only() -> TestResult {
    let outer = tempdir()?;
    let workspace = outer.path().join("workspace");
    fs::create_dir_all(&workspace)?;
    let outside_file = outer.path().join("secret.txt");
    fs::write(&outside_file, "top-secret")?;

    let engine = PolicyEngine::new(SandboxPolicy::workspace_default(workspace.clone()))?;

    assert!(matches!(
        engine.evaluate_file_read(Path::new("nested/file.rs")),
        PolicyDecision::Allow
    ));
    assert!(matches!(
        engine.evaluate_file_read(&outside_file),
        PolicyDecision::Deny { .. }
    ));
    assert!(matches!(
        engine.evaluate_file_write(Path::new("../escape.txt")),
        PolicyDecision::Deny { .. }
    ));
    assert!(matches!(
        engine.evaluate_file_write(Path::new("subdir/new_file.rs")),
        PolicyDecision::RequireApproval {
            kind: ApprovalKind::FileWrite,
            ..
        }
    ));
    assert!(matches!(
        engine.evaluate_network("https://example.com"),
        PolicyDecision::Deny { .. }
    ));
    assert!(matches!(
        engine.evaluate_shell("rm -rf /"),
        PolicyDecision::Deny { .. }
    ));

    let mut ro_policy = SandboxPolicy::workspace_default(workspace);
    ro_policy.read_only = true;
    ro_policy.allowed_commands = vec!["git status".to_owned()];
    let ro_engine = PolicyEngine::new(ro_policy)?;

    assert!(matches!(
        ro_engine.evaluate_file_write(Path::new("inside.txt")),
        PolicyDecision::Deny { .. }
    ));
    assert!(matches!(
        ro_engine.evaluate_shell("cargo build"),
        PolicyDecision::Deny { .. }
    ));
    assert!(matches!(
        ro_engine.evaluate_shell("git status"),
        PolicyDecision::Allow
    ));

    Ok(())
}

#[tokio::test]
async fn memory_tools_route_through_policy_engine() -> TestResult {
    let dir = tempdir()?;
    let workspace = dir.path().join("ws");
    fs::create_dir_all(&workspace)?;

    let mut registry = ToolRegistry::new();
    for tool_name in [
        "memory_search",
        "memory_save",
        "memory_delete",
        "memory_pin",
    ] {
        registry.register(Arc::new(NamedStubTool { tool_name }));
    }
    let tools = Arc::new(registry);

    let writable_policy = Arc::new(PolicyEngine::new(SandboxPolicy::workspace_default(
        workspace.clone(),
    ))?);
    let writable_rt = HarnessRuntime::new(
        Arc::new(MockProvider::new(Vec::new())),
        Arc::clone(&tools),
        writable_policy,
        Arc::new(agent_harness::ApprovalBroker::default()),
        JsonlSessionStore::new(dir.path().join("sessions-rw")),
        ContextCompactor::new(64_000, 4),
        HarnessConfig::new(workspace.clone(), "mock-model"),
    );

    let tid = ThreadId::new_v4();
    let turn_id = TurnId::new_v4();
    for tool_name in [
        "memory_search",
        "memory_save",
        "memory_delete",
        "memory_pin",
    ] {
        let out = writable_rt
            .execute_tool_with_policy(&tid, &turn_id, &ItemId::new_v4(), tool_name, json!({}))
            .await?;
        assert_eq!(out.stdout, format!("ok:{tool_name}"));
    }

    let mut ro_sandbox = SandboxPolicy::workspace_default(workspace.clone());
    ro_sandbox.read_only = true;
    let ro_policy = Arc::new(PolicyEngine::new(ro_sandbox)?);
    let ro_rt = HarnessRuntime::new(
        Arc::new(MockProvider::new(Vec::new())),
        tools,
        ro_policy,
        Arc::new(agent_harness::ApprovalBroker::default()),
        JsonlSessionStore::new(dir.path().join("sessions-ro")),
        ContextCompactor::new(64_000, 4),
        HarnessConfig::new(workspace, "mock-model"),
    );

    let search_out = ro_rt
        .execute_tool_with_policy(
            &tid,
            &turn_id,
            &ItemId::new_v4(),
            "memory_search",
            json!({}),
        )
        .await?;
    assert_eq!(search_out.stdout, "ok:memory_search");

    for mutating in ["memory_save", "memory_delete", "memory_pin"] {
        let err = ro_rt
            .execute_tool_with_policy(&tid, &turn_id, &ItemId::new_v4(), mutating, json!({}))
            .await;
        assert!(matches!(err, Err(HarnessError::PolicyDenied { .. })));
    }

    Ok(())
}
