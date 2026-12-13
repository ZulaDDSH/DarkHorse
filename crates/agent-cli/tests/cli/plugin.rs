#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::path::Path;

use agent_cli::commands::execute_plugin;
use agent_cli::{
    CliPaths, PluginCommands, PluginInstallArgs, PluginKindArg, PluginListArgs, PluginSearchArgs,
};
use agent_core::PluginStore;
use clap::Parser;
use tempfile::TempDir;

const SKILL_PACK_TOML: &str = r#"
schema_version = 1
id = "example.review-pack"
name = "Review Pack"
version = "1.2.0"
kind = "skill_pack"
description = "Code review instructions and templates"
author = "Example"
license = "MIT"
min_darkhorse_version = "0.1.0"
tags = ["review"]

[skill_pack]
instructions = ["instructions/review.md"]
templates = ["templates/pr.md"]
"#;

const MCP_BUNDLE_TOML: &str = r#"
schema_version = 1
id = "example.pg-inspector"
name = "Postgres Inspector"
version = "0.1.0"
kind = "mcp_bundle"
description = "Inspect PostgreSQL schemas"
author = "Example"
license = "MIT"
min_darkhorse_version = "0.1.0"
tags = ["database"]

[mcp_bundle]
command = "npx"
args = ["-y", "server-postgres"]
transport = "stdio"
"#;

const WASM_TOOL_TOML: &str = r#"
schema_version = 1
id = "example.wasm-analyzer"
name = "WASM Analyzer"
version = "0.1.0"
kind = "wasm_tool"
description = "Future WASM tool"
author = "Example"
license = "MIT"
min_darkhorse_version = "0.1.0"
tags = ["wasm"]
"#;

fn seeded_paths(tmp: &TempDir) -> CliPaths {
    let paths = CliPaths::resolve(Some(tmp.path().join("cfg"))).unwrap();
    let registry_plugins = paths.plugin_store().registry_dir().join("plugins");
    let skill_dir = registry_plugins.join("review-pack");
    fs::create_dir_all(skill_dir.join("instructions")).unwrap();
    fs::create_dir_all(skill_dir.join("templates")).unwrap();
    fs::write(skill_dir.join("plugin.toml"), SKILL_PACK_TOML).unwrap();
    fs::write(skill_dir.join("instructions/review.md"), "# Review\n").unwrap();
    fs::write(skill_dir.join("templates/pr.md"), "PR template\n").unwrap();
    let mcp_dir = registry_plugins.join("pg-inspector");
    fs::create_dir_all(&mcp_dir).unwrap();
    fs::write(mcp_dir.join("plugin.toml"), MCP_BUNDLE_TOML).unwrap();
    let wasm_dir = registry_plugins.join("wasm-analyzer");
    fs::create_dir_all(&wasm_dir).unwrap();
    fs::write(wasm_dir.join("plugin.toml"), WASM_TOOL_TOML).unwrap();
    paths
}

fn run(plugin: &PluginCommands, paths: &CliPaths) -> String {
    let mut out = Vec::new();
    execute_plugin(plugin, paths, &mut out).unwrap();
    String::from_utf8(out).unwrap()
}

fn offline_install(id: &str) -> PluginInstallArgs {
    PluginInstallArgs {
        id: id.to_owned(),
        registry_url: None,
        offline: true,
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn plugin_search_install_lifecycle_offline() {
    let tmp = TempDir::new().unwrap();
    let paths = seeded_paths(&tmp);

    let search = run(
        &PluginCommands::Search(PluginSearchArgs {
            query: None,
            kind: None,
            registry_url: None,
            offline: true,
        }),
        &paths,
    );
    assert!(search.contains("Offline mode"), "{search}");
    assert!(search.contains("example.review-pack"), "{search}");
    assert!(search.contains("example.pg-inspector"), "{search}");
    assert!(search.contains("example.wasm-analyzer"), "{search}");
    assert!(search.contains("skill_pack"), "{search}");
    assert!(search.contains("mcp_bundle"), "{search}");
    assert!(search.contains("wasm_tool"), "{search}");

    let filtered = run(
        &PluginCommands::Search(PluginSearchArgs {
            query: Some("postgres".to_owned()),
            kind: Some(PluginKindArg::McpBundle),
            registry_url: None,
            offline: true,
        }),
        &paths,
    );
    assert!(filtered.contains("example.pg-inspector"), "{filtered}");
    assert!(!filtered.contains("example.review-pack"), "{filtered}");

    let installed = run(
        &PluginCommands::Install(offline_install("example.review-pack")),
        &paths,
    );
    assert!(installed.contains("Installed plugin"), "{installed}");
    assert!(installed.contains("example.review-pack"), "{installed}");
    assert!(installed.contains("v1.2.0"), "{installed}");

    let store = paths.plugin_store();
    let installed_entries = store.list_installed(false).unwrap();
    assert_eq!(installed_entries.len(), 1);
    assert_eq!(installed_entries[0].manifest.id, "example.review-pack");
    assert!(installed_entries[0].enabled);
    let install_toml = Path::new(&installed_entries[0].install_dir).join("plugin.toml");
    assert!(install_toml.is_file());
    assert!(
        Path::new(&installed_entries[0].install_dir)
            .join("instructions/review.md")
            .is_file()
    );

    let list = run(
        &PluginCommands::List(PluginListArgs {
            available: false,
            kind: None,
            query: None,
            include_disabled: false,
        }),
        &paths,
    );
    assert!(list.contains("example.review-pack"), "{list}");

    let available = run(
        &PluginCommands::List(PluginListArgs {
            available: true,
            kind: None,
            query: None,
            include_disabled: false,
        }),
        &paths,
    );
    assert!(available.contains("example.review-pack"), "{available}");

    let update = run(
        &PluginCommands::Update(offline_install("example.pg-inspector")),
        &paths,
    );
    assert!(update.contains("Updated plugin"), "{update}");
    assert_eq!(paths.plugin_store().list_installed(false).unwrap().len(), 2);

    let disabled = run(
        &PluginCommands::Disable {
            id: "example.pg-inspector".to_owned(),
        },
        &paths,
    );
    assert!(disabled.contains("enabled=false"), "{disabled}");
    let enabled_only = paths.plugin_store().list_installed(false).unwrap();
    assert_eq!(enabled_only.len(), 1);
    assert_eq!(paths.plugin_store().list_installed(true).unwrap().len(), 2);

    let enabled = run(
        &PluginCommands::Enable {
            id: "example.pg-inspector".to_owned(),
        },
        &paths,
    );
    assert!(enabled.contains("enabled=true"), "{enabled}");
    assert_eq!(paths.plugin_store().list_installed(false).unwrap().len(), 2);

    let removed = run(
        &PluginCommands::Remove {
            id: "example.pg-inspector".to_owned(),
        },
        &paths,
    );
    assert!(removed.contains("Removed plugin"), "{removed}");
    assert_eq!(paths.plugin_store().list_installed(true).unwrap().len(), 1);

    let removed_again = run(
        &PluginCommands::Remove {
            id: "missing.plugin".to_owned(),
        },
        &paths,
    );
    assert!(
        removed_again.contains("was not installed"),
        "{removed_again}"
    );
}

#[test]
fn plugin_install_rejects_unsupported_kind_and_unknown_id_offline() {
    let tmp = TempDir::new().unwrap();
    let paths = seeded_paths(&tmp);
    let mut out = Vec::new();
    let err = execute_plugin(
        &PluginCommands::Install(offline_install("example.wasm-analyzer")),
        &paths,
        &mut out,
    )
    .unwrap_err();
    assert!(err.to_string().contains("not yet supported"), "{err}");

    let mut out = Vec::new();
    let err = execute_plugin(
        &PluginCommands::Install(offline_install("no.such-plugin")),
        &paths,
        &mut out,
    )
    .unwrap_err();
    assert!(err.to_string().contains("no.such-plugin"), "{err}");
}

#[test]
fn plugin_validate_file_dir_and_custom_toml_path() {
    let tmp = TempDir::new().unwrap();
    let paths = seeded_paths(&tmp);
    let registry_plugins = paths.plugin_store().registry_dir().join("plugins");
    let manifest_file = registry_plugins.join("review-pack/plugin.toml");

    let from_file = run(
        &PluginCommands::Validate {
            path: manifest_file.clone(),
        },
        &paths,
    );
    assert!(from_file.contains("Valid plugin"), "{from_file}");
    assert!(from_file.contains("example.review-pack"), "{from_file}");
    assert!(from_file.contains("v1.2.0"), "{from_file}");

    let from_dir = run(
        &PluginCommands::Validate {
            path: manifest_file.parent().unwrap().to_path_buf(),
        },
        &paths,
    );
    assert!(from_dir.contains("Valid plugin"), "{from_dir}");

    let custom = tmp.path().join("custom.toml");
    fs::write(&custom, MCP_BUNDLE_TOML).unwrap();
    let from_custom = run(&PluginCommands::Validate { path: custom }, &paths);
    assert!(
        from_custom.contains("example.pg-inspector"),
        "{from_custom}"
    );
    assert!(from_custom.contains("mcp_bundle"), "{from_custom}");

    let mut out = Vec::new();
    let err = execute_plugin(
        &PluginCommands::Validate {
            path: registry_plugins.join("wasm-analyzer"),
        },
        &paths,
        &mut out,
    )
    .unwrap_err();
    assert!(err.to_string().contains("not yet supported"), "{err}");

    let mut out = Vec::new();
    let err = execute_plugin(
        &PluginCommands::Validate {
            path: tmp.path().join("does-not-exist"),
        },
        &paths,
        &mut out,
    )
    .unwrap_err();
    assert!(err.to_string().contains("neither a plugin.toml"), "{err}");
}

#[test]
fn plugin_offline_flag_skips_sync() {
    let tmp = TempDir::new().unwrap();
    let cfg = tmp.path().join("cfg");
    let paths = CliPaths::resolve(Some(cfg)).unwrap();
    let store: PluginStore = paths.plugin_store();
    let registry_plugins = store.registry_dir().join("plugins/review-pack");
    fs::create_dir_all(&registry_plugins).unwrap();
    fs::write(registry_plugins.join("plugin.toml"), SKILL_PACK_TOML).unwrap();

    let search = run(
        &PluginCommands::Search(PluginSearchArgs {
            query: None,
            kind: None,
            registry_url: None,
            offline: true,
        }),
        &paths,
    );
    assert!(search.contains("Offline mode"), "{search}");
    assert!(search.contains("example.review-pack"), "{search}");
}

#[test]
fn clap_parses_plugin_subcommands() {
    let cli = agent_cli::Cli::try_parse_from([
        "darkhorse",
        "plugin",
        "search",
        "review",
        "--kind",
        "skill_pack",
        "--offline",
    ])
    .unwrap();
    match cli.command {
        agent_cli::Commands::Plugin {
            command: PluginCommands::Search(args),
        } => {
            assert_eq!(args.query.as_deref(), Some("review"));
            assert_eq!(args.kind, Some(PluginKindArg::SkillPack));
            assert!(args.offline);
        }
        other => panic!("unexpected command: {other:?}"),
    }

    let validate =
        agent_cli::Cli::try_parse_from(["darkhorse", "plugin", "validate", "some/path"]).unwrap();
    assert!(matches!(
        validate.command,
        agent_cli::Commands::Plugin {
            command: PluginCommands::Validate { .. }
        }
    ));
}
