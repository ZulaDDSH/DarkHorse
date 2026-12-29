use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use agent_protocol::ExecutionBackendConfig;
use serde::{Deserialize, Serialize};

use crate::error::CoreError;
use crate::plugins::default_darkhorse_dir;

pub const DEFAULT_PROFILE_NAME: &str = "default";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ProfileConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fast_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_base_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub daily_max_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub daily_max_usd: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u64>,
    #[serde(default)]
    pub execution_backend: ExecutionBackendConfig,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfilePaths {
    name: String,
    root: PathBuf,
}

impl ProfilePaths {
    pub fn from_base(base_dir: &Path, name: &str) -> Result<Self, CoreError> {
        let valid = validate_profile_name(name)?;
        let root = base_dir.join("profiles").join(&valid);
        Ok(Self { name: valid, root })
    }

    pub fn resolve(override_name: Option<&str>) -> Result<Self, CoreError> {
        let base = default_darkhorse_dir();
        let manager = ProfileManager::new(base);
        manager.resolve_profile(override_name)
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn config_toml(&self) -> PathBuf {
        self.root.join("config.toml")
    }

    pub fn env_file(&self) -> PathBuf {
        self.root.join(".env")
    }

    pub fn memory_dir(&self) -> PathBuf {
        self.root.join("memory")
    }

    pub fn skills_dir(&self) -> PathBuf {
        self.root.join("skills")
    }

    pub fn hooks_toml(&self) -> PathBuf {
        self.root.join("hooks.toml")
    }

    pub fn schedules_toml(&self) -> PathBuf {
        self.root.join("schedules.toml")
    }

    pub fn sessions_dir(&self) -> PathBuf {
        self.root.join("sessions")
    }

    pub fn budget_db(&self) -> PathBuf {
        self.root.join("budget.db")
    }

    pub fn ensure_dirs(&self) -> Result<(), CoreError> {
        fs::create_dir_all(&self.root)?;
        fs::create_dir_all(self.memory_dir())?;
        fs::create_dir_all(self.skills_dir())?;
        fs::create_dir_all(self.sessions_dir())?;
        Ok(())
    }

    pub fn load_config(&self) -> Result<ProfileConfig, CoreError> {
        let path = self.config_toml();
        if !path.is_file() {
            return Ok(ProfileConfig::default());
        }
        let raw = fs::read_to_string(&path)?;
        toml::from_str(&raw).map_err(|err| {
            CoreError::InvalidConfig(format!(
                "failed to parse profile config `{}`: {err}",
                path.display()
            ))
        })
    }

    pub fn save_config(&self, config: &ProfileConfig) -> Result<(), CoreError> {
        self.ensure_dirs()?;
        let body = toml::to_string_pretty(config).map_err(|err| {
            CoreError::InvalidConfig(format!("failed to serialize config: {err}"))
        })?;
        let path = self.config_toml();
        let tmp = path.with_extension("toml.tmp");
        fs::write(&tmp, body)?;
        fs::rename(&tmp, &path)?;
        Ok(())
    }

    pub fn load_env_secrets(&self) -> Result<BTreeMap<String, String>, CoreError> {
        let path = self.env_file();
        if !path.is_file() {
            return Ok(BTreeMap::new());
        }
        let raw = fs::read_to_string(&path)?;
        let mut map = BTreeMap::new();
        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = trimmed.split_once('=') {
                let key = k.trim().to_owned();
                let val = v.trim().trim_matches('"').trim_matches('\'').to_owned();
                if !key.is_empty() {
                    map.insert(key, val);
                }
            }
        }
        Ok(map)
    }

    pub fn write_env_secrets(&self, secrets: &BTreeMap<String, String>) -> Result<(), CoreError> {
        self.ensure_dirs()?;
        let mut body = String::new();
        for (k, v) in secrets {
            let cleaned = v.replace(['\n', '\r'], "");
            body.push_str(k);
            body.push('=');
            body.push_str(&cleaned);
            body.push('\n');
        }
        let path = self.env_file();
        let tmp = path.with_extension("env.tmp");
        fs::write(&tmp, body)?;
        restrict_secret_file_perms(&tmp)?;
        fs::rename(&tmp, &path)?;
        restrict_secret_file_perms(&path)?;
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct ProfileManager {
    base_dir: PathBuf,
}

impl ProfileManager {
    pub fn new(base_dir: PathBuf) -> Self {
        Self { base_dir }
    }

    pub fn default_home() -> Self {
        Self::new(default_darkhorse_dir())
    }

    pub fn base_dir(&self) -> &Path {
        &self.base_dir
    }

    pub fn active_profile_name(&self) -> String {
        if let Ok(env_name) = std::env::var("DARKHORSE_PROFILE") {
            if let Ok(valid) = validate_profile_name(&env_name) {
                return valid;
            }
        }
        let marker = self.base_dir.join("active_profile");
        if let Ok(raw) = fs::read_to_string(&marker) {
            if let Ok(valid) = validate_profile_name(raw.trim()) {
                return valid;
            }
        }
        DEFAULT_PROFILE_NAME.to_owned()
    }

    pub fn resolve_profile(&self, override_name: Option<&str>) -> Result<ProfilePaths, CoreError> {
        let name = match override_name {
            Some(n) if !n.trim().is_empty() => validate_profile_name(n)?,
            _ => self.active_profile_name(),
        };
        ProfilePaths::from_base(&self.base_dir, &name)
    }

    pub fn list_profiles(&self) -> Result<Vec<String>, CoreError> {
        let profiles_dir = self.base_dir.join("profiles");
        let mut names = Vec::new();
        if profiles_dir.is_dir() {
            for entry in fs::read_dir(&profiles_dir)? {
                let entry = entry?;
                if entry.path().is_dir() {
                    if let Some(name) = entry.file_name().to_str() {
                        names.push(name.to_owned());
                    }
                }
            }
        }
        if !names.iter().any(|n| n == DEFAULT_PROFILE_NAME) {
            names.push(DEFAULT_PROFILE_NAME.to_owned());
        }
        names.sort();
        Ok(names)
    }

    pub fn create_profile(&self, name: &str) -> Result<ProfilePaths, CoreError> {
        let paths = ProfilePaths::from_base(&self.base_dir, name)?;
        paths.ensure_dirs()?;
        if !paths.config_toml().is_file() {
            paths.save_config(&ProfileConfig::default())?;
        }
        Ok(paths)
    }

    pub fn use_profile(&self, name: &str) -> Result<ProfilePaths, CoreError> {
        let paths = self.create_profile(name)?;
        fs::create_dir_all(&self.base_dir)?;
        fs::write(self.base_dir.join("active_profile"), paths.name())?;
        Ok(paths)
    }

    pub fn delete_profile(&self, name: &str) -> Result<bool, CoreError> {
        let valid = validate_profile_name(name)?;
        if valid == DEFAULT_PROFILE_NAME {
            return Err(CoreError::InvalidConfig(
                "cannot delete the `default` profile".to_owned(),
            ));
        }
        let dir = self.base_dir.join("profiles").join(&valid);
        if !dir.exists() {
            return Ok(false);
        }
        fs::remove_dir_all(&dir)?;
        if self.active_profile_name() == valid {
            let _ = fs::write(self.base_dir.join("active_profile"), DEFAULT_PROFILE_NAME);
        }
        Ok(true)
    }
}

pub fn validate_profile_name(raw: &str) -> Result<String, CoreError> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > 64
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(CoreError::InvalidConfig(format!(
            "invalid profile name `{raw}`: use 1-64 ASCII letters, digits, `-`, or `_`"
        )));
    }
    Ok(trimmed.to_ascii_lowercase())
}

#[cfg(unix)]
fn restrict_secret_file_perms(path: &Path) -> Result<(), CoreError> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    Ok(())
}

#[cfg(not(unix))]
#[allow(clippy::unnecessary_wraps)]
fn restrict_secret_file_perms(_path: &Path) -> Result<(), CoreError> {
    Ok(())
}
