use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use agent_protocol::ProviderKind;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::{DateTime, Utc};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::auth::oauth::OAuthConfig;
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

/// The client that issued a refresh token, kept so it can be refreshed later.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredOAuthClient {
    pub client_id: String,
    pub token_url: String,
}

// Keyed per token, so one account's token never reaches another's server.
fn oauth_client_key(refresh_token: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(refresh_token.as_bytes()))
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CredentialFile {
    #[serde(default)]
    pub tokens: BTreeMap<String, StoredToken>,
    #[serde(default)]
    pub accounts: BTreeMap<String, Vec<StoredAccount>>,
    #[serde(default)]
    pub active_accounts: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub oauth_clients: BTreeMap<String, StoredOAuthClient>,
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
            oauth_clients: BTreeMap::new(),
        })
    }

    fn write_file(&self, file: &CredentialFile) -> Result<(), CoreError> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let serialized = serde_json::to_string_pretty(file)?;
        let tmp_path = self
            .path
            .with_extension(format!("json.{}.tmp", uuid::Uuid::new_v4()));
        let result = (|| -> Result<(), CoreError> {
            let mut tmp = open_private_new_file(&tmp_path)?;
            restrict_file_permissions(&tmp_path)?;
            tmp.write_all(serialized.as_bytes())?;
            tmp.sync_all()?;
            drop(tmp);
            fs::rename(&tmp_path, &self.path)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&tmp_path);
        }
        result?;
        restrict_file_permissions(&self.path)?;
        Ok(())
    }

    pub fn list(&self) -> Result<BTreeMap<String, StoredToken>, CoreError> {
        Ok(self.load_file()?.tokens)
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

    /// Stores a token obtained by refreshing `old_refresh_token` and writes it
    /// back to every saved account entry that still holds that refresh token,
    /// so switching accounts later does not restore a stale token.
    pub fn set_refreshed(
        &self,
        provider: &ProviderKind,
        old_refresh_token: &str,
        token: StoredToken,
    ) -> Result<(), CoreError> {
        let mut file = self.load_file()?;
        let key = provider_key(provider);
        for candidate in Self::account_keys(&file, &key) {
            let Some(entries) = file.accounts.get_mut(&candidate) else {
                continue;
            };
            for account in entries
                .iter_mut()
                .filter(|account| account.token.refresh_token.as_deref() == Some(old_refresh_token))
            {
                let mut updated = token.clone();
                if updated.account_label.is_none() {
                    updated
                        .account_label
                        .clone_from(&account.token.account_label);
                }
                account.token = updated;
            }
        }
        if let Some(client) = file
            .oauth_clients
            .remove(&oauth_client_key(old_refresh_token))
        {
            let current = token.refresh_token.as_deref();
            let binding = oauth_client_key(current.unwrap_or(old_refresh_token));
            file.oauth_clients.insert(binding, client);
        }
        Self::remove_token(&mut file, &key);
        file.tokens.insert(key, token);
        self.write_file(&file)
    }

    pub fn oauth_client(
        &self,
        refresh_token: &str,
    ) -> Result<Option<StoredOAuthClient>, CoreError> {
        let mut file = self.load_file()?;
        Ok(file.oauth_clients.remove(&oauth_client_key(refresh_token)))
    }

    /// Records the client that issued `refresh_token` and drops the records of
    /// tokens that are no longer stored.
    pub fn set_oauth_client(
        &self,
        refresh_token: &str,
        config: &OAuthConfig,
    ) -> Result<(), CoreError> {
        let mut file = self.load_file()?;
        let accounts = file.accounts.values().flatten().map(|a| &a.token);
        let live: BTreeSet<String> = file
            .tokens
            .values()
            .chain(accounts)
            .filter_map(|token| token.refresh_token.as_deref())
            .map(oauth_client_key)
            .collect();
        file.oauth_clients.retain(|key, _| live.contains(key));
        file.oauth_clients.insert(
            oauth_client_key(refresh_token),
            StoredOAuthClient {
                client_id: config.client_id.clone(),
                token_url: config.token_url.clone(),
            },
        );
        self.write_file(&file)
    }

    /// Stores the token from an OAuth login together with its client.
    pub fn set_oauth_login(
        &self,
        provider: &ProviderKind,
        token: StoredToken,
        config: &OAuthConfig,
    ) -> Result<(), CoreError> {
        let refresh = token.refresh_token.clone();
        self.set(provider, token)?;
        match refresh {
            Some(refresh) => self.set_oauth_client(&refresh, config),
            None => Ok(()),
        }
    }

    /// Whether the token works now or can be renewed with a recorded client.
    pub fn is_usable(&self, token: &StoredToken) -> bool {
        !token.is_expired()
            || token
                .refresh_token
                .as_deref()
                .is_some_and(|refresh| matches!(self.oauth_client(refresh), Ok(Some(_))))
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
                    if merged.iter().any(|existing| existing.id == entry.id) {
                        if let Some(existing) =
                            merged.iter_mut().find(|existing| existing.id == entry.id)
                        {
                            *existing = entry;
                        }
                    } else {
                        merged.push(entry);
                    }
                }
            }
        }
        let Some(account) = merged.iter().find(|entry| entry.id == account_id).cloned() else {
            if !merged.is_empty() {
                file.accounts.insert(key.clone(), merged);
                self.write_file(&file)?;
            }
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
        let mut file = self.load_file()?;
        let key = provider_key(provider);
        if let Some(target) = account_id.map(str::trim).filter(|value| !value.is_empty()) {
            let mut merged: Vec<StoredAccount> = Vec::new();
            for candidate in Self::account_keys(&file, &key) {
                if let Some(entries) = file.accounts.remove(&candidate) {
                    for entry in entries {
                        if !merged.iter().any(|existing| existing.id == entry.id) {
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
                    if accounts.iter().any(|existing| existing.id == entry.id) {
                        if let Some(existing) =
                            accounts.iter_mut().find(|existing| existing.id == entry.id)
                        {
                            existing.clone_from(entry);
                        }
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
        if active.is_none() && accounts.len() == 1 {
            if let Some(token) = Self::find_token(&file, &key) {
                if accounts[0].token.access_token == token.access_token {
                    active = Some(accounts[0].id.clone());
                }
            }
        }
        Ok((accounts, active))
    }
}

#[cfg(unix)]
fn open_private_new_file(path: &Path) -> Result<fs::File, CoreError> {
    use std::os::unix::fs::OpenOptionsExt as _;
    Ok(fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?)
}

#[cfg(not(unix))]
fn open_private_new_file(path: &Path) -> Result<fs::File, CoreError> {
    Ok(fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?)
}

#[cfg(unix)]
fn restrict_file_permissions(path: &Path) -> Result<(), CoreError> {
    use std::os::unix::fs::PermissionsExt as _;
    let perms = fs::Permissions::from_mode(0o600);
    fs::set_permissions(path, perms)?;
    Ok(())
}

#[cfg(windows)]
fn restrict_file_permissions(path: &Path) -> Result<(), CoreError> {
    use std::process::Command;

    let user = std::env::var("USERNAME")
        .ok()
        .filter(|name| !name.trim().is_empty())
        .ok_or_else(|| {
            CoreError::InvalidConfig("USERNAME is not set; cannot lock credential ACLs".to_owned())
        })?;
    let grant = format!("{user}:F");
    let output = Command::new("icacls")
        .arg(path)
        .arg("/inheritance:r")
        .arg("/grant:r")
        .arg(&grant)
        .output()
        .map_err(|err| CoreError::InvalidConfig(format!("icacls failed to start: {err}")))?;
    if !output.status.success() {
        return Err(CoreError::InvalidConfig(format!(
            "icacls could not restrict `{}`: {}",
            path.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(())
}

#[cfg(not(unix))]
#[cfg(not(windows))]
#[allow(clippy::unnecessary_wraps)]
fn restrict_file_permissions(_path: &Path) -> Result<(), CoreError> {
    Ok(())
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn token(access: &str, refresh: &str) -> StoredToken {
        StoredToken {
            access_token: access.to_owned(),
            refresh_token: Some(refresh.to_owned()),
            expires_at: None,
            token_type: "Bearer".to_owned(),
            scope: None,
            account_label: None,
            model: None,
        }
    }

    #[test]
    fn refreshed_token_survives_account_switch() {
        let dir = tempdir().expect("tempdir");
        let store = CredentialStore::new(dir.path().join("credentials.json"));
        let provider = ProviderKind::Anthropic;
        let first = store
            .add_or_update_account(&provider, None, Some("first"), token("a1", "r1"))
            .expect("add first");
        let second = store
            .add_or_update_account(&provider, None, Some("second"), token("b1", "s1"))
            .expect("add second");
        store
            .switch_account(&provider, &first)
            .expect("switch first");

        store
            .set_refreshed(&provider, "r1", token("a2", "r2"))
            .expect("store refreshed");
        assert_eq!(
            store.get(&provider).expect("get").map(|t| t.access_token),
            Some("a2".to_owned())
        );

        store
            .switch_account(&provider, &second)
            .expect("switch second");
        let back = store
            .switch_account(&provider, &first)
            .expect("switch back");
        assert_eq!(back.token.access_token, "a2");
        assert_eq!(back.token.refresh_token.as_deref(), Some("r2"));
        assert_eq!(back.token.account_label.as_deref(), Some("first"));
        assert_eq!(
            store
                .get(&provider)
                .expect("get")
                .and_then(|t| t.refresh_token),
            Some("r2".to_owned())
        );
    }

    #[test]
    fn credential_file_is_private_and_leaves_no_tmp_files() {
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("credentials.json");
        let store = CredentialStore::new(path.clone());
        store
            .set(&ProviderKind::OpenAi, token("a", "r"))
            .expect("set");
        store
            .set(&ProviderKind::Anthropic, token("b", "s"))
            .expect("set again");
        let names: Vec<_> = fs::read_dir(dir.path())
            .expect("read dir")
            .map(|entry| entry.expect("entry").file_name())
            .collect();
        assert_eq!(names, vec![std::ffi::OsString::from("credentials.json")]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = fs::metadata(&path).expect("metadata").permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }
}
