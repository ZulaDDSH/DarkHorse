pub mod manifest;
pub mod registry;
pub mod store;

use std::path::PathBuf;

use agent_protocol::PluginKind;
use directories::BaseDirs;
use thiserror::Error;

pub use manifest::{
    parse_manifest, parse_manifest_catalog, validate_manifest_catalog,
    validate_relative_plugin_path, validate_supported_kind,
};
pub use registry::{CURATED_REGISTRY_NAME, DiscoveredPlugin, GitRegistry, default_curated_plugins};
pub use store::PluginStore;

pub const DEFAULT_REGISTRY_URL: &str = "https://github.com/ZulaDDSH/darkhorse-plugins.git";

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum PluginError {
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),

    #[error("failed to parse plugin.toml: {0}")]
    TomlParse(#[from] toml::de::Error),

    #[error("failed to serialize or parse plugin state: {0}")]
    Json(#[from] serde_json::Error),

    #[error("unsupported plugin schema_version {found}; expected {expected}")]
    UnsupportedSchemaVersion { found: u32, expected: u32 },

    #[error("invalid plugin manifest: {0}")]
    InvalidManifest(String),

    #[error("plugin `{plugin_id}` contains unsafe relative path `{path}`")]
    PathTraversal { plugin_id: String, path: String },

    #[error("plugin `{plugin_id}` of kind `{kind:?}` is not yet supported: {reason}")]
    NotYetSupported {
        plugin_id: String,
        kind: PluginKind,
        reason: String,
    },

    #[error("plugin not found: {0}")]
    PluginNotFound(String),

    #[error("plugin registry has not been synced yet")]
    RegistryNotSynced,

    #[error("git command `{command}` failed: {stderr}")]
    GitFailed { command: String, stderr: String },
}

pub fn default_darkhorse_dir() -> PathBuf {
    BaseDirs::new().map_or_else(
        || PathBuf::from(".darkhorse"),
        |dirs| dirs.home_dir().join(".darkhorse"),
    )
}
