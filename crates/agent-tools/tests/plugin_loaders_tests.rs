use std::collections::HashMap;
use std::fs;

use agent_core::PluginError;
use agent_protocol::{
    InstalledPluginInfo, McpBundleSpec, McpTransport, PLUGIN_SCHEMA_VERSION_V1, PluginCapabilities,
    PluginKind, PluginManifest, PluginMcpTransport, SkillPackSpec,
};
use agent_tools::{
    ToolsError, load_enabled_mcp_bundles_with_env, load_enabled_skill_packs,
    load_mcp_bundle_config, render_skill_pack_prompt_prefix,
};
use chrono::Utc;
use tempfile::TempDir;

fn make_skill_pack(
    id: &str,
    dir: &str,
    instructions: Vec<&str>,
    enabled: bool,
) -> InstalledPluginInfo {
    InstalledPluginInfo {
        manifest: PluginManifest {
            schema_version: PLUGIN_SCHEMA_VERSION_V1,
            id: id.to_string(),
            name: id.to_string(),
            version: "0.1.0".to_string(),
            kind: PluginKind::SkillPack,
            description: "Skill pack".to_string(),
            author: "Test".to_string(),
            license: "MIT".to_string(),
            homepage: None,
            min_darkhorse_version: "0.1.0".to_string(),
            tags: Vec::new(),
            capabilities: PluginCapabilities::default(),
            skill_pack: Some(SkillPackSpec {
                instructions: instructions.into_iter().map(str::to_owned).collect(),
                templates: Vec::new(),
            }),
            mcp_bundle: None,
        },
        enabled,
        install_dir: dir.to_string(),
        installed_at: Utc::now(),
        source_registry: None,
    }
}

#[test]
fn skill_pack_loader_sorts_deterministically_and_blocks_traversal()
-> Result<(), Box<dyn std::error::Error>> {
    let root = TempDir::new()?;
    let dir_a = root.path().join("alpha");
    let dir_b = root.path().join("beta");
    fs::create_dir_all(dir_a.join("instructions"))?;
    fs::create_dir_all(dir_b.join("instructions"))?;
    fs::write(dir_a.join("instructions/z.md"), "Alpha Z")?;
    fs::write(dir_a.join("instructions/a.md"), "Alpha A")?;
    fs::write(dir_b.join("instructions/m.md"), "Beta M")?;

    let installed = vec![
        make_skill_pack(
            "z.beta",
            &dir_b.to_string_lossy(),
            vec!["instructions/m.md"],
            true,
        ),
        make_skill_pack(
            "a.alpha",
            &dir_a.to_string_lossy(),
            vec!["instructions/z.md", "instructions/a.md"],
            true,
        ),
        make_skill_pack(
            "b.disabled",
            &dir_b.to_string_lossy(),
            vec!["instructions/m.md"],
            false,
        ),
    ];

    let packs = load_enabled_skill_packs(&installed)?;
    assert_eq!(packs.len(), 2);
    assert_eq!(packs[0].plugin_id, "a.alpha");
    assert_eq!(packs[1].plugin_id, "z.beta");

    let prefix = render_skill_pack_prompt_prefix(&packs);
    let idx_a = prefix.find("Alpha A").ok_or("missing Alpha A")?;
    let idx_z = prefix.find("Alpha Z").ok_or("missing Alpha Z")?;
    let idx_b = prefix.find("Beta M").ok_or("missing Beta M")?;
    assert!(idx_a < idx_z && idx_z < idx_b);

    let traversal = vec![make_skill_pack(
        "evil.pack",
        &dir_a.to_string_lossy(),
        vec!["../beta/instructions/m.md"],
        true,
    )];
    let err = load_enabled_skill_packs(&traversal);
    assert!(matches!(
        err,
        Err(ToolsError::Plugin(PluginError::PathTraversal { .. }))
    ));
    Ok(())
}

#[test]
fn mcp_bundle_loader_converts_stdio_http_and_rejects_wasm() -> Result<(), Box<dyn std::error::Error>>
{
    let stdio_plugin = InstalledPluginInfo {
        manifest: PluginManifest {
            schema_version: PLUGIN_SCHEMA_VERSION_V1,
            id: "zuladdsh.postgres-inspector".to_string(),
            name: "Postgres Inspector".to_string(),
            version: "0.1.0".to_string(),
            kind: PluginKind::McpBundle,
            description: "Inspect PG".to_string(),
            author: "ZulaDDSH".to_string(),
            license: "MIT".to_string(),
            homepage: None,
            min_darkhorse_version: "0.1.0".to_string(),
            tags: vec!["postgres".to_string()],
            capabilities: PluginCapabilities {
                env_vars: vec!["DATABASE_URL".to_string()],
                ..PluginCapabilities::default()
            },
            skill_pack: None,
            mcp_bundle: Some(McpBundleSpec {
                command: "npx".to_string(),
                args: vec!["-y".to_string(), "@mcp/postgres".to_string()],
                transport: PluginMcpTransport::Stdio,
            }),
        },
        enabled: true,
        install_dir: "/tmp/pg".to_string(),
        installed_at: Utc::now(),
        source_registry: None,
    };

    let mut env_map = HashMap::new();
    env_map.insert(
        "DATABASE_URL".to_string(),
        "postgres://localhost:5432/app".to_string(),
    );
    env_map.insert(
        "SECRET_UNDECLARED".to_string(),
        "should-not-leak".to_string(),
    );

    let configs = load_enabled_mcp_bundles_with_env(&[stdio_plugin], |k| env_map.get(k).cloned())?;
    assert_eq!(configs.len(), 1);
    assert_eq!(configs[0].name, "zuladdsh.postgres-inspector");
    match &configs[0].transport {
        McpTransport::Stdio { command, args, env } => {
            assert_eq!(command, "npx");
            assert_eq!(args, &vec!["-y".to_string(), "@mcp/postgres".to_string()]);
            assert_eq!(env.len(), 1);
            assert_eq!(
                env.get("DATABASE_URL").map(String::as_str),
                Some("postgres://localhost:5432/app")
            );
            assert!(!env.contains_key("SECRET_UNDECLARED"));
        }
        other => return Err(format!("unexpected transport: {other:?}").into()),
    }

    let wasm_plugin = InstalledPluginInfo {
        manifest: PluginManifest {
            schema_version: PLUGIN_SCHEMA_VERSION_V1,
            id: "example.wasm-tool".to_string(),
            name: "WASM Tool".to_string(),
            version: "0.1.0".to_string(),
            kind: PluginKind::WasmTool,
            description: "Unsupported".to_string(),
            author: "Example".to_string(),
            license: "MIT".to_string(),
            homepage: None,
            min_darkhorse_version: "0.1.0".to_string(),
            tags: Vec::new(),
            capabilities: PluginCapabilities::default(),
            skill_pack: None,
            mcp_bundle: None,
        },
        enabled: true,
        install_dir: "/tmp/wasm".to_string(),
        installed_at: Utc::now(),
        source_registry: None,
    };

    let err = load_mcp_bundle_config(&wasm_plugin, |_| None);
    assert!(matches!(
        err,
        Err(ToolsError::Plugin(PluginError::NotYetSupported {
            kind: PluginKind::WasmTool,
            ..
        }))
    ));
    Ok(())
}
