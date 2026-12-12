use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use agent_protocol::PluginManifest;

use crate::plugins::PluginError;
use crate::plugins::manifest::parse_manifest_catalog;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredPlugin {
    pub manifest: PluginManifest,
    pub relative_path: String,
    pub source_dir: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitRegistry {
    registry_dir: PathBuf,
}

impl GitRegistry {
    pub fn new(registry_dir: PathBuf) -> Self {
        Self { registry_dir }
    }

    pub fn registry_dir(&self) -> &Path {
        &self.registry_dir
    }

    pub fn sync(&self, registry_url: &str) -> Result<Vec<DiscoveredPlugin>, PluginError> {
        let url = registry_url.trim();
        if url.is_empty() || url.starts_with('-') {
            return Err(PluginError::InvalidManifest(
                "registry_url must be non-empty and must not start with `-`".to_string(),
            ));
        }

        let git_dir = self.registry_dir.join(".git");
        if git_dir.exists() {
            let current_origin = read_git_origin(&self.registry_dir).unwrap_or_default();
            if current_origin == url {
                run_git(Some(&self.registry_dir), &["fetch", "--prune", "origin"])?;
                run_git(Some(&self.registry_dir), &["pull", "--ff-only"])?;
            } else {
                fs::remove_dir_all(&self.registry_dir)?;
                clone_repo(url, &self.registry_dir)?;
            }
        } else {
            if self.registry_dir.exists() {
                fs::remove_dir_all(&self.registry_dir)?;
            }
            clone_repo(url, &self.registry_dir)?;
        }

        self.scan()
    }

    pub fn scan(&self) -> Result<Vec<DiscoveredPlugin>, PluginError> {
        scan_registry_dir(&self.registry_dir)
    }
}

pub fn scan_registry_dir(registry_dir: &Path) -> Result<Vec<DiscoveredPlugin>, PluginError> {
    if !registry_dir.exists() {
        return Err(PluginError::RegistryNotSynced);
    }

    let plugins_root = registry_dir.join("plugins");
    if !plugins_root.is_dir() {
        return Ok(Vec::new());
    }

    let mut entries: Vec<PathBuf> = fs::read_dir(&plugins_root)?
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    entries.sort();

    let mut discovered = Vec::new();
    let mut seen_ids = BTreeSet::new();

    for plugin_dir in entries {
        let manifest_path = plugin_dir.join("plugin.toml");
        if !manifest_path.is_file() {
            continue;
        }
        let raw = fs::read_to_string(&manifest_path)?;
        let manifest = parse_manifest_catalog(&raw)?;
        if !seen_ids.insert(manifest.id.clone()) {
            return Err(PluginError::InvalidManifest(format!(
                "duplicate plugin id `{}` in registry",
                manifest.id
            )));
        }

        let dir_name = plugin_dir
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        let relative_path = format!("plugins/{dir_name}");
        discovered.push(DiscoveredPlugin {
            manifest,
            relative_path,
            source_dir: plugin_dir,
        });
    }

    discovered.sort_by(|a, b| a.manifest.id.cmp(&b.manifest.id));
    Ok(discovered)
}

fn clone_repo(url: &str, target_dir: &Path) -> Result<(), PluginError> {
    if let Some(parent) = target_dir.parent() {
        fs::create_dir_all(parent)?;
    }
    let target = target_dir.to_string_lossy().into_owned();
    run_git(None, &["clone", "--", url, &target])
}

fn read_git_origin(repo_dir: &Path) -> Option<String> {
    let output = Command::new("git")
        .current_dir(repo_dir)
        .args(["remote", "get-url", "origin"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn run_git(cwd: Option<&Path>, args: &[&str]) -> Result<(), PluginError> {
    let mut cmd = Command::new("git");
    cmd.env("GIT_TERMINAL_PROMPT", "0");
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    cmd.args(args);
    let output = cmd.output()?;
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    Err(PluginError::GitFailed {
        command: format!("git {}", args.join(" ")),
        stderr,
    })
}
