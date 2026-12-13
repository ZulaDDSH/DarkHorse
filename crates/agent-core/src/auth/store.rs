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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredAccount {
    pub id: String,
    pub label: String,
    pub token: StoredToken,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CredentialFile {
    #[serde(default)]
    pub tokens: BTreeMap<String, StoredToken>,
    #[serde(default)]
    pub accounts: BTreeMap<String, Vec<StoredAccount>>,
    #[serde(default)]
    pub active_accounts: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct LegacyCredentialFile {
    #[serde(flatten)]
    tokens: BTreeMap<String, StoredToken>,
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

    fn load_file(&self) -> Result<CredentialFile, CoreError> {
        if !self.path.is_file() {
            return Ok(CredentialFile::default());
        }
        let raw = fs::read_to_string(&self.path)?;
        if raw.trim().is_empty() {
            return Ok(CredentialFile::default());
        }
        let value: serde_json::Value = serde_json::from_str(&raw)?;
        if value.get("tokens").is_some()
            || value.get("accounts").is_some()
            || value.get("active_accounts").is_some()
        {
            let file: CredentialFile = serde_json::from_str(&raw)?;
            return Ok(file);
        }
        let legacy: LegacyCredentialFile = serde_json::from_str(&raw)?;
        Ok(CredentialFile {
            tokens: legacy.tokens,
            accounts: BTreeMap::new(),
            active_accounts: BTreeMap::new(),
        })
    }

    fn write_file(&self, file: &CredentialFile) -> Result<(), CoreError> {
        if let Some(parent) = self.path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let serialized = serde_json::to_string_pretty(file)?;
        let tmp_path = self.path.with_extension("json.tmp");
        let write_result = (|| -> Result<(), CoreError> {
            write_private_file(&tmp_path, serialized.as_bytes())?;
            restrict_file_permissions(&tmp_path)?;
            fs::rename(&tmp_path, &self.path)?;
            restrict_file_permissions(&self.path)?;
            Ok(())
        })();
        if write_result.is_err() {
            let _ = fs::remove_file(&tmp_path);
        }
        write_result
    }

    pub fn list(&self) -> Result<BTreeMap<String, StoredToken>, CoreError> {
        Ok(self.load_file()?.tokens)
    }

    pub fn list_provider_keys(&self) -> Result<Vec<String>, CoreError> {
        let file = self.load_file()?;
        let mut keys: Vec<String> = file.tokens.keys().cloned().collect();
        for (key, entries) in &file.accounts {
            if !entries.is_empty() && !keys.contains(key) {
                keys.push(key.clone());
            }
        }
        Ok(keys)
    }

    fn legacy_key_aliases(key: &str) -> Vec<String> {
        let mut aliases = vec![key.to_owned()];
        if let Some(name) = key.strip_prefix("custom:") {
            for candidate in [
                format!("custom:{}", name.to_ascii_lowercase()),
                format!("custom:{}", name.to_ascii_uppercase()),
                format!(
                    "custom:{}",
                    name.split('_')
                        .map(|part| {
                            let mut chars = part.chars();
                            match chars.next() {
                                Some(first) => {
                                    first.to_ascii_uppercase().to_string()
                                        + &chars.as_str().to_ascii_lowercase()
                                }
                                None => String::new(),
                            }
                        })
                        .collect::<Vec<_>>()
                        .join("_")
                ),
            ] {
                if !aliases.contains(&candidate) {
                    aliases.push(candidate);
                }
            }
            if name.eq_ignore_ascii_case("github") {
                for candidate in ["custom:GitHub", "custom:github-mcp", "custom:GitHub-MCP"] {
                    if !aliases.contains(&candidate.to_owned()) {
                        aliases.push(candidate.to_owned());
                    }
                }
            }
            if name.eq_ignore_ascii_case("github-mcp") {
                for candidate in ["custom:GitHub", "custom:github"] {
                    if !aliases.contains(&candidate.to_owned()) {
                        aliases.push(candidate.to_owned());
                    }
                }
            }
        }
        aliases
    }

    fn account_keys(file: &CredentialFile, key: &str) -> Vec<String> {
        let mut keys = Vec::new();
        for candidate in Self::legacy_key_aliases(key) {
            if file.accounts.contains_key(&candidate) && !keys.contains(&candidate) {
                keys.push(candidate);
            }
        }
        if !keys.contains(&key.to_owned()) {
            keys.push(key.to_owned());
        }
        keys
    }

    fn find_token<'a>(file: &'a CredentialFile, key: &str) -> Option<&'a StoredToken> {
        if let Some(token) = file.tokens.get(key) {
            return Some(token);
        }
        for alias in Self::legacy_key_aliases(key) {
            if let Some(token) = file.tokens.get(&alias) {
                return Some(token);
            }
        }
        None
    }

    fn remove_token(file: &mut CredentialFile, key: &str) -> bool {
        let mut removed = file.tokens.remove(key).is_some();
        for alias in Self::legacy_key_aliases(key) {
            if file.tokens.remove(&alias).is_some() {
                removed = true;
            }
        }
        removed
    }

    pub fn get(&self, provider: &ProviderKind) -> Result<Option<StoredToken>, CoreError> {
        let file = self.load_file()?;
        Ok(Self::find_token(&file, &provider_key(provider)).cloned())
    }

    pub fn set(&self, provider: &ProviderKind, token: StoredToken) -> Result<(), CoreError> {
        let mut file = self.load_file()?;
        let key = provider_key(provider);
        Self::remove_token(&mut file, &key);
        file.tokens.insert(key, token);
        self.write_file(&file)
    }

    pub fn remove(&self, provider: &ProviderKind) -> Result<bool, CoreError> {
        let mut file = self.load_file()?;
        let key = provider_key(provider);
        let removed = Self::remove_token(&mut file, &key);
        if removed {
            self.write_file(&file)?;
        }
        Ok(removed)
    }

    pub fn add_or_update_account(
        &self,
        provider: &ProviderKind,
        account_id: Option<&str>,
        label: Option<&str>,
        token: StoredToken,
    ) -> Result<String, CoreError> {
        let mut file = self.load_file()?;
        let key = provider_key(provider);
        let label_text = label
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .or_else(|| token.account_label.clone().filter(|v| !v.trim().is_empty()))
            .unwrap_or_else(|| "api-key".to_owned());
        let mut existing_id: Option<String> = None;
        let mut existing_key: Option<String> = None;
        for candidate in Self::account_keys(&file, &key) {
            if let Some(entries) = file.accounts.get(&candidate) {
                if let Some(found) = entries.iter().find(|account| account.label == label_text) {
                    existing_id = Some(found.id.clone());
                    existing_key = Some(candidate.clone());
                    break;
                }
            }
        }
        let id = account_id
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .or_else(|| existing_id.clone())
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let mut account_token = token;
        if account_token.account_label.is_none() {
            account_token.account_label = Some(label_text.clone());
        }
        let stored = StoredAccount {
            id: id.clone(),
            label: label_text,
            token: account_token.clone(),
        };
        let target_key = existing_key.unwrap_or_else(|| key.clone());
        if target_key == key {
            let entries = file.accounts.entry(key.clone()).or_default();
            if let Some(existing) = entries.iter_mut().find(|account| account.id == id) {
                *existing = stored;
            } else {
                entries.push(stored);
            }
        } else if let Some(mut entries) = file.accounts.remove(&target_key) {
            if let Some(existing) = entries.iter_mut().find(|account| account.id == id) {
                *existing = stored;
            } else {
                entries.push(stored);
            }
            file.accounts.insert(key.clone(), entries);
        }
        Self::remove_token(&mut file, &key);
        for alias in Self::legacy_key_aliases(&key) {
            if alias != key {
                file.active_accounts.remove(&alias);
                file.accounts.remove(&alias);
            }
        }
        file.active_accounts.insert(key.clone(), id.clone());
        file.tokens.insert(key, account_token);
        self.write_file(&file)?;
        Ok(id)
    }

    pub fn switch_account(
        &self,
        provider: &ProviderKind,
        account_id: &str,
    ) -> Result<StoredAccount, CoreError> {
        let mut file = self.load_file()?;
        let key = provider_key(provider);
        let mut merged: Vec<StoredAccount> = Vec::new();
        for candidate in Self::account_keys(&file, &key) {
            if let Some(entries) = file.accounts.remove(&candidate) {
                for entry in entries {
                    if let Some(existing) =
                        merged.iter_mut().find(|existing| existing.id == entry.id)
                    {
                        *existing = entry;
                    } else {
                        merged.push(entry);
                    }
                }
            }
        }
        let Some(account) = merged.iter().find(|entry| entry.id == account_id).cloned() else {
            return Err(CoreError::InvalidConfig(format!(
                "unknown account `{account_id}` for provider `{key}`"
            )));
        };
        Self::remove_token(&mut file, &key);
        for alias in Self::legacy_key_aliases(&key) {
            if alias != key {
                file.active_accounts.remove(&alias);
            }
        }
        file.accounts.insert(key.clone(), merged);
        file.tokens.insert(key.clone(), account.token.clone());
        file.active_accounts.insert(key, account.id.clone());
        self.write_file(&file)?;
        Ok(account)
    }

    pub fn remove_account(
        &self,
        provider: &ProviderKind,
        account_id: Option<&str>,
    ) -> Result<bool, CoreError> {
        let target_id = match account_id {
            Some(raw) => {
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    return Err(CoreError::InvalidConfig(
                        "account_id must not be blank".to_owned(),
                    ));
                }
                Some(trimmed)
            }
            None => None,
        };
        let mut file = self.load_file()?;
        let key = provider_key(provider);
        if let Some(target) = target_id {
            let mut merged: Vec<StoredAccount> = Vec::new();
            for candidate in Self::account_keys(&file, &key) {
                if let Some(entries) = file.accounts.remove(&candidate) {
                    for entry in entries {
                        if merged
                            .iter()
                            .find(|existing| existing.id == entry.id)
                            .is_none()
                        {
                            merged.push(entry);
                        }
                    }
                }
            }
            let was_active = Self::legacy_key_aliases(&key).iter().any(|alias| {
                file.active_accounts
                    .get(alias)
                    .is_some_and(|active| active.as_str() == target)
            });
            let before = merged.len();
            merged.retain(|account| account.id != target);
            if merged.is_empty() {
                Self::remove_token(&mut file, &key);
                for alias in Self::legacy_key_aliases(&key) {
                    file.active_accounts.remove(&alias);
                }
                if before > 0 {
                    self.write_file(&file)?;
                    return Ok(true);
                }
                return Ok(false);
            }
            if merged.len() == before {
                file.accounts.insert(key.clone(), merged);
                self.write_file(&file)?;
                return Ok(false);
            }
            if was_active {
                Self::remove_token(&mut file, &key);
                for alias in Self::legacy_key_aliases(&key) {
                    file.active_accounts.remove(&alias);
                }
            }
            file.accounts.insert(key.clone(), merged);
            self.write_file(&file)?;
            Ok(true)
        } else {
            let had_token = Self::remove_token(&mut file, &key);
            let mut had_active = false;
            let mut had_accounts = false;
            for alias in Self::legacy_key_aliases(&key) {
                if file.active_accounts.remove(&alias).is_some() {
                    had_active = true;
                }
                if file.accounts.remove(&alias).is_some() {
                    had_accounts = true;
                }
            }
            let had = had_token || had_active || had_accounts;
            if had {
                self.write_file(&file)?;
            }
            Ok(had)
        }
    }

    pub fn list_accounts(
        &self,
        provider: &ProviderKind,
    ) -> Result<(Vec<StoredAccount>, Option<String>), CoreError> {
        let file = self.load_file()?;
        let key = provider_key(provider);
        let mut accounts: Vec<StoredAccount> = Vec::new();
        for candidate in Self::account_keys(&file, &key) {
            if let Some(entries) = file.accounts.get(&candidate) {
                for entry in entries {
                    if let Some(existing) =
                        accounts.iter_mut().find(|existing| existing.id == entry.id)
                    {
                        existing.clone_from(entry);
                    } else {
                        accounts.push(entry.clone());
                    }
                }
            }
        }
        let mut active: Option<String> = None;
        for alias in Self::legacy_key_aliases(&key) {
            if let Some(id) = file.active_accounts.get(&alias) {
                if accounts.iter().any(|account| &account.id == id) {
                    active = Some(id.clone());
                    break;
                }
            }
        }
        if accounts.is_empty() {
            if let Some(token) = Self::find_token(&file, &key) {
                let label = token
                    .account_label
                    .clone()
                    .filter(|value| !value.trim().is_empty())
                    .unwrap_or_else(|| "default".to_owned());
                accounts.push(StoredAccount {
                    id: "default".to_owned(),
                    label,
                    token: token.clone(),
                });
                return Ok((accounts, Some("default".to_owned())));
            }
        }
        if active.is_none()
            && accounts.len() == 1
            && let Some(token) = Self::find_token(&file, &key)
            && let [only] = accounts.as_slice()
            && only.token.access_token == token.access_token
        {
            active = Some(only.id.clone());
        }
        Ok((accounts, active))
    }
}

#[cfg(unix)]
fn write_private_file(path: &Path, bytes: &[u8]) -> Result<(), CoreError> {
    use std::io::Write as _;
    use std::os::unix::fs::OpenOptionsExt as _;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(bytes)?;
    Ok(())
}

#[cfg(not(unix))]
fn write_private_file(path: &Path, bytes: &[u8]) -> Result<(), CoreError> {
    fs::write(path, bytes)?;
    Ok(())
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
