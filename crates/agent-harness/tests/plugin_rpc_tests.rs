use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use agent_core::{ContextCompactor, JsonlSessionStore, MockProvider, PluginStore, ToolRegistry};
use agent_harness::{
    ApprovalBroker, HarnessConfig, HarnessRuntime, PolicyEngine, SandboxPolicy, dispatch_request,
};
use agent_protocol::{
    JsonRpcRequest, PluginInstallResult, PluginListAvailableResult, PluginListInstalledResult,
    PluginRegistrySyncResult, PluginSetEnabledResult, PluginUninstallResult, RequestId, methods,
};
use serde_json::json;
use tempfile::TempDir;

fn run_git(dir: &Path, args: &[&str]) -> Result<(), Box<dyn std::error::Error>> {
    let output = Command::new("git").current_dir(dir).args(args).output()?;
    if !output.status.success() {
        return Err(format!(
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    Ok(())
}

fn seed_registry() -> Result<TempDir, Box<dyn std::error::Error>> {
    let repo = TempDir::new()?;
    run_git(repo.path(), &["init", "-b", "main"])?;
    run_git(repo.path(), &["config", "user.email", "test@darkhorse.dev"])?;
    run_git(repo.path(), &["config", "user.name", "DarkHorse Test"])?;
    run_git(repo.path(), &["config", "commit.gpgsign", "false"])?;
    run_git(repo.path(), &["config", "core.autocrlf", "false"])?;

    let pack_dir = repo.path().join("plugins/rust-pack");
    fs::create_dir_all(pack_dir.join("instructions"))?;
    fs::write(
        pack_dir.join("plugin.toml"),
        r#"
schema_version = 1
id = "darkhorse.rust-pack"
name = "Rust Pack"
version = "0.1.0"
kind = "skill_pack"
description = "Rust guidelines"
author = "DarkHorse"
license = "MIT"
min_darkhorse_version = "0.1.0"
tags = ["rust"]

[skill_pack]
instructions = ["instructions/02.md", "instructions/01.md"]
templates = []
"#,
    )?;
    fs::write(pack_dir.join("instructions/01.md"), "First rule.")?;
    fs::write(pack_dir.join("instructions/02.md"), "Second rule.")?;

    let wasm_dir = repo.path().join("plugins/wasm-tool");
    fs::create_dir_all(&wasm_dir)?;
    fs::write(
        wasm_dir.join("plugin.toml"),
        r#"
schema_version = 1
id = "example.wasm-tool"
name = "WASM Tool"
version = "0.1.0"
kind = "wasm_tool"
description = "Future WASM tool"
author = "Example"
license = "MIT"
min_darkhorse_version = "0.1.0"
"#,
    )?;

    run_git(repo.path(), &["add", "."])?;
    run_git(repo.path(), &["commit", "-m", "seed"])?;
    Ok(repo)
}

fn build_test_runtime(
    workspace: &Path,
    sessions_dir: &Path,
    plugin_home: &Path,
) -> Result<Arc<HarnessRuntime>, Box<dyn std::error::Error>> {
    Ok(Arc::new(
        HarnessRuntime::new(
            Arc::new(MockProvider::new(Vec::new())),
            Arc::new(ToolRegistry::new()),
            Arc::new(PolicyEngine::new(SandboxPolicy::workspace_default(
                workspace.to_path_buf(),
            ))?),
            Arc::new(ApprovalBroker::new(Duration::from_secs(5))),
            JsonlSessionStore::new(sessions_dir.to_path_buf()),
            ContextCompactor::new(8192, 4),
            HarnessConfig::new(workspace.to_path_buf(), "mock-model"),
        )
        .with_plugin_store(PluginStore::new(plugin_home.to_path_buf())),
    ))
}

#[test]
fn harness_plugin_rpc_lifecycle_and_deterministic_prompt_prefix()
-> Result<(), Box<dyn std::error::Error>> {
    let remote = seed_registry()?;
    let workspace = TempDir::new()?;
    let sessions_dir = TempDir::new()?;
    let plugin_home = TempDir::new()?;
    let runtime = build_test_runtime(workspace.path(), sessions_dir.path(), plugin_home.path())?;

    let sync_resp = dispatch_request(
        &runtime,
        JsonRpcRequest::new(
            RequestId::new("1"),
            methods::names::PLUGIN_REGISTRY_SYNC,
            Some(json!({ "registry_url": remote.path().to_string_lossy() })),
        ),
    );
    let sync: PluginRegistrySyncResult =
        serde_json::from_value(sync_resp.result.ok_or("missing sync result")?)?;
    assert_eq!(sync.plugin_count, 2);

    let avail_resp = dispatch_request(
        &runtime,
        JsonRpcRequest::new(
            RequestId::new("2"),
            methods::names::PLUGIN_LIST_AVAILABLE,
            Some(json!({})),
        ),
    );
    let avail: PluginListAvailableResult =
        serde_json::from_value(avail_resp.result.ok_or("missing available result")?)?;
    let avail_ids: Vec<&str> = avail
        .plugins
        .iter()
        .map(|p| p.manifest.id.as_str())
        .collect();
    assert!(avail_ids.contains(&"example.wasm-tool") && avail_ids.contains(&"darkhorse.rust-pack"));

    let wasm_resp = dispatch_request(
        &runtime,
        JsonRpcRequest::new(
            RequestId::new("3"),
            methods::names::PLUGIN_INSTALL,
            Some(json!({ "plugin_id": "example.wasm-tool" })),
        ),
    );
    let wasm_err = wasm_resp.error.ok_or("expected error for wasm_tool")?;
    assert!(wasm_err.message.contains("not yet supported"));

    let install_resp = dispatch_request(
        &runtime,
        JsonRpcRequest::new(
            RequestId::new("4"),
            methods::names::PLUGIN_INSTALL,
            Some(json!({ "plugin_id": "darkhorse.rust-pack" })),
        ),
    );
    let installed: PluginInstallResult =
        serde_json::from_value(install_resp.result.ok_or("missing install result")?)?;
    assert_eq!(installed.plugin.manifest.id, "darkhorse.rust-pack");
    assert!(installed.plugin.enabled);

    let prompt = runtime
        .build_static_system_prompt()?
        .ok_or("expected non-empty static system prompt")?;
    let first_idx = prompt.find("First rule.").ok_or("missing first rule")?;
    let second_idx = prompt.find("Second rule.").ok_or("missing second rule")?;
    assert!(first_idx < second_idx);

    let toggle_resp = dispatch_request(
        &runtime,
        JsonRpcRequest::new(
            RequestId::new("5"),
            methods::names::PLUGIN_SET_ENABLED,
            Some(json!({ "plugin_id": "darkhorse.rust-pack", "enabled": false })),
        ),
    );
    let toggled: PluginSetEnabledResult =
        serde_json::from_value(toggle_resp.result.ok_or("missing toggle result")?)?;
    assert!(!toggled.plugin.enabled);
    assert!(runtime.build_static_system_prompt()?.is_none());

    let inst_resp = dispatch_request(
        &runtime,
        JsonRpcRequest::new(
            RequestId::new("6"),
            methods::names::PLUGIN_LIST_INSTALLED,
            Some(json!({ "include_disabled": true })),
        ),
    );
    let list: PluginListInstalledResult =
        serde_json::from_value(inst_resp.result.ok_or("missing installed result")?)?;
    assert_eq!(list.plugins.len(), 1);

    let uninst_resp = dispatch_request(
        &runtime,
        JsonRpcRequest::new(
            RequestId::new("7"),
            methods::names::PLUGIN_UNINSTALL,
            Some(json!({ "plugin_id": "darkhorse.rust-pack" })),
        ),
    );
    let uninst: PluginUninstallResult =
        serde_json::from_value(uninst_resp.result.ok_or("missing uninstall result")?)?;
    assert!(uninst.removed);
    Ok(())
}
