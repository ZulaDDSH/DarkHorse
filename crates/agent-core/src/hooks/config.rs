use std::fs;
use std::path::Path;

use agent_protocol::{HookDefinition, HookEvent};
use globset::Glob;
use serde::{Deserialize, Serialize};

use crate::error::CoreError;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HooksConfigFile {
    #[serde(default)]
    pub hooks: Vec<HookDefinition>,
}

pub fn parse_hooks_toml_str(path: &Path, raw: &str) -> Result<Vec<HookDefinition>, CoreError> {
    let parsed: HooksConfigFile = toml::from_str(raw).map_err(|err| {
        CoreError::InvalidConfig(format!(
            "failed to parse hooks config `{}`: {err}",
            path.display()
        ))
    })?;
    Ok(parsed.hooks)
}

pub fn load_hooks_toml(path: &Path) -> Result<Vec<HookDefinition>, CoreError> {
    if !path.is_file() {
        return Ok(Vec::new());
    }
    let raw = fs::read_to_string(path)?;
    parse_hooks_toml_str(path, &raw)
}

pub fn save_hooks_toml(path: &Path, hooks: &[HookDefinition]) -> Result<(), CoreError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let body = toml::to_string_pretty(&HooksConfigFile {
        hooks: hooks.to_vec(),
    })
    .map_err(|err| CoreError::InvalidConfig(format!("failed to serialize hooks.toml: {err}")))?;
    let tmp = path.with_extension("toml.tmp");
    fs::write(&tmp, body)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

pub fn load_effective_hooks(
    global_dir: &Path,
    workspace_dir: &Path,
) -> Result<Vec<HookDefinition>, CoreError> {
    let mut global_hooks = load_hooks_toml(&global_dir.join("hooks.toml"))?;
    global_hooks.retain(|h| h.enabled);
    global_hooks.sort_by(|a, b| a.name.cmp(&b.name));

    let mut project_hooks = load_hooks_toml(&workspace_dir.join(".darkhorse").join("hooks.toml"))?;
    project_hooks.retain(|h| h.enabled);
    project_hooks.sort_by(|a, b| a.name.cmp(&b.name));

    global_hooks.extend(project_hooks);
    Ok(global_hooks)
}

pub fn matches_hook(
    hook: &HookDefinition,
    event: HookEvent,
    tool_name: &str,
    target_path: Option<&str>,
) -> bool {
    if !hook.enabled || hook.event != event {
        return false;
    }
    let tool_matches = Glob::new(&hook.tool_glob)
        .ok()
        .map(|g| g.compile_matcher())
        .is_some_and(|m| m.is_match(tool_name));
    if !tool_matches {
        return false;
    }
    if let Some(path_glob) = hook.path_glob.as_deref() {
        let Some(path) = target_path else {
            return false;
        };
        let normalized = path.replace('\\', "/");
        return Glob::new(path_glob)
            .ok()
            .map(|g| g.compile_matcher())
            .is_some_and(|m| m.is_match(&normalized));
    }
    true
}
