use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use agent_protocol::{
    InstalledPluginInfo, PluginKind, PluginRegistrySyncResult, RegistryPluginEntry,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::plugins::manifest::{validate_plugin_id, validate_supported_kind};
use crate::plugins::registry::{
    DiscoveredPlugin, GitRegistry, default_curated_plugins, fetch_live_mcp_registry,
    fetch_live_mcp_registry_blocking, hydrate_skills_sh_plugin, lookup_search_plugin,
    merge_curated_and_live, remember_search_plugins, search_live_mcp_plugins,
    search_live_skills_sh,
};
use crate::plugins::{DEFAULT_REGISTRY_URL, PluginError, default_darkhorse_dir};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct InstalledState {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    registry_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_synced_at: Option<DateTime<Utc>>,
    #[serde(default)]
    plugins: BTreeMap<String, InstalledPluginInfo>,
}

#[derive(Debug, Clone)]
pub struct PluginStore {
    root_dir: PathBuf,
    registry: GitRegistry,
    plugins_dir: PathBuf,
    state_path: PathBuf,
    default_registry_url: String,
}

impl PluginStore {
    pub fn new(root_dir: PathBuf) -> Self {
        let registry_dir = root_dir.join("registry");
        let plugins_dir = root_dir.join("plugins");
        let state_path = plugins_dir.join("installed.json");
        Self {
            root_dir,
            registry: GitRegistry::new(registry_dir),
            plugins_dir,
            state_path,
            default_registry_url: DEFAULT_REGISTRY_URL.to_string(),
        }
    }

    pub fn default_home() -> Self {
        Self::new(default_darkhorse_dir())
    }

    pub fn with_default_registry_url(mut self, url: impl Into<String>) -> Self {
        self.default_registry_url = url.into();
        self
    }

    pub fn root_dir(&self) -> &Path {
        &self.root_dir
    }

    pub fn registry_dir(&self) -> &Path {
        self.registry.registry_dir()
    }

    pub fn plugins_dir(&self) -> &Path {
        &self.plugins_dir
    }

    pub fn sync_registry(
        &self,
        registry_url: Option<&str>,
    ) -> Result<PluginRegistrySyncResult, PluginError> {
        let mut state = self.load_state()?;
        let effective_url = registry_url
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .or_else(|| state.registry_url.clone())
            .unwrap_or_else(|| self.default_registry_url.clone());

        let discovered = self.registry.sync(&effective_url)?;
        let synced_at = Utc::now();

        state.registry_url = Some(effective_url.clone());
        state.last_synced_at = Some(synced_at);
        self.save_state(&state)?;

        Ok(PluginRegistrySyncResult {
            registry_url: effective_url,
            plugin_count: discovered.len(),
            synced_at,
        })
    }

    pub fn list_available(
        &self,
        kind: Option<PluginKind>,
        query: Option<&str>,
    ) -> Result<Vec<RegistryPluginEntry>, PluginError> {
        let discovered = self.available_discovered()?;
        self.filter_available(discovered, kind, query)
    }

    pub async fn list_available_async(
        &self,
        kind: Option<PluginKind>,
        query: Option<&str>,
    ) -> Result<Vec<RegistryPluginEntry>, PluginError> {
        let base = if let Some(q) = query.map(str::trim).filter(|q| !q.is_empty()) {
            let (mcp_res, skills_res) =
                tokio::join!(search_live_mcp_plugins(q), search_live_skills_sh(q));
            let mut live = mcp_res.unwrap_or_default();
            live.extend(skills_res.unwrap_or_default());
            remember_search_plugins(&live);
            merge_curated_and_live(default_curated_plugins(), live)
        } else {
            default_curated_plugins()
        };
        let discovered = self.available_discovered_with_base(base)?;
        self.filter_available(discovered, kind, query)
    }

    fn filter_available(
        &self,
        discovered: Vec<DiscoveredPlugin>,
        kind: Option<PluginKind>,
        query: Option<&str>,
    ) -> Result<Vec<RegistryPluginEntry>, PluginError> {
        let state = self.load_state()?;
        let normalized_query = query
            .map(str::trim)
            .filter(|q| !q.is_empty())
            .map(str::to_ascii_lowercase);

        let mut entries: Vec<RegistryPluginEntry> = discovered
            .into_iter()
            .filter(|item| kind.is_none_or(|k| item.manifest.kind == k))
            .filter(|item| {
                normalized_query
                    .as_deref()
                    .is_none_or(|q| matches_query(item, q))
            })
            .map(|item| {
                let installed_info = state.plugins.get(&item.manifest.id);
                RegistryPluginEntry {
                    manifest: item.manifest,
                    relative_path: item.relative_path,
                    installed: installed_info.is_some(),
                    enabled: installed_info.is_some_and(|info| info.enabled),
                }
            })
            .collect();

        entries.sort_by(|a, b| a.manifest.id.cmp(&b.manifest.id));
        Ok(entries)
    }

    pub fn list_installed(
        &self,
        include_disabled: bool,
    ) -> Result<Vec<InstalledPluginInfo>, PluginError> {
        let state = self.load_state()?;
        let mut plugins: Vec<InstalledPluginInfo> = state
            .plugins
            .into_values()
            .filter(|info| include_disabled || info.enabled)
            .collect();
        plugins.sort_by(|a, b| a.manifest.id.cmp(&b.manifest.id));
        Ok(plugins)
    }

    pub fn install(&self, plugin_id: &str) -> Result<InstalledPluginInfo, PluginError> {
        validate_plugin_id(plugin_id)?;
        let discovered = self.available_discovered()?;
        self.install_from_discovered(plugin_id, discovered)
    }

    pub async fn install_async(&self, plugin_id: &str) -> Result<InstalledPluginInfo, PluginError> {
        validate_plugin_id(plugin_id)?;
        if let Some(found) = lookup_search_plugin(plugin_id) {
            let hydrated = hydrate_skills_sh_plugin(found).await;
            return self.install_from_discovered(plugin_id, vec![hydrated]);
        }
        let discovered = self.available_discovered_async().await?;
        self.install_from_discovered(plugin_id, discovered)
    }

    fn install_from_discovered(
        &self,
        plugin_id: &str,
        discovered: Vec<DiscoveredPlugin>,
    ) -> Result<InstalledPluginInfo, PluginError> {
        let target = discovered
            .into_iter()
            .find(|item| item.manifest.id == plugin_id)
            .ok_or_else(|| PluginError::PluginNotFound(plugin_id.to_string()))?;

        validate_supported_kind(&target.manifest)?;

        fs::create_dir_all(&self.plugins_dir)?;
        let install_dir = self.plugins_dir.join(&target.manifest.id);
        if install_dir.exists() {
            fs::remove_dir_all(&install_dir)?;
        }
        if target.source_dir.is_dir() {
            copy_dir_recursive(&target.source_dir, &install_dir)?;
        } else {
            materialize_curated_plugin(&target, &install_dir)?;
        }

        let mut state = self.load_state()?;
        let source_registry = if target.registry_name.is_empty() {
            state.registry_url.clone()
        } else {
            Some(target.registry_name.clone())
        };
        let info = InstalledPluginInfo {
            manifest: target.manifest.clone(),
            enabled: true,
            install_dir: install_dir.to_string_lossy().into_owned(),
            installed_at: Utc::now(),
            source_registry,
        };
        state.plugins.insert(target.manifest.id, info.clone());
        self.save_state(&state)?;

        Ok(info)
    }

    fn available_discovered(&self) -> Result<Vec<DiscoveredPlugin>, PluginError> {
        self.available_discovered_with_base(fetch_live_mcp_registry_blocking())
    }

    async fn available_discovered_async(&self) -> Result<Vec<DiscoveredPlugin>, PluginError> {
        self.available_discovered_with_base(fetch_live_mcp_registry().await)
    }

    fn available_discovered_with_base(
        &self,
        base: Vec<DiscoveredPlugin>,
    ) -> Result<Vec<DiscoveredPlugin>, PluginError> {
        let mut merged: BTreeMap<String, DiscoveredPlugin> = BTreeMap::new();
        for plugin in base {
            merged.insert(plugin.manifest.id.clone(), plugin);
        }
        match self.registry.scan() {
            Ok(items) => {
                for plugin in items {
                    merged.insert(plugin.manifest.id.clone(), plugin);
                }
            }
            Err(PluginError::RegistryNotSynced) => {}
            Err(err) => return Err(err),
        }
        Ok(merged.into_values().collect())
    }

    pub fn uninstall(&self, plugin_id: &str) -> Result<bool, PluginError> {
        validate_plugin_id(plugin_id)?;
        let mut state = self.load_state()?;
        let removed = state.plugins.remove(plugin_id).is_some();
        let install_dir = self.plugins_dir.join(plugin_id);
        if install_dir.exists() {
            fs::remove_dir_all(&install_dir)?;
        }
        if removed {
            self.save_state(&state)?;
        }
        Ok(removed)
    }

    pub fn set_enabled(
        &self,
        plugin_id: &str,
        enabled: bool,
    ) -> Result<InstalledPluginInfo, PluginError> {
        validate_plugin_id(plugin_id)?;
        let mut state = self.load_state()?;
        let info = state
            .plugins
            .get_mut(plugin_id)
            .ok_or_else(|| PluginError::PluginNotFound(plugin_id.to_string()))?;
        info.enabled = enabled;
        let updated = info.clone();
        self.save_state(&state)?;
        Ok(updated)
    }

    fn load_state(&self) -> Result<InstalledState, PluginError> {
        if !self.state_path.is_file() {
            return Ok(InstalledState::default());
        }
        let raw = fs::read_to_string(&self.state_path)?;
        Ok(serde_json::from_str(&raw)?)
    }

    fn save_state(&self, state: &InstalledState) -> Result<(), PluginError> {
        fs::create_dir_all(&self.plugins_dir)?;
        let payload = serde_json::to_string_pretty(state)?;
        let temp_path = self
            .plugins_dir
            .join(format!("installed.json.tmp.{}", Uuid::new_v4()));
        fs::write(&temp_path, payload)?;
        fs::rename(&temp_path, &self.state_path)?;
        Ok(())
    }
}

fn query_token_variants(token: &str) -> Vec<&str> {
    match token {
        "c++" | "cpp" | "cxx" => vec!["c++", "cpp", "cxx", "clang", "cmake"],
        "c#" | "csharp" => vec!["c#", "csharp", "dotnet"],
        "ts" | "typescript" => vec!["ts", "typescript"],
        "js" | "javascript" => vec!["js", "javascript", "node"],
        "py" | "python" => vec!["py", "python"],
        "pg" | "postgres" | "postgresql" => vec!["pg", "postgres", "postgresql"],
        "k8s" | "kubernetes" => vec!["k8s", "kubernetes"],
        _ => vec![token],
    }
}

fn matches_query(item: &DiscoveredPlugin, query: &str) -> bool {
    let m = &item.manifest;
    let id = m.id.to_ascii_lowercase();
    let name = m.name.to_ascii_lowercase();
    let desc = m.description.to_ascii_lowercase();
    let author = m.author.to_ascii_lowercase();
    let tags: Vec<String> = m.tags.iter().map(|t| t.to_ascii_lowercase()).collect();

    let tokens: Vec<&str> = query.split_whitespace().filter(|t| !t.is_empty()).collect();
    if tokens.is_empty() {
        return true;
    }
    tokens.into_iter().all(|token| {
        query_token_variants(token).into_iter().any(|needle| {
            id.contains(needle)
                || name.contains(needle)
                || desc.contains(needle)
                || author.contains(needle)
                || tags.iter().any(|tag| tag.contains(needle))
        })
    })
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), PluginError> {
    fs::create_dir_all(dst)?;
    let mut entries: Vec<PathBuf> = fs::read_dir(src)?
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .map(|entry| entry.path())
        .collect();
    entries.sort();

    for path in entries {
        let Some(name) = path.file_name() else {
            continue;
        };
        if name == ".git" {
            continue;
        }
        let metadata = fs::symlink_metadata(&path)?;
        if metadata.file_type().is_symlink() {
            return Err(PluginError::InvalidManifest(format!(
                "refusing to copy symlink `{}` from plugin package",
                path.display()
            )));
        }
        let dest_path = dst.join(name);
        if metadata.is_dir() {
            copy_dir_recursive(&path, &dest_path)?;
        } else if metadata.is_file() {
            fs::copy(&path, &dest_path)?;
        }
    }
    Ok(())
}

fn materialize_curated_plugin(
    target: &DiscoveredPlugin,
    install_dir: &Path,
) -> Result<(), PluginError> {
    fs::create_dir_all(install_dir)?;
    let manifest_toml = target.manifest_toml.as_deref().ok_or_else(|| {
        PluginError::InvalidManifest(format!(
            "curated plugin `{}` is missing its manifest payload",
            target.manifest.id
        ))
    })?;
    fs::write(install_dir.join("plugin.toml"), manifest_toml)?;
    for (relative_path, content) in &target.extra_files {
        let safe = crate::plugins::manifest::validate_relative_plugin_path(
            &target.manifest.id,
            relative_path,
        )?;
        let dest = install_dir.join(safe);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&dest, content)?;
    }
    Ok(())
}
