use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

const MAX_HOOKS: usize = 500;
const MAX_CONFIG_FILE_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HookConfig {
    pub id: String,
    pub name: String,
    pub event: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matcher: Option<String>,
    pub command: String,
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    #[serde(default = "default_source")]
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

fn default_enabled() -> bool {
    true
}

fn default_source() -> String {
    "custom".to_owned()
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

pub fn default_hooks_store_path() -> PathBuf {
    if let Some(home) = home_dir() {
        home.join(".darkhorse").join("hooks.json")
    } else {
        PathBuf::from(".darkhorse").join("hooks.json")
    }
}

pub fn load_hooks_from(path: &Path) -> Result<Vec<HookConfig>, String> {
    if !path.is_file() {
        return Ok(Vec::new());
    }
    let meta = fs::metadata(path).map_err(|err| format!("failed to stat hooks store: {err}"))?;
    if meta.len() > MAX_CONFIG_FILE_BYTES {
        return Err("hooks store exceeds 2 MiB safety limit".to_owned());
    }
    let raw =
        fs::read_to_string(path).map_err(|err| format!("failed to read hooks store: {err}"))?;
    let hooks: Vec<HookConfig> =
        serde_json::from_str(&raw).map_err(|err| format!("failed to parse hooks store: {err}"))?;
    Ok(hooks.into_iter().take(MAX_HOOKS).collect())
}

pub fn save_hooks_to(path: &Path, hooks: &[HookConfig]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| format!("failed to create hooks directory: {err}"))?;
    }
    let bounded: Vec<&HookConfig> = hooks.iter().take(MAX_HOOKS).collect();
    let serialized = serde_json::to_string_pretty(&bounded)
        .map_err(|err| format!("failed to serialize hooks: {err}"))?;
    fs::write(path, serialized).map_err(|err| format!("failed to write hooks store: {err}"))
}

pub fn list_hooks() -> Result<Vec<HookConfig>, String> {
    load_hooks_from(&default_hooks_store_path())
}

pub fn upsert_hook_at(path: &Path, mut hook: HookConfig) -> Result<Vec<HookConfig>, String> {
    let trimmed_name = hook.name.trim().to_owned();
    let trimmed_event = hook.event.trim().to_owned();
    let trimmed_command = hook.command.trim().to_owned();
    hook.name = trimmed_name;
    hook.event = trimmed_event;
    hook.command = trimmed_command;
    if hook.event.is_empty() {
        return Err("hook event is required".to_owned());
    }
    if hook.command.is_empty() {
        return Err("hook command is required".to_owned());
    }
    if hook.name.is_empty() {
        hook.name = derive_hook_name(&hook.event, hook.matcher.as_deref(), &hook.command);
    }
    if hook.id.trim().is_empty() {
        hook.id = format!("hook-{}", uuid::Uuid::new_v4());
    }

    let mut hooks = load_hooks_from(path)?;
    if let Some(existing) = hooks.iter_mut().find(|h| h.id == hook.id) {
        *existing = hook;
    } else {
        if hooks.len() >= MAX_HOOKS {
            return Err(format!("maximum hook limit ({MAX_HOOKS}) reached"));
        }
        hooks.push(hook);
    }
    save_hooks_to(path, &hooks)?;
    Ok(hooks)
}

pub fn import_hooks_at(path: &Path, incoming: Vec<HookConfig>) -> Result<Vec<HookConfig>, String> {
    let mut hooks = load_hooks_from(path)?;
    let mut seen: HashSet<(String, String, String)> = hooks.iter().map(dedup_key).collect();

    for mut hook in incoming {
        if hooks.len() >= MAX_HOOKS {
            break;
        }
        let trimmed_event = hook.event.trim().to_owned();
        let trimmed_command = hook.command.trim().to_owned();
        hook.event = trimmed_event;
        hook.command = trimmed_command;
        if hook.event.is_empty() || hook.command.is_empty() {
            continue;
        }
        if hook.name.trim().is_empty() {
            hook.name = derive_hook_name(&hook.event, hook.matcher.as_deref(), &hook.command);
        }
        if hook.id.trim().is_empty() {
            hook.id = format!("hook-{}", uuid::Uuid::new_v4());
        }
        let key = dedup_key(&hook);
        if seen.insert(key) {
            hooks.push(hook);
        }
    }

    save_hooks_to(path, &hooks)?;
    Ok(hooks)
}

pub fn toggle_hook_at(path: &Path, id: &str, enabled: bool) -> Result<Vec<HookConfig>, String> {
    let mut hooks = load_hooks_from(path)?;
    let Some(target) = hooks.iter_mut().find(|h| h.id == id) else {
        return Err(format!("hook `{id}` not found"));
    };
    target.enabled = enabled;
    save_hooks_to(path, &hooks)?;
    Ok(hooks)
}

pub fn delete_hook_at(path: &Path, id: &str) -> Result<Vec<HookConfig>, String> {
    let mut hooks = load_hooks_from(path)?;
    let before = hooks.len();
    hooks.retain(|h| h.id != id);
    if hooks.len() == before {
        return Err(format!("hook `{id}` not found"));
    }
    save_hooks_to(path, &hooks)?;
    Ok(hooks)
}

pub fn discover_machine_hooks(workspace: Option<&Path>) -> Vec<HookConfig> {
    let mut candidates: Vec<(String, PathBuf)> = Vec::new();

    if let Some(home) = home_dir() {
        candidates.push((
            "claude".to_owned(),
            home.join(".claude").join("settings.json"),
        ));
        candidates.push((
            "claude".to_owned(),
            home.join(".claude").join("settings.local.json"),
        ));
        candidates.push((
            "gemini".to_owned(),
            home.join(".gemini").join("settings.json"),
        ));
        candidates.push((
            "antigravity".to_owned(),
            home.join(".gemini").join("antigravity").join("hooks.json"),
        ));
        candidates.push((
            "antigravity".to_owned(),
            home.join(".gemini").join("config").join("hooks.json"),
        ));
        candidates.push(("codex".to_owned(), home.join(".codex").join("hooks.json")));
        candidates.push(("agents".to_owned(), home.join(".agents").join("hooks.json")));

        let plugins_dir = home.join(".gemini").join("config").join("plugins");
        if let Ok(entries) = fs::read_dir(&plugins_dir) {
            for entry in entries.flatten() {
                let hooks_dir = entry.path().join("hooks");
                if let Ok(hook_files) = fs::read_dir(&hooks_dir) {
                    for hf in hook_files.flatten() {
                        let p = hf.path();
                        if p.extension().and_then(|e| e.to_str()) == Some("json") {
                            candidates.push(("antigravity".to_owned(), p));
                        }
                    }
                }
            }
        }
    }

    if let Some(ws) = workspace {
        candidates.push((
            "workspace".to_owned(),
            ws.join(".claude").join("settings.json"),
        ));
        candidates.push((
            "workspace".to_owned(),
            ws.join(".claude").join("settings.local.json"),
        ));
        candidates.push((
            "workspace".to_owned(),
            ws.join(".gemini").join("settings.json"),
        ));
        candidates.push((
            "workspace".to_owned(),
            ws.join(".darkhorse").join("hooks.json"),
        ));
    }

    let mut discovered = Vec::new();
    let mut seen: HashSet<(String, String, String)> = HashSet::new();

    for (source, path) in candidates {
        if !path.is_file() {
            continue;
        }
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        if meta.len() > MAX_CONFIG_FILE_BYTES {
            continue;
        }
        let Ok(raw) = fs::read_to_string(&path) else {
            continue;
        };
        let Ok(json) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        let mut parsed = parse_hooks_json(&json, &source, &path);
        for hook in parsed.drain(..) {
            let key = dedup_key(&hook);
            if seen.insert(key) {
                discovered.push(hook);
            }
        }
    }

    discovered
}

fn dedup_key(hook: &HookConfig) -> (String, String, String) {
    (
        hook.event.trim().to_ascii_lowercase(),
        hook.matcher
            .as_deref()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase(),
        hook.command.trim().to_owned(),
    )
}

fn derive_hook_name(event: &str, matcher: Option<&str>, command: &str) -> String {
    let base = command
        .split_whitespace()
        .find(|part| {
            Path::new(part).extension().is_some_and(|ext| {
                ext.eq_ignore_ascii_case("mjs")
                    || ext.eq_ignore_ascii_case("js")
                    || ext.eq_ignore_ascii_case("sh")
                    || ext.eq_ignore_ascii_case("ps1")
                    || ext.eq_ignore_ascii_case("py")
            })
        })
        .and_then(|p| Path::new(p).file_stem().and_then(|s| s.to_str()))
        .map(str::to_owned);

    if let Some(stem) = base {
        return stem;
    }

    match matcher.map(str::trim).filter(|m| !m.is_empty()) {
        Some(m) => format!("{event} ({m})"),
        None => event.to_owned(),
    }
}

pub fn parse_hooks_json(root: &Value, source: &str, source_path: &Path) -> Vec<HookConfig> {
    let mut out = Vec::new();
    let path_str = source_path.to_string_lossy().into_owned();

    if let Some(arr) = root.as_array() {
        for item in arr {
            if let Some(hook) = parse_flat_hook_object(item, None, source, &path_str) {
                out.push(hook);
            }
        }
        return out;
    }

    let hooks_node = root.get("hooks").unwrap_or(root);
    let Some(map) = hooks_node.as_object() else {
        return out;
    };

    for (event_name, entry_val) in map {
        let Some(entries) = entry_val.as_array() else {
            continue;
        };
        for entry in entries {
            let matcher = entry
                .get("matcher")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            let description = entry
                .get("description")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);

            if let Some(nested) = entry.get("hooks").and_then(Value::as_array) {
                for inner in nested {
                    let Some(cmd) = inner
                        .get("command")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    else {
                        continue;
                    };
                    let inner_name = inner
                        .get("name")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map_or_else(
                            || derive_hook_name(event_name, matcher.as_deref(), cmd),
                            str::to_owned,
                        );
                    let inner_desc = inner
                        .get("description")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                        .or_else(|| description.clone());
                    let enabled = inner
                        .get("enabled")
                        .and_then(Value::as_bool)
                        .unwrap_or(true);
                    out.push(HookConfig {
                        id: stable_discovered_id(source, event_name, matcher.as_deref(), cmd),
                        name: inner_name,
                        event: event_name.clone(),
                        matcher: matcher.clone(),
                        command: cmd.to_owned(),
                        enabled,
                        source: source.to_owned(),
                        source_path: Some(path_str.clone()),
                        description: inner_desc,
                    });
                }
            } else if let Some(hook) =
                parse_flat_hook_object(entry, Some(event_name), source, &path_str)
            {
                out.push(hook);
            }
        }
    }

    out
}

fn parse_flat_hook_object(
    obj: &Value,
    fallback_event: Option<&str>,
    source: &str,
    path_str: &str,
) -> Option<HookConfig> {
    let cmd = obj
        .get("command")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    let event = obj
        .get("event")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(fallback_event)?;
    let matcher = obj
        .get("matcher")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let name = obj
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map_or_else(
            || derive_hook_name(event, matcher.as_deref(), cmd),
            str::to_owned,
        );
    let description = obj
        .get("description")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let enabled = obj.get("enabled").and_then(Value::as_bool).unwrap_or(true);
    Some(HookConfig {
        id: stable_discovered_id(source, event, matcher.as_deref(), cmd),
        name,
        event: event.to_owned(),
        matcher,
        command: cmd.to_owned(),
        enabled,
        source: source.to_owned(),
        source_path: Some(path_str.to_owned()),
        description,
    })
}

fn stable_discovered_id(source: &str, event: &str, matcher: Option<&str>, command: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in source
        .bytes()
        .chain(*b":")
        .chain(event.bytes())
        .chain(*b":")
        .chain(matcher.unwrap_or_default().bytes())
        .chain(*b":")
        .chain(command.bytes())
    {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("imported-{source}-{hash:016x}")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn parses_claude_and_antigravity_hook_schemas() {
        let sample = json!({
            "hooks": {
                "PreToolUse": [
                    {
                        "matcher": "Bash|Write",
                        "hooks": [
                            { "type": "command", "command": "node C:/hooks/guard.mjs" }
                        ]
                    }
                ],
                "SessionStart": [
                    { "command": "node C:/hooks/plain-talk.mjs", "description": "Inject rules" }
                ]
            }
        });

        let parsed = parse_hooks_json(&sample, "claude", Path::new("~/.claude/settings.json"));
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].event, "PreToolUse");
        assert_eq!(parsed[0].matcher.as_deref(), Some("Bash|Write"));
        assert_eq!(parsed[0].name, "guard");
        assert_eq!(parsed[1].event, "SessionStart");
        assert_eq!(parsed[1].name, "plain-talk");
    }

    #[test]
    fn store_upsert_import_dedup_toggle_and_delete() -> Result<(), Box<dyn std::error::Error>> {
        let tmp = tempfile::tempdir()?;
        let store = tmp.path().join("hooks.json");

        let h1 = HookConfig {
            id: "h-1".to_owned(),
            name: "Lint check".to_owned(),
            event: "PostToolUse".to_owned(),
            matcher: Some("edit_file".to_owned()),
            command: "cargo clippy".to_owned(),
            enabled: true,
            source: "custom".to_owned(),
            source_path: None,
            description: None,
        };

        let list = upsert_hook_at(&store, h1.clone())?;
        assert_eq!(list.len(), 1);

        let dup = HookConfig {
            id: "h-dup".to_owned(),
            ..h1.clone()
        };
        let list = import_hooks_at(&store, vec![dup])?;
        assert_eq!(list.len(), 1);

        let list = toggle_hook_at(&store, "h-1", false)?;
        assert!(!list[0].enabled);

        let list = delete_hook_at(&store, "h-1")?;
        assert_eq!(list.len(), 0);
        Ok(())
    }
}
