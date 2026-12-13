use std::fs;
use std::path::Path;
use std::process::Command;

use agent_core::{PluginError, PluginStore};
use agent_protocol::PluginKind;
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

fn create_temp_git_registry() -> Result<TempDir, Box<dyn std::error::Error>> {
    let repo = TempDir::new()?;
    run_git(repo.path(), &["init", "-b", "main"])?;
    run_git(repo.path(), &["config", "user.email", "test@darkhorse.dev"])?;
    run_git(repo.path(), &["config", "user.name", "DarkHorse Test"])?;
    run_git(repo.path(), &["config", "commit.gpgsign", "false"])?;
    run_git(repo.path(), &["config", "core.autocrlf", "false"])?;

    let pg_dir = repo.path().join("plugins/postgres-inspector");
    fs::create_dir_all(&pg_dir)?;
    fs::write(
        pg_dir.join("plugin.toml"),
        r#"
schema_version = 1
id = "zuladdsh.postgres-inspector"
name = "Postgres Inspector"
version = "0.1.0"
kind = "mcp_bundle"
description = "Inspect PostgreSQL schemas and explain plans"
author = "ZulaDDSH"
license = "MIT"
homepage = "https://github.com/ZulaDDSH/postgres-inspector"
min_darkhorse_version = "0.1.0"
tags = ["database", "postgres"]

[capabilities]
fs_read = ["./migrations"]
fs_write = []
network_hosts = ["localhost:5432"]
shell = false
env_vars = ["DATABASE_URL"]

[mcp_bundle]
command = "npx"
args = ["-y", "@modelcontextprotocol/server-postgres"]
transport = "stdio"
"#,
    )?;

    let skill_dir = repo.path().join("plugins/rust-review");
    fs::create_dir_all(skill_dir.join("instructions"))?;
    fs::create_dir_all(skill_dir.join("templates"))?;
    fs::write(
        skill_dir.join("plugin.toml"),
        r#"
schema_version = 1
id = "darkhorse.rust-review"
name = "Rust Review Pack"
version = "0.2.0"
kind = "skill_pack"
description = "Structured Rust review checklist"
author = "DarkHorse"
license = "MIT"
min_darkhorse_version = "0.1.0"
tags = ["rust", "review"]

[skill_pack]
instructions = ["instructions/b.md", "instructions/a.md"]
templates = ["templates/summary.md"]
"#,
    )?;
    fs::write(skill_dir.join("instructions/a.md"), "Check unsafe_code.")?;
    fs::write(skill_dir.join("instructions/b.md"), "Check error paths.")?;
    fs::write(skill_dir.join("templates/summary.md"), "## Summary")?;

    let wasm_dir = repo.path().join("plugins/wasm-lint");
    fs::create_dir_all(&wasm_dir)?;
    fs::write(
        wasm_dir.join("plugin.toml"),
        r#"
schema_version = 1
id = "example.wasm-lint"
name = "WASM Linter"
version = "0.1.0"
kind = "wasm_tool"
description = "Future WASM linter plugin"
author = "Example"
license = "MIT"
min_darkhorse_version = "0.1.0"
tags = ["wasm", "lint"]
"#,
    )?;

    run_git(repo.path(), &["add", "."])?;
    run_git(repo.path(), &["commit", "-m", "seed plugin registry"])?;
    Ok(repo)
}

#[test]
fn git_registry_sync_install_toggle_uninstall_and_wasm_rejection()
-> Result<(), Box<dyn std::error::Error>> {
    let remote = create_temp_git_registry()?;
    let home = TempDir::new()?;
    let store = PluginStore::new(home.path().to_path_buf());

    let remote_url = remote.path().to_string_lossy().into_owned();
    let sync = store.sync_registry(Some(&remote_url))?;
    assert_eq!(sync.plugin_count, 3);
    assert_eq!(sync.registry_url, remote_url);

    let all = store.list_available(None, None)?;
    let ids: Vec<&str> = all.iter().map(|e| e.manifest.id.as_str()).collect();
    for expected in [
        "darkhorse.rust-review",
        "example.wasm-lint",
        "zuladdsh.postgres-inspector",
    ] {
        assert!(ids.contains(&expected), "missing {expected} in {ids:?}");
    }

    let mcp_only = store.list_available(Some(PluginKind::McpBundle), Some("postgres"))?;
    assert!(
        mcp_only
            .iter()
            .any(|e| e.manifest.id == "zuladdsh.postgres-inspector")
    );

    let wasm_err = store.install("example.wasm-lint");
    assert!(matches!(
        wasm_err,
        Err(PluginError::NotYetSupported {
            kind: PluginKind::WasmTool,
            ..
        })
    ));

    let skill_info = store.install("darkhorse.rust-review")?;
    assert!(skill_info.enabled);
    assert!(
        Path::new(&skill_info.install_dir)
            .join("plugin.toml")
            .is_file()
    );

    let mcp_info = store.install("zuladdsh.postgres-inspector")?;
    assert!(mcp_info.enabled);

    let installed_all = store.list_installed(true)?;
    assert_eq!(installed_all.len(), 2);

    let disabled = store.set_enabled("darkhorse.rust-review", false)?;
    assert!(!disabled.enabled);
    let enabled_only = store.list_installed(false)?;
    assert_eq!(enabled_only.len(), 1);
    assert_eq!(enabled_only[0].manifest.id, "zuladdsh.postgres-inspector");

    assert!(store.uninstall("darkhorse.rust-review")?);
    assert!(!store.uninstall("darkhorse.rust-review")?);
    assert_eq!(store.list_installed(true)?.len(), 1);

    let resync = store.sync_registry(None)?;
    assert_eq!(resync.plugin_count, 3);
    Ok(())
}

#[test]
fn rejects_unsafe_plugin_id_and_git_flag_injection() -> Result<(), Box<dyn std::error::Error>> {
    let home = TempDir::new()?;
    let store = PluginStore::new(home.path().to_path_buf());

    let outside_dir = home.path().join("outside");
    fs::create_dir_all(&outside_dir)?;
    let sentinel = outside_dir.join("keep.txt");
    fs::write(&sentinel, "do not delete")?;

    assert!(matches!(
        store.uninstall("../outside"),
        Err(PluginError::InvalidManifest(_))
    ));
    assert!(sentinel.is_file());

    assert!(matches!(
        store.install("../outside"),
        Err(PluginError::InvalidManifest(_))
    ));
    assert!(matches!(
        store.set_enabled("../outside", false),
        Err(PluginError::InvalidManifest(_))
    ));

    assert!(matches!(
        store.sync_registry(Some("--upload-pack=evil")),
        Err(PluginError::InvalidManifest(_))
    ));
    Ok(())
}
