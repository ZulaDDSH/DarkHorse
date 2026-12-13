use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use agent_core::{PluginStore, default_darkhorse_dir, parse_manifest};
use agent_protocol::PluginKind;
use anyhow::{Context, Result, bail};

use crate::cli::{PluginCommands, PluginInstallArgs, PluginListArgs, PluginSearchArgs};
use crate::config::CliPaths;

pub fn plugin_store(paths: &CliPaths) -> PluginStore {
    if paths.config_dir_is_default() {
        PluginStore::new(default_darkhorse_dir())
    } else {
        paths.plugin_store()
    }
}

pub fn offline_mode() -> bool {
    std::env::var_os("DARKHORSE_OFFLINE_REGISTRY").is_some_and(|value| {
        !value.is_empty() && value != "0" && !value.eq_ignore_ascii_case("false")
    })
}

fn sync_if_needed<W: Write>(
    store: &PluginStore,
    registry_url: Option<&str>,
    offline: bool,
    out: &mut W,
) -> Result<()> {
    if offline || offline_mode() {
        writeln!(
            out,
            "Offline mode (`DARKHORSE_OFFLINE_REGISTRY=1`): using local registry cache."
        )?;
        return Ok(());
    }
    let result = store.sync_registry(registry_url)?;
    writeln!(
        out,
        "Synced registry {} — {} plugin(s) at {}",
        result.registry_url, result.plugin_count, result.synced_at
    )?;
    Ok(())
}

fn kind_label(kind: PluginKind) -> &'static str {
    match kind {
        PluginKind::SkillPack => "skill_pack",
        PluginKind::McpBundle => "mcp_bundle",
        PluginKind::WasmTool => "wasm_tool",
        _ => "unknown",
    }
}

pub fn execute_plugin<W: Write>(cmd: &PluginCommands, paths: &CliPaths, out: &mut W) -> Result<()> {
    let store = plugin_store(paths);
    match cmd {
        PluginCommands::Search(args) => execute_search(&store, args, out),
        PluginCommands::Install(args) => execute_install(&store, args, out, false),
        PluginCommands::Update(args) => execute_install(&store, args, out, true),
        PluginCommands::Remove { id } => {
            let removed = store.uninstall(id)?;
            if removed {
                writeln!(out, "Removed plugin `{id}`.")?;
            } else {
                writeln!(out, "Plugin `{id}` was not installed.")?;
            }
            Ok(())
        }
        PluginCommands::Enable { id } => execute_set_enabled(&store, id, true, out),
        PluginCommands::Disable { id } => execute_set_enabled(&store, id, false, out),
        PluginCommands::List(args) => execute_list(&store, args, out),
        PluginCommands::Validate { path } => execute_validate(path, out),
    }
}

fn execute_search<W: Write>(
    store: &PluginStore,
    args: &PluginSearchArgs,
    out: &mut W,
) -> Result<()> {
    sync_if_needed(store, args.registry_url.as_deref(), args.offline, out)?;
    let kind: Option<PluginKind> = args.kind.map(Into::into);
    let entries = store.list_available(kind, args.query.as_deref())?;
    if entries.is_empty() {
        writeln!(out, "No plugins found.")?;
        return Ok(());
    }
    write_available_header(out)?;
    for entry in entries {
        write_available_row(out, &entry)?;
    }
    Ok(())
}

fn execute_install<W: Write>(
    store: &PluginStore,
    args: &PluginInstallArgs,
    out: &mut W,
    is_update: bool,
) -> Result<()> {
    sync_if_needed(store, args.registry_url.as_deref(), args.offline, out)?;
    let info = store.install(&args.id)?;
    let verb = if is_update { "Updated" } else { "Installed" };
    writeln!(
        out,
        "{verb} plugin `{}` v{} ({}) at {}",
        info.manifest.id,
        info.manifest.version,
        kind_label(info.manifest.kind),
        info.install_dir
    )?;
    Ok(())
}

fn execute_set_enabled<W: Write>(
    store: &PluginStore,
    id: &str,
    enabled: bool,
    out: &mut W,
) -> Result<()> {
    let info = store.set_enabled(id, enabled)?;
    writeln!(out, "Set plugin `{}` enabled={enabled}.", info.manifest.id)?;
    Ok(())
}

fn execute_list<W: Write>(store: &PluginStore, args: &PluginListArgs, out: &mut W) -> Result<()> {
    if args.available {
        let kind: Option<PluginKind> = args.kind.map(Into::into);
        let entries = store.list_available(kind, args.query.as_deref())?;
        if entries.is_empty() {
            writeln!(
                out,
                "No plugins available. Run `darkhorse plugin search` to sync."
            )?;
            return Ok(());
        }
        write_available_header(out)?;
        for entry in entries {
            write_available_row(out, &entry)?;
        }
        return Ok(());
    }
    let installed = store.list_installed(args.include_disabled)?;
    if installed.is_empty() {
        writeln!(out, "No plugins installed.")?;
        return Ok(());
    }
    writeln!(
        out,
        "{:<38} {:<22} {:<12} VERSION",
        "PLUGIN_ID", "NAME", "ENABLED"
    )?;
    for info in installed {
        writeln!(
            out,
            "{:<38} {:<22} {:<12} {}",
            info.manifest.id,
            info.manifest.name,
            if info.enabled { "yes" } else { "no" },
            info.manifest.version
        )?;
    }
    Ok(())
}

fn write_available_header<W: Write>(out: &mut W) -> Result<()> {
    writeln!(
        out,
        "{:<38} {:<12} {:<10} {:<10} NAME",
        "PLUGIN_ID", "KIND", "INSTALLED", "ENABLED"
    )?;
    Ok(())
}

fn write_available_row<W: Write>(
    out: &mut W,
    entry: &agent_protocol::RegistryPluginEntry,
) -> Result<()> {
    writeln!(
        out,
        "{:<38} {:<12} {:<10} {:<10} {}",
        entry.manifest.id,
        kind_label(entry.manifest.kind),
        if entry.installed { "yes" } else { "no" },
        if entry.enabled { "yes" } else { "no" },
        entry.manifest.name
    )?;
    Ok(())
}

fn execute_validate<W: Write>(path: &Path, out: &mut W) -> Result<()> {
    let manifest_path = resolve_manifest_path(path)?;
    let raw = fs::read_to_string(&manifest_path)
        .with_context(|| format!("failed to read manifest at {}", manifest_path.display()))?;
    let manifest = parse_manifest(&raw)?;
    writeln!(
        out,
        "Valid plugin `{}` v{} ({}) — {}",
        manifest.id,
        manifest.version,
        kind_label(manifest.kind),
        manifest.name
    )?;
    Ok(())
}

fn resolve_manifest_path(path: &Path) -> Result<PathBuf> {
    if path.is_file() && path.file_name().is_some_and(|name| name == "plugin.toml") {
        return Ok(path.to_path_buf());
    }
    if path.is_dir() {
        let candidate = path.join("plugin.toml");
        if candidate.is_file() {
            return Ok(candidate);
        }
        bail!("no plugin.toml found in {}", path.display());
    }
    if path.extension().is_some_and(|ext| ext == "toml") {
        return Ok(path.to_path_buf());
    }
    bail!(
        "plugin path `{}` is neither a plugin.toml file nor a directory",
        path.display()
    );
}
