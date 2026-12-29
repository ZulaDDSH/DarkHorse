use std::collections::BTreeMap;

use agent_protocol::{AuthMode, ConnectorAccountSummary, ConnectorStatus, ProviderKind};
use reqwest::Client;
use serde::{Deserialize, Serialize};

use crate::auth::oauth::{OAuthConfig, OAuthFlow, no_redirect_http_client};
use crate::auth::store::{CredentialStore, StoredToken, provider_key};
use crate::error::CoreError;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthOverrides {
    pub auth_mode: Option<AuthMode>,
    pub api_key: Option<String>,
    pub base_url: Option<String>,
    pub oauth_client_id: Option<String>,
    pub oauth_auth_url: Option<String>,
    pub oauth_token_url: Option<String>,
    pub cli_binary: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedCredential {
    pub provider: ProviderKind,
    pub auth_mode: AuthMode,
    pub secret: String,
    pub base_url: Option<String>,
    pub account_label: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AuthResolver {
    store: CredentialStore,
    overrides: AuthOverrides,
    oauth_configs: BTreeMap<String, OAuthConfig>,
    http: Client,
    env_override: Option<BTreeMap<String, String>>,
}

impl AuthResolver {
    pub fn new(store: CredentialStore, overrides: AuthOverrides) -> Self {
        Self {
            store,
            overrides,
            oauth_configs: BTreeMap::new(),
            http: no_redirect_http_client(),
            env_override: None,
        }
    }

    pub fn with_oauth_config(mut self, provider: &ProviderKind, config: OAuthConfig) -> Self {
        self.oauth_configs.insert(provider_key(provider), config);
        self
    }

    pub fn with_env_override(mut self, env: BTreeMap<String, String>) -> Self {
        self.env_override = Some(env);
        self
    }

    pub fn with_http_client(mut self, http: Client) -> Self {
        self.http = http;
        self
    }

    pub fn store(&self) -> &CredentialStore {
        &self.store
    }

    fn read_env(&self, key: &str) -> Option<String> {
        if let Some(map) = &self.env_override {
            return map.get(key).filter(|v| !v.trim().is_empty()).cloned();
        }
        std::env::var(key).ok().filter(|v| !v.trim().is_empty())
    }

    fn effective_oauth_config(&self, provider: &ProviderKind) -> Option<OAuthConfig> {
        let mut cfg = self.oauth_configs.get(&provider_key(provider)).cloned();
        if let (Some(client_id), Some(auth_url), Some(token_url)) = (
            self.overrides.oauth_client_id.clone(),
            self.overrides.oauth_auth_url.clone(),
            self.overrides.oauth_token_url.clone(),
        ) {
            cfg = Some(OAuthConfig {
                client_id,
                auth_url,
                token_url,
                device_auth_url: None,
                redirect_uri: "http://127.0.0.1/callback".to_owned(),
                scopes: Vec::new(),
                extra_params: BTreeMap::new(),
            });
        }
        cfg
    }

    // Explicit configuration wins over the client recorded at login.
    fn refresh_config(
        &self,
        provider: &ProviderKind,
        refresh_token: &str,
    ) -> Result<Option<OAuthConfig>, CoreError> {
        if let Some(config) = self.effective_oauth_config(provider) {
            return Ok(Some(config));
        }
        let client = self.store.oauth_client(refresh_token)?;
        Ok(client.map(|client| OAuthConfig {
            client_id: client.client_id,
            token_url: client.token_url,
            auth_url: String::new(),
            device_auth_url: None,
            redirect_uri: String::new(),
            scopes: Vec::new(),
            extra_params: BTreeMap::new(),
        }))
    }

    /// The stored token, refreshed first when it has expired. `None` when there
    /// is no token or it cannot be renewed without signing in again.
    pub async fn usable_token(
        &self,
        provider: &ProviderKind,
    ) -> Result<Option<StoredToken>, CoreError> {
        match self.store.get(provider)? {
            Some(stored) => self.refresh_if_expired(provider, stored).await,
            None => Ok(None),
        }
    }

    async fn refresh_if_expired(
        &self,
        provider: &ProviderKind,
        stored: StoredToken,
    ) -> Result<Option<StoredToken>, CoreError> {
        if !stored.is_expired() {
            return Ok(Some(stored));
        }
        let Some(refresh) = stored.refresh_token.as_deref() else {
            return Ok(None);
        };
        let Some(config) = self.refresh_config(provider, refresh)? else {
            return Ok(None);
        };
        let flow = OAuthFlow::with_client(config, self.http.clone());
        let mut refreshed = flow.refresh_token(refresh).await?;
        if refreshed.account_label.is_none() {
            refreshed.account_label.clone_from(&stored.account_label);
        }
        if refreshed.model.is_none() {
            refreshed.model.clone_from(&stored.model);
        }
        self.store
            .set_refreshed(provider, refresh, refreshed.clone())?;
        Ok(Some(refreshed))
    }

    fn can_refresh(&self, provider: &ProviderKind, token: &StoredToken) -> bool {
        token.refresh_token.is_some() && self.effective_oauth_config(provider).is_some()
    }

    fn custom_env_api_key(&self, name: &str) -> Option<String> {
        match name.trim().to_ascii_lowercase().as_str() {
            "deepseek" => self.read_env("DEEPSEEK_API_KEY"),
            "gemini" | "google" => self
                .read_env("GEMINI_API_KEY")
                .or_else(|| self.read_env("GOOGLE_API_KEY")),
            "openrouter" => self.read_env("OPENROUTER_API_KEY"),
            "xai" | "grok" => self.read_env("XAI_API_KEY"),
            "opencode" => self.read_env("OPENCODE_API_KEY"),
            _ => None,
        }
    }

    fn env_api_key(&self, provider: &ProviderKind) -> Option<String> {
        match provider {
            ProviderKind::Anthropic => self
                .read_env("ANTHROPIC_API_KEY")
                .or_else(|| self.read_env("DARKHORSE_API_KEY")),
            ProviderKind::OpenAi => self
                .read_env("OPENAI_API_KEY")
                .or_else(|| self.read_env("DARKHORSE_API_KEY")),
            ProviderKind::Custom(name) => self
                .custom_env_api_key(name)
                .or_else(|| self.read_env("DARKHORSE_API_KEY")),
            _ => self.read_env("DARKHORSE_API_KEY"),
        }
    }

    pub async fn resolve(&self, provider: &ProviderKind) -> Result<ResolvedCredential, CoreError> {
        if let Some(key) = self
            .overrides
            .api_key
            .as_deref()
            .filter(|k| !k.trim().is_empty())
        {
            return Ok(ResolvedCredential {
                provider: provider.clone(),
                auth_mode: self.overrides.auth_mode.unwrap_or(AuthMode::ApiKey),
                secret: key.to_owned(),
                base_url: self.overrides.base_url.clone(),
                account_label: Some("cli-override".to_owned()),
            });
        }

        if self.overrides.auth_mode == Some(AuthMode::Cli)
            && let Some(bin) = self
                .overrides
                .cli_binary
                .as_deref()
                .filter(|b| !b.trim().is_empty())
        {
            return Ok(ResolvedCredential {
                provider: provider.clone(),
                auth_mode: AuthMode::Cli,
                secret: bin.to_owned(),
                base_url: self.overrides.base_url.clone(),
                account_label: Some(bin.to_owned()),
            });
        }

        // A failed refresh still leaves the env key and CLI fallbacks.
        let mut refresh_error = None;
        if self.overrides.auth_mode != Some(AuthMode::ApiKey)
            && let Some(stored) = self.store.get(provider)?
        {
            let (stored_base_url, _) = split_stored_credential(provider, &stored);
            match self.refresh_if_expired(provider, stored).await {
                Ok(Some(token)) => {
                    return Ok(ResolvedCredential {
                        provider: provider.clone(),
                        auth_mode: stored_auth_mode(&token.token_type),
                        secret: token.access_token,
                        base_url: self.overrides.base_url.clone().or(stored_base_url),
                        account_label: token.account_label,
                    });
                }
                Ok(None) => {}
                Err(err) => {
                    tracing::warn!(error = %err, "OAuth token refresh failed");
                    refresh_error = Some(err);
                }
            }
        }

        if let Some(env_key) = self.env_api_key(provider) {
            return Ok(ResolvedCredential {
                provider: provider.clone(),
                auth_mode: AuthMode::ApiKey,
                secret: env_key,
                base_url: self.overrides.base_url.clone(),
                account_label: Some("env".to_owned()),
            });
        }

        if let Some(bin) = self
            .overrides
            .cli_binary
            .as_deref()
            .filter(|b| !b.trim().is_empty())
            .map(str::to_owned)
            .or_else(|| self.read_env("DARKHORSE_CLI_BINARY"))
        {
            return Ok(ResolvedCredential {
                provider: provider.clone(),
                auth_mode: AuthMode::Cli,
                secret: bin.clone(),
                base_url: self.overrides.base_url.clone(),
                account_label: Some(bin),
            });
        }

        Err(refresh_error.unwrap_or_else(|| CoreError::Unauthenticated {
            provider: provider_key(provider),
            hint: "sign in with OAuth, pass --api-key, set provider API key env var, or configure --cli-binary".to_owned(),
        }))
    }

    pub fn connector_status(&self, provider: &ProviderKind) -> ConnectorStatus {
        self.status_for_provider(provider)
    }

    fn account_summaries(
        &self,
        provider: &ProviderKind,
    ) -> (Vec<ConnectorAccountSummary>, Option<String>) {
        match self.store.list_accounts(provider) {
            Ok((accounts, active)) => {
                let summaries = accounts
                    .into_iter()
                    .map(|account| ConnectorAccountSummary {
                        id: account.id.clone(),
                        label: display_label(provider, &account.token, &account.label),
                        auth_mode: stored_auth_mode(&account.token.token_type),
                        active: active.as_deref() == Some(account.id.as_str()),
                        model: account.token.model.clone(),
                    })
                    .collect();
                (summaries, active)
            }
            Err(_) => (Vec::new(), None),
        }
    }

    #[allow(clippy::too_many_lines)]
    pub fn status_for_provider(&self, provider: &ProviderKind) -> ConnectorStatus {
        let (accounts, active_account_id) = self.account_summaries(provider);
        let override_applies = self
            .overrides
            .api_key
            .as_deref()
            .is_some_and(|k| !k.trim().is_empty())
            && !matches!(provider, ProviderKind::Custom(_))
            && (self.overrides.auth_mode.is_none()
                || self.overrides.auth_mode == Some(AuthMode::ApiKey));
        if override_applies {
            return ConnectorStatus {
                provider: provider.clone(),
                auth_mode: AuthMode::ApiKey,
                connected: true,
                account_label: Some("cli-override".to_owned()),
                model: None,
                error: None,
                accounts,
                active_account_id,
                usage: None,
                available_models: Vec::new(),
                cli_package: None,
            };
        }
        if self.overrides.auth_mode == Some(AuthMode::Cli)
            && let Some(bin) = self
                .overrides
                .cli_binary
                .clone()
                .filter(|b| !b.trim().is_empty())
        {
            return ConnectorStatus {
                provider: provider.clone(),
                auth_mode: AuthMode::Cli,
                connected: true,
                account_label: Some(bin),
                model: None,
                error: None,
                accounts,
                active_account_id,
                usage: None,
                available_models: Vec::new(),
                cli_package: None,
            };
        }
        match self.store.get(provider) {
            Ok(Some(token))
                if self.store.is_usable(&token) || self.can_refresh(provider, &token) =>
            {
                let auth_mode = stored_auth_mode(&token.token_type);
                let (_, label) = split_stored_credential(provider, &token);
                return ConnectorStatus {
                    provider: provider.clone(),
                    auth_mode,
                    connected: true,
                    account_label: label,
                    model: token.model.clone(),
                    error: None,
                    accounts,
                    active_account_id,
                    usage: None,
                    available_models: Vec::new(),
                    cli_package: None,
                };
            }
            Ok(Some(token)) => {
                let auth_mode = stored_auth_mode(&token.token_type);
                let (_, label) = split_stored_credential(provider, &token);
                return ConnectorStatus {
                    provider: provider.clone(),
                    auth_mode,
                    connected: false,
                    account_label: label,
                    model: token.model.clone(),
                    error: Some(format!(
                        "stored {auth_mode:?} credential expired; sign in again"
                    )),
                    accounts,
                    active_account_id,
                    usage: None,
                    available_models: Vec::new(),
                    cli_package: None,
                };
            }
            Ok(None) => {}
            Err(err) => {
                return ConnectorStatus {
                    provider: provider.clone(),
                    auth_mode: AuthMode::OAuth,
                    connected: false,
                    account_label: None,
                    model: None,
                    error: Some(err.to_string()),
                    accounts,
                    active_account_id,
                    usage: None,
                    available_models: Vec::new(),
                    cli_package: None,
                };
            }
        }
        if let ProviderKind::Custom(name) = provider {
            if self.custom_env_api_key(name).is_some() {
                return ConnectorStatus {
                    provider: provider.clone(),
                    auth_mode: AuthMode::ApiKey,
                    connected: true,
                    account_label: Some("env".to_owned()),
                    model: None,
                    error: None,
                    accounts,
                    active_account_id,
                    usage: None,
                    available_models: Vec::new(),
                    cli_package: None,
                };
            }
            return ConnectorStatus {
                provider: provider.clone(),
                auth_mode: AuthMode::Cli,
                connected: false,
                account_label: None,
                model: None,
                error: Some("not authenticated".to_owned()),
                accounts,
                active_account_id,
                usage: None,
                available_models: Vec::new(),
                cli_package: None,
            };
        }
        if self.env_api_key(provider).is_some() {
            return ConnectorStatus {
                provider: provider.clone(),
                auth_mode: AuthMode::ApiKey,
                connected: true,
                account_label: Some("env".to_owned()),
                model: None,
                error: None,
                accounts,
                active_account_id,
                usage: None,
                available_models: Vec::new(),
                cli_package: None,
            };
        }
        if let Some(bin) = self
            .overrides
            .cli_binary
            .clone()
            .filter(|b| !b.trim().is_empty())
            .or_else(|| self.read_env("DARKHORSE_CLI_BINARY"))
        {
            return ConnectorStatus {
                provider: provider.clone(),
                auth_mode: AuthMode::Cli,
                connected: true,
                account_label: Some(bin),
                model: None,
                error: None,
                accounts,
                active_account_id,
                usage: None,
                available_models: Vec::new(),
                cli_package: None,
            };
        }
        ConnectorStatus {
            provider: provider.clone(),
            auth_mode: default_auth_mode_for(provider),
            connected: false,
            account_label: None,
            model: None,
            error: Some("not authenticated".to_owned()),
            accounts,
            active_account_id,
            usage: None,
            available_models: Vec::new(),
            cli_package: None,
        }
    }

    pub fn connector_statuses(&self) -> Vec<ConnectorStatus> {
        let mut providers = vec![
            ProviderKind::Anthropic,
            ProviderKind::OpenAi,
            ProviderKind::OpenAiCompatible,
            ProviderKind::Custom("freebuff".to_owned()),
            ProviderKind::Custom("opencode".to_owned()),
            ProviderKind::Custom("github".to_owned()),
        ];
        for name in ["deepseek", "gemini", "openrouter", "xai"] {
            if self.custom_env_api_key(name).is_some() {
                let provider = ProviderKind::Custom(name.to_owned());
                if !providers.contains(&provider) {
                    providers.push(provider);
                }
            }
        }
        if let Ok(stored) = self.store.list() {
            for key in stored.keys() {
                let extra = match key.as_str() {
                    "anthropic" => Some(ProviderKind::Anthropic),
                    "openai" => Some(ProviderKind::OpenAi),
                    "openai_compatible" => Some(ProviderKind::OpenAiCompatible),
                    _ => key
                        .strip_prefix("custom:")
                        .map(|name| ProviderKind::Custom(name.trim().to_ascii_lowercase())),
                };
                if let Some(provider) = extra
                    && !providers.contains(&provider)
                {
                    providers.push(provider);
                }
            }
        }
        providers
            .into_iter()
            .map(|provider| self.status_for_provider(&provider))
            .collect()
    }
}

fn is_http_url(value: &str) -> bool {
    let trimmed = value.trim();
    trimmed.starts_with("http://") || trimmed.starts_with("https://")
}

fn split_stored_credential(
    provider: &ProviderKind,
    token: &crate::auth::store::StoredToken,
) -> (Option<String>, Option<String>) {
    let stored_label = token.account_label.clone();
    let label_is_url = stored_label.as_deref().is_some_and(is_http_url);
    let access_is_url = is_http_url(&token.access_token);
    let is_compat = matches!(provider, ProviderKind::OpenAiCompatible)
        || matches!(provider, ProviderKind::Custom(name) if name.trim().eq_ignore_ascii_case("openai-compatible") || name.trim().eq_ignore_ascii_case("open_ai_compatible") || name.trim().eq_ignore_ascii_case("local") || name.trim().eq_ignore_ascii_case("ollama"));
    if is_compat {
        if label_is_url {
            return (stored_label.clone(), stored_label);
        }
        if access_is_url {
            return (Some(token.access_token.trim().to_owned()), stored_label);
        }
    }
    (None, stored_label)
}

fn display_label(
    provider: &ProviderKind,
    token: &crate::auth::store::StoredToken,
    fallback: &str,
) -> String {
    let (_, label) = split_stored_credential(provider, token);
    label.unwrap_or_else(|| fallback.to_owned())
}

fn stored_auth_mode(token_type: &str) -> AuthMode {
    match token_type.trim().to_ascii_lowercase().as_str() {
        "apikey" | "api_key" | "api-key" => AuthMode::ApiKey,
        "cli" => AuthMode::Cli,
        _ => AuthMode::OAuth,
    }
}

fn default_auth_mode_for(provider: &ProviderKind) -> AuthMode {
    match provider {
        ProviderKind::OpenAi | ProviderKind::OpenAiCompatible => AuthMode::ApiKey,
        ProviderKind::Custom(_) => AuthMode::Cli,
        _ => AuthMode::OAuth,
    }
}
