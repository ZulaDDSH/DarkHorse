use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use agent_protocol::ProviderKind;
use chrono::{DateTime, Utc};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

use crate::error::CoreError;

pub fn provider_key(provider: &ProviderKind) -> String {
    match provider {
        ProviderKind::Anthropic => "anthropic".to_owned(),
        ProviderKind::OpenAi => "openai".to_owned(),
        ProviderKind::OpenAiCompatible => "openai_compatible".to_owned(),
        ProviderKind::Custom(name) => format!("custom:{}", name.trim().to_ascii_lowercase()),
        _ => "unknown".to_owned(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredToken {
    pub access_token: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<DateTime<Utc>>,
    #[serde(default = "default_token_type")]
    pub token_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

pub(crate) fn default_token_type() -> String {
    "Bearer".to_owned()
}

impl StoredToken {
    pub fn is_expired(&self) -> bool {
        self.expires_at
            .is_some_and(|exp| exp <= Utc::now() + chrono::Duration::seconds(30))
    }
}

#[derive(Debug, Clone)]
pub struct CredentialStore {
    path: PathBuf,
}

impl CredentialStore {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn default_store() -> Result<Self, CoreError> {
        let dirs = ProjectDirs::from("dev", "darkhorse", "DarkHorse").ok_or_else(|| {
            CoreError::InvalidConfig("unable to resolve OS config directory".to_owned())
        })?;
        Ok(Self::new(dirs.config_dir().join("credentials.json")))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn list(&self) -> Result<BTreeMap<String, StoredToken>, CoreError> {
        if !self.path.is_file() {
            return Ok(BTreeMap::new());
        }
        let raw = fs::read_to_string(&self.path)?;
        if raw.trim().is_empty() {
            return Ok(BTreeMap::new());
        }
        let map = serde_json::from_str(&raw)?;
        Ok(map)
    }

    pub fn get(&self, provider: &ProviderKind) -> Result<Option<StoredToken>, CoreError> {
        let map = self.list()?;
        Ok(map.get(&provider_key(provider)).cloned())
    }

    pub fn set(&self, provider: &ProviderKind, token: StoredToken) -> Result<(), CoreError> {
        let mut map = self.list()?;
        map.insert(provider_key(provider), token);
        self.write_map(&map)
    }

    pub fn remove(&self, provider: &ProviderKind) -> Result<bool, CoreError> {
        let mut map = self.list()?;
        let removed = map.remove(&provider_key(provider)).is_some();
        if removed {
            self.write_map(&map)?;
        }
        Ok(removed)
    }

    fn write_map(&self, map: &BTreeMap<String, StoredToken>) -> Result<(), CoreError> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let serialized = serde_json::to_string_pretty(map)?;
        let tmp_path = self.path.with_extension("json.tmp");
        fs::write(&tmp_path, serialized)?;
        restrict_file_permissions(&tmp_path)?;
        fs::rename(&tmp_path, &self.path)?;
        restrict_file_permissions(&self.path)?;
        Ok(())
    }
}

#[cfg(unix)]
fn restrict_file_permissions(path: &Path) -> Result<(), CoreError> {
    use std::os::unix::fs::PermissionsExt as _;
    let perms = fs::Permissions::from_mode(0o600);
    fs::set_permissions(path, perms)?;
    Ok(())
}

#[cfg(not(unix))]
#[allow(clippy::unnecessary_wraps)]
fn restrict_file_permissions(_path: &Path) -> Result<(), CoreError> {
    Ok(())
}
