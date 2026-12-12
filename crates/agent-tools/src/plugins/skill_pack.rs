use std::fs;
use std::path::{Path, PathBuf};

use agent_core::{PluginError, PluginStore, validate_relative_plugin_path};
use agent_protocol::{InstalledPluginInfo, PluginKind};

use crate::error::ToolsError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedSkillPackFile {
    pub plugin_id: String,
    pub relative_path: String,
    pub content: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedSkillPack {
    pub plugin_id: String,
    pub name: String,
    pub version: String,
    pub instructions: Vec<LoadedSkillPackFile>,
    pub templates: Vec<LoadedSkillPackFile>,
}

pub fn load_skill_packs_from_store(
    store: &PluginStore,
) -> Result<Vec<LoadedSkillPack>, ToolsError> {
    let installed = store.list_installed(false)?;
    load_enabled_skill_packs(&installed)
}

pub fn load_enabled_skill_packs(
    installed: &[InstalledPluginInfo],
) -> Result<Vec<LoadedSkillPack>, ToolsError> {
    let mut enabled_packs: Vec<&InstalledPluginInfo> = installed
        .iter()
        .filter(|info| info.enabled && info.manifest.kind == PluginKind::SkillPack)
        .collect();
    enabled_packs.sort_by(|a, b| a.manifest.id.cmp(&b.manifest.id));

    let mut loaded = Vec::with_capacity(enabled_packs.len());
    for info in enabled_packs {
        let Some(spec) = &info.manifest.skill_pack else {
            return Err(PluginError::InvalidManifest(format!(
                "skill_pack plugin `{}` missing [skill_pack] section",
                info.manifest.id
            ))
            .into());
        };

        let root = PathBuf::from(&info.install_dir);
        let instructions = read_confined_files(&info.manifest.id, &root, &spec.instructions)?;
        let templates = read_confined_files(&info.manifest.id, &root, &spec.templates)?;

        loaded.push(LoadedSkillPack {
            plugin_id: info.manifest.id.clone(),
            name: info.manifest.name.clone(),
            version: info.manifest.version.clone(),
            instructions,
            templates,
        });
    }

    Ok(loaded)
}

pub fn render_skill_pack_prompt_prefix(packs: &[LoadedSkillPack]) -> String {
    let mut all_files: Vec<&LoadedSkillPackFile> = packs
        .iter()
        .flat_map(|pack| pack.instructions.iter())
        .collect();
    all_files.sort_by(|a, b| {
        a.plugin_id
            .cmp(&b.plugin_id)
            .then_with(|| a.relative_path.cmp(&b.relative_path))
    });

    all_files
        .into_iter()
        .map(|file| {
            format!(
                "# Plugin: {} ({})\n\n{}",
                file.plugin_id,
                file.relative_path,
                file.content.trim()
            )
        })
        .collect::<Vec<_>>()
        .join("\n\n---\n\n")
}

fn read_confined_files(
    plugin_id: &str,
    plugin_root: &Path,
    paths: &[String],
) -> Result<Vec<LoadedSkillPackFile>, ToolsError> {
    let canonical_root = fs::canonicalize(plugin_root)?;
    let mut normalized_entries: Vec<(String, PathBuf)> = Vec::with_capacity(paths.len());

    for raw in paths {
        let rel = validate_relative_plugin_path(plugin_id, raw)?;
        let normalized_display = rel.to_string_lossy().replace('\\', "/");
        normalized_entries.push((normalized_display, rel));
    }

    normalized_entries.sort_by(|a, b| a.0.cmp(&b.0));

    let mut files = Vec::with_capacity(normalized_entries.len());
    for (relative_path, rel_buf) in normalized_entries {
        let candidate = canonical_root.join(&rel_buf);
        let canonical_target = fs::canonicalize(&candidate)?;
        if !canonical_target.starts_with(&canonical_root) {
            return Err(PluginError::PathTraversal {
                plugin_id: plugin_id.to_string(),
                path: relative_path,
            }
            .into());
        }
        let content = fs::read_to_string(&canonical_target)?;
        files.push(LoadedSkillPackFile {
            plugin_id: plugin_id.to_string(),
            relative_path,
            content,
        });
    }

    Ok(files)
}
