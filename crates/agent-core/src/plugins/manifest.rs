use std::path::{Component, Path, PathBuf};

use agent_protocol::{PLUGIN_SCHEMA_VERSION_V1, PluginKind, PluginManifest};

use crate::plugins::PluginError;

pub fn parse_manifest(toml_str: &str) -> Result<PluginManifest, PluginError> {
    let manifest = parse_manifest_catalog(toml_str)?;
    validate_supported_kind(&manifest)?;
    Ok(manifest)
}

pub fn parse_manifest_catalog(toml_str: &str) -> Result<PluginManifest, PluginError> {
    let manifest: PluginManifest = toml::from_str(toml_str)?;
    validate_manifest_catalog(&manifest)?;
    Ok(manifest)
}

pub fn validate_supported_kind(manifest: &PluginManifest) -> Result<(), PluginError> {
    match manifest.kind {
        PluginKind::SkillPack | PluginKind::McpBundle => Ok(()),
        PluginKind::WasmTool => Err(PluginError::NotYetSupported {
            plugin_id: manifest.id.clone(),
            kind: PluginKind::WasmTool,
            reason: "wasm_tool plugins are not yet supported in DarkHorse v1".to_string(),
        }),
        other => Err(PluginError::NotYetSupported {
            plugin_id: manifest.id.clone(),
            kind: other,
            reason: "plugin kind is not yet supported in this version of DarkHorse".to_string(),
        }),
    }
}

pub fn validate_manifest_catalog(manifest: &PluginManifest) -> Result<(), PluginError> {
    if manifest.schema_version != PLUGIN_SCHEMA_VERSION_V1 {
        return Err(PluginError::UnsupportedSchemaVersion {
            found: manifest.schema_version,
            expected: PLUGIN_SCHEMA_VERSION_V1,
        });
    }

    validate_plugin_id(&manifest.id)?;
    require_non_empty("name", &manifest.name)?;
    require_non_empty("version", &manifest.version)?;
    require_non_empty("author", &manifest.author)?;
    require_non_empty("license", &manifest.license)?;
    require_non_empty("min_darkhorse_version", &manifest.min_darkhorse_version)?;

    match manifest.kind {
        PluginKind::SkillPack => {
            if manifest.mcp_bundle.is_some() {
                return Err(PluginError::InvalidManifest(format!(
                    "skill_pack plugin `{}` must not define [mcp_bundle]",
                    manifest.id
                )));
            }
            let Some(spec) = &manifest.skill_pack else {
                return Err(PluginError::InvalidManifest(format!(
                    "skill_pack plugin `{}` must define [skill_pack]",
                    manifest.id
                )));
            };
            if spec.instructions.is_empty() && spec.templates.is_empty() {
                return Err(PluginError::InvalidManifest(format!(
                    "skill_pack plugin `{}` must declare at least one instruction or template",
                    manifest.id
                )));
            }
            for path in &spec.instructions {
                validate_relative_plugin_path(&manifest.id, path)?;
            }
            for path in &spec.templates {
                validate_relative_plugin_path(&manifest.id, path)?;
            }
        }
        PluginKind::McpBundle => {
            if manifest.skill_pack.is_some() {
                return Err(PluginError::InvalidManifest(format!(
                    "mcp_bundle plugin `{}` must not define [skill_pack]",
                    manifest.id
                )));
            }
            let Some(spec) = &manifest.mcp_bundle else {
                return Err(PluginError::InvalidManifest(format!(
                    "mcp_bundle plugin `{}` must define [mcp_bundle]",
                    manifest.id
                )));
            };
            if spec.command.trim().is_empty() {
                return Err(PluginError::InvalidManifest(format!(
                    "mcp_bundle plugin `{}` must specify a non-empty command",
                    manifest.id
                )));
            }
        }
        PluginKind::WasmTool if manifest.skill_pack.is_some() || manifest.mcp_bundle.is_some() => {
            return Err(PluginError::InvalidManifest(format!(
                "wasm_tool plugin `{}` must not define [skill_pack] or [mcp_bundle]",
                manifest.id
            )));
        }
        _ => {}
    }

    Ok(())
}

pub fn validate_relative_plugin_path(plugin_id: &str, raw: &str) -> Result<PathBuf, PluginError> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('/')
        || trimmed.starts_with('\\')
        || trimmed.contains(':')
        || trimmed.contains('\0')
    {
        return Err(PluginError::PathTraversal {
            plugin_id: plugin_id.to_string(),
            path: raw.to_string(),
        });
    }

    let normalized = trimmed.replace('\\', "/");
    let mut clean = PathBuf::new();
    let mut component_count = 0usize;

    for component in Path::new(&normalized).components() {
        match component {
            Component::Normal(part) => {
                clean.push(part);
                component_count += 1;
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(PluginError::PathTraversal {
                    plugin_id: plugin_id.to_string(),
                    path: raw.to_string(),
                });
            }
        }
    }

    if component_count == 0 {
        return Err(PluginError::PathTraversal {
            plugin_id: plugin_id.to_string(),
            path: raw.to_string(),
        });
    }

    Ok(clean)
}

pub(crate) fn validate_plugin_id(id: &str) -> Result<(), PluginError> {
    if id.is_empty() || id == "." || id == ".." || id.contains("..") {
        return Err(PluginError::InvalidManifest(format!(
            "invalid plugin id `{id}`"
        )));
    }
    let valid_chars = id
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'));
    if !valid_chars {
        return Err(PluginError::InvalidManifest(format!(
            "plugin id `{id}` must contain only ASCII letters, digits, '.', '-', or '_'"
        )));
    }
    Ok(())
}

fn require_non_empty(field: &str, value: &str) -> Result<(), PluginError> {
    if value.trim().is_empty() {
        return Err(PluginError::InvalidManifest(format!(
            "manifest field `{field}` must not be empty"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use agent_protocol::{PluginKind, PluginMcpTransport};

    use super::{parse_manifest, parse_manifest_catalog, validate_relative_plugin_path};
    use crate::plugins::PluginError;

    const POSTGRES_INSPECTOR_TOML: &str = r#"
schema_version = 1
id = "zuladdsh.postgres-inspector"
name = "Postgres Inspector"
version = "0.1.0"
kind = "mcp_bundle"
description = "Inspect PostgreSQL schemas and query plans"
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
"#;

    #[test]
    fn parses_canonical_postgres_inspector_manifest() -> Result<(), PluginError> {
        let manifest = parse_manifest(POSTGRES_INSPECTOR_TOML)?;
        assert_eq!(manifest.schema_version, 1);
        assert_eq!(manifest.id, "zuladdsh.postgres-inspector");
        assert_eq!(manifest.kind, PluginKind::McpBundle);
        assert_eq!(manifest.capabilities.env_vars, vec!["DATABASE_URL"]);
        let bundle = manifest
            .mcp_bundle
            .ok_or_else(|| PluginError::InvalidManifest("missing mcp_bundle".to_string()))?;
        assert_eq!(bundle.command, "npx");
        assert_eq!(bundle.transport, PluginMcpTransport::Stdio);
        Ok(())
    }

    #[test]
    fn rejects_unsupported_schema_version() {
        let raw = POSTGRES_INSPECTOR_TOML.replace("schema_version = 1", "schema_version = 2");
        let err = parse_manifest(&raw);
        assert!(matches!(
            err,
            Err(PluginError::UnsupportedSchemaVersion {
                found: 2,
                expected: 1
            })
        ));
    }

    #[test]
    fn rejects_wasm_tool_with_explicit_not_yet_supported() {
        let raw = r#"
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
        let catalog = parse_manifest_catalog(raw);
        assert!(catalog.is_ok());

        let parsed = parse_manifest(raw);
        assert!(matches!(
            parsed,
            Err(PluginError::NotYetSupported {
                kind: PluginKind::WasmTool,
                ..
            })
        ));
    }

    #[test]
    fn rejects_path_traversal_in_skill_pack() {
        let raw = r#"
schema_version = 1
id = "example.bad-pack"
name = "Bad Pack"
version = "0.1.0"
kind = "skill_pack"
description = "Attempts traversal"
author = "Example"
license = "MIT"
min_darkhorse_version = "0.1.0"

[skill_pack]
instructions = ["../secrets.md"]
templates = []
"#;
        assert!(matches!(
            parse_manifest(raw),
            Err(PluginError::PathTraversal { .. })
        ));
        assert!(validate_relative_plugin_path("p", "/etc/passwd").is_err());
        assert!(validate_relative_plugin_path("p", "C:\\Windows\\win.ini").is_err());
        assert!(validate_relative_plugin_path("p", "a\\..\\b").is_err());
        assert!(validate_relative_plugin_path("p", "instructions/guide.md").is_ok());
    }

    #[test]
    fn rejects_missing_kind_section() {
        let raw = r#"
schema_version = 1
id = "example.empty-pack"
name = "Empty Pack"
version = "0.1.0"
kind = "skill_pack"
description = "Missing section"
author = "Example"
license = "MIT"
min_darkhorse_version = "0.1.0"
"#;
        assert!(matches!(
            parse_manifest(raw),
            Err(PluginError::InvalidManifest(_))
        ));
    }
}
