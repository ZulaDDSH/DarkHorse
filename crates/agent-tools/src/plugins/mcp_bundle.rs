use std::collections::BTreeMap;

use agent_core::{PluginError, validate_supported_kind};
use agent_protocol::{
    InstalledPluginInfo, McpServerConfig, McpTransport, PluginKind, PluginMcpTransport,
};

use crate::error::ToolsError;

pub fn load_mcp_bundle_config<F>(
    info: &InstalledPluginInfo,
    env_lookup: F,
) -> Result<McpServerConfig, ToolsError>
where
    F: Fn(&str) -> Option<String>,
{
    validate_supported_kind(&info.manifest)?;

    if info.manifest.kind != PluginKind::McpBundle {
        return Err(PluginError::InvalidManifest(format!(
            "plugin `{}` has kind `{:?}`, expected `mcp_bundle`",
            info.manifest.id, info.manifest.kind
        ))
        .into());
    }

    let Some(spec) = &info.manifest.mcp_bundle else {
        return Err(PluginError::InvalidManifest(format!(
            "mcp_bundle plugin `{}` is missing [mcp_bundle] section",
            info.manifest.id
        ))
        .into());
    };

    if spec.command.trim().is_empty() {
        return Err(PluginError::InvalidManifest(format!(
            "mcp_bundle plugin `{}` has an empty command",
            info.manifest.id
        ))
        .into());
    }

    let mut env = BTreeMap::new();
    for var_name in &info.manifest.capabilities.env_vars {
        let trimmed = var_name.trim();
        if trimmed.is_empty()
            || !trimmed
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            return Err(PluginError::InvalidManifest(format!(
                "mcp_bundle plugin `{}` declares invalid env var `{var_name}`",
                info.manifest.id
            ))
            .into());
        }
        if let Some(value) = env_lookup(trimmed) {
            env.insert(trimmed.to_string(), value);
        }
    }

    let transport = match spec.transport {
        PluginMcpTransport::Stdio => McpTransport::Stdio {
            command: spec.command.clone(),
            args: spec.args.clone(),
            env,
        },
        PluginMcpTransport::Http => {
            if !spec.command.starts_with("http://") && !spec.command.starts_with("https://") {
                return Err(PluginError::InvalidManifest(format!(
                    "mcp_bundle plugin `{}` with http transport must use an http(s) URL in `command`",
                    info.manifest.id
                ))
                .into());
            }
            McpTransport::StreamableHttp {
                url: spec.command.clone(),
                headers: BTreeMap::new(),
            }
        }
        other => {
            return Err(PluginError::InvalidManifest(format!(
                "mcp_bundle plugin `{}` uses unsupported transport `{other:?}`",
                info.manifest.id
            ))
            .into());
        }
    };

    Ok(McpServerConfig {
        name: info.manifest.id.clone(),
        enabled: info.enabled,
        transport,
    })
}

pub fn load_enabled_mcp_bundles(
    installed: &[InstalledPluginInfo],
) -> Result<Vec<McpServerConfig>, ToolsError> {
    load_enabled_mcp_bundles_with_env(installed, |key| std::env::var(key).ok())
}

pub fn load_enabled_mcp_bundles_with_env<F>(
    installed: &[InstalledPluginInfo],
    env_lookup: F,
) -> Result<Vec<McpServerConfig>, ToolsError>
where
    F: Fn(&str) -> Option<String>,
{
    let mut enabled_bundles: Vec<&InstalledPluginInfo> = installed
        .iter()
        .filter(|info| info.enabled && info.manifest.kind == PluginKind::McpBundle)
        .collect();
    enabled_bundles.sort_by(|a, b| a.manifest.id.cmp(&b.manifest.id));

    let mut configs = Vec::with_capacity(enabled_bundles.len());
    for info in enabled_bundles {
        configs.push(load_mcp_bundle_config(info, &env_lookup)?);
    }
    Ok(configs)
}
