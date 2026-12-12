use std::fmt::Debug;

use agent_protocol::{
    InstalledPluginInfo, McpBundleSpec, PLUGIN_SCHEMA_VERSION_V1, PluginCapabilities,
    PluginInstallParams, PluginInstallResult, PluginKind, PluginListAvailableParams,
    PluginListAvailableResult, PluginListInstalledParams, PluginListInstalledResult,
    PluginManifest, PluginMcpTransport, PluginRegistrySyncParams, PluginRegistrySyncResult,
    PluginSetEnabledParams, PluginSetEnabledResult, PluginUninstallParams, PluginUninstallResult,
    RegistryPluginEntry, SkillPackSpec, methods,
};
use chrono::Utc;
use serde::Serialize;
use serde::de::DeserializeOwned;

fn round_trip<T>(value: &T) -> Result<T, serde_json::Error>
where
    T: Serialize + DeserializeOwned + PartialEq + Debug,
{
    let json = serde_json::to_string(value)?;
    serde_json::from_str(&json)
}

fn sample_mcp_manifest() -> PluginManifest {
    PluginManifest {
        schema_version: PLUGIN_SCHEMA_VERSION_V1,
        id: "zuladdsh.postgres-inspector".to_string(),
        name: "Postgres Inspector".to_string(),
        version: "0.1.0".to_string(),
        kind: PluginKind::McpBundle,
        description: "Inspect PostgreSQL schemas and explain plans".to_string(),
        author: "ZulaDDSH".to_string(),
        license: "MIT".to_string(),
        homepage: Some("https://github.com/ZulaDDSH/postgres-inspector".to_string()),
        min_darkhorse_version: "0.1.0".to_string(),
        tags: vec!["database".to_string(), "postgres".to_string()],
        capabilities: PluginCapabilities {
            fs_read: vec!["./migrations".to_string()],
            fs_write: Vec::new(),
            network_hosts: vec!["localhost:5432".to_string()],
            shell: false,
            env_vars: vec!["DATABASE_URL".to_string()],
        },
        skill_pack: None,
        mcp_bundle: Some(McpBundleSpec {
            command: "npx".to_string(),
            args: vec![
                "-y".to_string(),
                "@modelcontextprotocol/server-postgres".to_string(),
            ],
            transport: PluginMcpTransport::Stdio,
        }),
    }
}

#[test]
fn plugin_manifest_json_round_trip_preserves_all_fields() -> Result<(), serde_json::Error> {
    let manifest = sample_mcp_manifest();
    let json = serde_json::to_string(&manifest)?;
    let decoded: PluginManifest = serde_json::from_str(&json)?;
    assert_eq!(decoded, manifest);
    assert!(json.contains("\"kind\":\"mcp_bundle\""));
    assert!(json.contains("\"transport\":\"stdio\""));
    Ok(())
}

#[test]
fn plugin_skill_pack_and_wasm_kind_round_trip() -> Result<(), serde_json::Error> {
    let manifest = PluginManifest {
        schema_version: PLUGIN_SCHEMA_VERSION_V1,
        id: "darkhorse.rust-review".to_string(),
        name: "Rust Review Pack".to_string(),
        version: "1.0.0".to_string(),
        kind: PluginKind::SkillPack,
        description: "Checklist for Rust code reviews".to_string(),
        author: "DarkHorse".to_string(),
        license: "MIT".to_string(),
        homepage: None,
        min_darkhorse_version: "0.1.0".to_string(),
        tags: vec!["rust".to_string()],
        capabilities: PluginCapabilities::default(),
        skill_pack: Some(SkillPackSpec {
            instructions: vec!["instructions/review.md".to_string()],
            templates: vec!["templates/report.md".to_string()],
        }),
        mcp_bundle: None,
    };

    let json = serde_json::to_string(&manifest)?;
    let decoded: PluginManifest = serde_json::from_str(&json)?;
    assert_eq!(decoded, manifest);
    assert!(json.contains("\"kind\":\"skill_pack\""));

    let wasm_json = serde_json::to_string(&PluginKind::WasmTool)?;
    assert_eq!(wasm_json, "\"wasm_tool\"");
    let wasm_decoded: PluginKind = serde_json::from_str(&wasm_json)?;
    assert_eq!(wasm_decoded, PluginKind::WasmTool);
    Ok(())
}

#[test]
fn plugin_rpc_payloads_and_method_names_round_trip() -> Result<(), serde_json::Error> {
    assert_eq!(methods::names::PLUGIN_REGISTRY_SYNC, "plugin/registry_sync");
    assert_eq!(
        methods::names::PLUGIN_LIST_AVAILABLE,
        "plugin/list_available"
    );
    assert_eq!(
        methods::names::PLUGIN_LIST_INSTALLED,
        "plugin/list_installed"
    );
    assert_eq!(methods::names::PLUGIN_INSTALL, "plugin/install");
    assert_eq!(methods::names::PLUGIN_UNINSTALL, "plugin/uninstall");
    assert_eq!(methods::names::PLUGIN_SET_ENABLED, "plugin/set_enabled");

    let now = Utc::now();
    let manifest = sample_mcp_manifest();
    let installed = InstalledPluginInfo {
        manifest: manifest.clone(),
        enabled: true,
        install_dir: "/home/user/.darkhorse/plugins/zuladdsh.postgres-inspector".to_string(),
        installed_at: now,
        source_registry: Some("https://github.com/ZulaDDSH/darkhorse-plugins".to_string()),
    };

    let sync_params = PluginRegistrySyncParams {
        registry_url: Some("https://github.com/ZulaDDSH/darkhorse-plugins".to_string()),
    };
    let sync_result = PluginRegistrySyncResult {
        registry_url: "https://github.com/ZulaDDSH/darkhorse-plugins".to_string(),
        plugin_count: 1,
        synced_at: now,
    };
    let avail_params = PluginListAvailableParams {
        kind: Some(PluginKind::McpBundle),
        query: Some("postgres".to_string()),
    };
    let avail_result = PluginListAvailableResult {
        plugins: vec![RegistryPluginEntry {
            manifest,
            relative_path: "plugins/postgres-inspector".to_string(),
            installed: true,
            enabled: true,
        }],
    };
    let inst_params = PluginListInstalledParams {
        include_disabled: true,
    };
    let inst_result = PluginListInstalledResult {
        plugins: vec![installed.clone()],
    };
    let install_params = PluginInstallParams {
        plugin_id: "zuladdsh.postgres-inspector".to_string(),
    };
    let install_result = PluginInstallResult {
        plugin: installed.clone(),
    };
    let uninstall_params = PluginUninstallParams {
        plugin_id: "zuladdsh.postgres-inspector".to_string(),
    };
    let uninstall_result = PluginUninstallResult {
        plugin_id: "zuladdsh.postgres-inspector".to_string(),
        removed: true,
    };
    let toggle_params = PluginSetEnabledParams {
        plugin_id: "zuladdsh.postgres-inspector".to_string(),
        enabled: false,
    };
    let toggle_result = PluginSetEnabledResult { plugin: installed };

    assert_eq!(round_trip(&sync_params)?, sync_params);
    assert_eq!(round_trip(&sync_result)?, sync_result);
    assert_eq!(round_trip(&avail_params)?, avail_params);
    assert_eq!(round_trip(&avail_result)?, avail_result);
    assert_eq!(round_trip(&inst_params)?, inst_params);
    assert_eq!(round_trip(&inst_result)?, inst_result);
    assert_eq!(round_trip(&install_params)?, install_params);
    assert_eq!(round_trip(&install_result)?, install_result);
    assert_eq!(round_trip(&uninstall_params)?, uninstall_params);
    assert_eq!(round_trip(&uninstall_result)?, uninstall_result);
    assert_eq!(round_trip(&toggle_params)?, toggle_params);
    assert_eq!(round_trip(&toggle_result)?, toggle_result);
    Ok(())
}
