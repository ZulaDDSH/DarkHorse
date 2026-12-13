use std::fs;
use std::path::PathBuf;

use agent_core::{PluginError, PluginStore, SkillLoader, validate_relative_plugin_path};
use agent_protocol::{
    InstalledPluginInfo, PluginKind, PluginListAvailableParams, PluginListInstalledParams,
    PluginRegistrySyncParams, PluginRegistrySyncResult, RegistryPluginEntry,
};

use crate::error::HarnessError;
use crate::runtime::HarnessRuntime;

impl HarnessRuntime {
    pub fn with_plugin_store(mut self, store: PluginStore) -> Self {
        self.plugins = store;
        self
    }

    pub fn plugin_store(&self) -> &PluginStore {
        &self.plugins
    }

    pub fn sync_plugin_registry(
        &self,
        params: &PluginRegistrySyncParams,
    ) -> Result<PluginRegistrySyncResult, HarnessError> {
        Ok(self.plugins.sync_registry(params.registry_url.as_deref())?)
    }

    pub fn list_available_plugins(
        &self,
        params: &PluginListAvailableParams,
    ) -> Result<Vec<RegistryPluginEntry>, HarnessError> {
        Ok(self
            .plugins
            .list_available(params.kind, params.query.as_deref())?)
    }

    pub async fn list_available_plugins_async(
        &self,
        params: &PluginListAvailableParams,
    ) -> Result<Vec<RegistryPluginEntry>, HarnessError> {
        Ok(self
            .plugins
            .list_available_async(params.kind, params.query.as_deref())
            .await?)
    }

    pub fn list_installed_plugins(
        &self,
        params: &PluginListInstalledParams,
    ) -> Result<Vec<InstalledPluginInfo>, HarnessError> {
        Ok(self.plugins.list_installed(params.include_disabled)?)
    }

    pub fn install_plugin(&self, plugin_id: &str) -> Result<InstalledPluginInfo, HarnessError> {
        Ok(self.plugins.install(plugin_id)?)
    }

    pub async fn install_plugin_async(
        &self,
        plugin_id: &str,
    ) -> Result<InstalledPluginInfo, HarnessError> {
        Ok(self.plugins.install_async(plugin_id).await?)
    }

    pub fn uninstall_plugin(&self, plugin_id: &str) -> Result<bool, HarnessError> {
        Ok(self.plugins.uninstall(plugin_id)?)
    }

    pub fn set_plugin_enabled(
        &self,
        plugin_id: &str,
        enabled: bool,
    ) -> Result<InstalledPluginInfo, HarnessError> {
        Ok(self.plugins.set_enabled(plugin_id, enabled)?)
    }

    pub fn render_enabled_skill_pack_prefix(&self) -> Result<Option<String>, HarnessError> {
        let installed = self.plugins.list_installed(false)?;
        let mut entries: Vec<(String, String, String)> = Vec::new();

        for info in installed {
            if !info.enabled || info.manifest.kind != PluginKind::SkillPack {
                continue;
            }
            let Some(spec) = &info.manifest.skill_pack else {
                continue;
            };
            let root = PathBuf::from(&info.install_dir);
            if !root.is_dir() {
                continue;
            }
            let canonical_root = fs::canonicalize(&root)?;
            for raw_rel in &spec.instructions {
                let rel_buf = validate_relative_plugin_path(&info.manifest.id, raw_rel)?;
                let normalized_rel = rel_buf.to_string_lossy().replace('\\', "/");
                let candidate = canonical_root.join(&rel_buf);
                let canonical_target = fs::canonicalize(&candidate)?;
                if !canonical_target.starts_with(&canonical_root) {
                    return Err(PluginError::PathTraversal {
                        plugin_id: info.manifest.id.clone(),
                        path: normalized_rel,
                    }
                    .into());
                }
                let content = fs::read_to_string(&canonical_target)?;
                entries.push((info.manifest.id.clone(), normalized_rel, content));
            }
        }

        if entries.is_empty() {
            return Ok(None);
        }

        entries.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        let rendered = entries
            .into_iter()
            .map(|(plugin_id, rel, content)| {
                format!("# Plugin: {plugin_id} ({rel})\n\n{}", content.trim())
            })
            .collect::<Vec<_>>()
            .join("\n\n---\n\n");

        Ok(Some(rendered))
    }

    pub fn build_static_system_prompt(&self) -> Result<Option<String>, HarnessError> {
        let rules = SkillLoader::load_workspace_rules(&self.config.workspace_dir)?;
        let plugin_prefix = self.render_enabled_skill_pack_prefix()?;

        match (rules.is_empty(), plugin_prefix) {
            (true, None) => Ok(None),
            (false, None) => Ok(Some(rules.combined())),
            (true, Some(prefix)) => Ok(Some(prefix)),
            (false, Some(prefix)) => Ok(Some(format!("{}\n\n---\n\n{}", rules.combined(), prefix))),
        }
    }
}
