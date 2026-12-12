use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use agent_protocol::{AuthMode, ConnectorStatus, ProviderKind};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::{DateTime, Utc};
use directories::ProjectDirs;
use rand::RngCore as _;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use url::Url;

use crate::error::CoreError;

pub fn provider_key(provider: &ProviderKind) -> String {
    match provider {
        ProviderKind::Anthropic => "anthropic".to_owned(),
        ProviderKind::OpenAi => "openai".to_owned(),
        ProviderKind::OpenAiCompatible => "openai_compatible".to_owned(),
        ProviderKind::Custom(name) => format!("custom:{name}"),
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

fn default_token_type() -> String {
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OAuthConfig {
    pub client_id: String,
    pub auth_url: String,
    pub token_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_auth_url: Option<String>,
    pub redirect_uri: String,
    #[serde(default)]
    pub scopes: Vec<String>,
    #[serde(default)]
    pub extra_params: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PkceChallenge {
    pub verifier: String,
    pub challenge: String,
    pub method: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceCodeResponse {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification_uri_complete: Option<String>,
    pub expires_in: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interval: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct TokenEndpointResponse {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    expires_in: Option<i64>,
    #[serde(default)]
    token_type: Option<String>,
    #[serde(default)]
    scope: Option<String>,
}

#[derive(Debug, Clone)]
pub struct OAuthFlow {
    config: OAuthConfig,
    http: Client,
}

impl OAuthFlow {
    pub fn new(config: OAuthConfig) -> Self {
        Self {
            config,
            http: Client::new(),
        }
    }

    pub fn with_client(config: OAuthConfig, http: Client) -> Self {
        Self { config, http }
    }

    pub fn config(&self) -> &OAuthConfig {
        &self.config
    }

    pub fn generate_pkce() -> PkceChallenge {
        let mut raw = [0u8; 32];
        rand::rng().fill_bytes(&mut raw);
        let verifier = URL_SAFE_NO_PAD.encode(raw);
        let digest = Sha256::digest(verifier.as_bytes());
        let challenge = URL_SAFE_NO_PAD.encode(digest);
        PkceChallenge {
            verifier,
            challenge,
            method: "S256",
        }
    }

    pub fn generate_state() -> String {
        let mut raw = [0u8; 24];
        rand::rng().fill_bytes(&mut raw);
        URL_SAFE_NO_PAD.encode(raw)
    }

    pub fn build_authorize_url(&self, state: &str, pkce: &PkceChallenge) -> Result<Url, CoreError> {
        let mut url = Url::parse(&self.config.auth_url)?;
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("response_type", "code");
            pairs.append_pair("client_id", &self.config.client_id);
            pairs.append_pair("redirect_uri", &self.config.redirect_uri);
            pairs.append_pair("state", state);
            pairs.append_pair("code_challenge", &pkce.challenge);
            pairs.append_pair("code_challenge_method", pkce.method);
            if !self.config.scopes.is_empty() {
                pairs.append_pair("scope", &self.config.scopes.join(" "));
            }
            for (k, v) in &self.config.extra_params {
                pairs.append_pair(k, v);
            }
        }
        Ok(url)
    }

    pub async fn listen_loopback_callback(
        expected_state: String,
        timeout: Duration,
    ) -> Result<(u16, JoinHandle<Result<String, CoreError>>), CoreError> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let port = listener.local_addr()?.port();

        let handle = tokio::spawn(async move {
            let accepted = tokio::time::timeout(timeout, listener.accept())
                .await
                .map_err(|_| CoreError::Timeout("oauth loopback callback timed out".to_owned()))?;
            let (mut stream, _) = accepted?;

            let mut reader = BufReader::new(&mut stream);
            let mut request_line = String::new();
            let bytes_read = reader.read_line(&mut request_line).await?;
            if bytes_read == 0 {
                return Err(CoreError::OAuth(
                    "empty loopback callback request".to_owned(),
                ));
            }

            let target = request_line
                .split_whitespace()
                .nth(1)
                .ok_or_else(|| CoreError::OAuth("malformed HTTP request line".to_owned()))?;

            let parsed = Url::parse(&format!("http://127.0.0.1:{port}{target}"))?;
            if parsed.path() != "/callback" {
                let _ = write_http_response(
                    &mut stream,
                    "404 Not Found",
                    "<html><body>Invalid callback path.</body></html>",
                )
                .await;
                return Err(CoreError::OAuth(format!(
                    "unexpected callback path: {}",
                    parsed.path()
                )));
            }

            let mut code = None;
            let mut state = None;
            let mut error = None;
            for (k, v) in parsed.query_pairs() {
                match k.as_ref() {
                    "code" => code = Some(v.into_owned()),
                    "state" => state = Some(v.into_owned()),
                    "error" => error = Some(v.into_owned()),
                    _ => {}
                }
            }

            if let Some(err_code) = error {
                let _ = write_http_response(
                    &mut stream,
                    "400 Bad Request",
                    "<html><body>Authentication failed. You may close this window.</body></html>",
                )
                .await;
                return Err(CoreError::OAuth(format!("provider error: {err_code}")));
            }

            if state.as_deref() != Some(expected_state.as_str()) {
                let _ = write_http_response(
                    &mut stream,
                    "400 Bad Request",
                    "<html><body>State mismatch.</body></html>",
                )
                .await;
                return Err(CoreError::OAuth("oauth state mismatch".to_owned()));
            }

            let auth_code = code.ok_or_else(|| {
                CoreError::OAuth("missing `code` parameter in callback".to_owned())
            })?;

            write_http_response(
                &mut stream,
                "200 OK",
                "<html><body>DarkHorse authentication complete. You may close this window.</body></html>",
            )
            .await?;

            Ok(auth_code)
        });

        Ok((port, handle))
    }

    pub async fn exchange_code(
        &self,
        code: &str,
        pkce_verifier: &str,
    ) -> Result<StoredToken, CoreError> {
        let form = [
            ("grant_type", "authorization_code"),
            ("client_id", self.config.client_id.as_str()),
            ("code", code),
            ("redirect_uri", self.config.redirect_uri.as_str()),
            ("code_verifier", pkce_verifier),
        ];
        self.post_token_form(&form).await
    }

    pub async fn refresh_token(&self, refresh_token: &str) -> Result<StoredToken, CoreError> {
        let form = [
            ("grant_type", "refresh_token"),
            ("client_id", self.config.client_id.as_str()),
            ("refresh_token", refresh_token),
        ];
        let mut token = self.post_token_form(&form).await?;
        if token.refresh_token.is_none() {
            token.refresh_token = Some(refresh_token.to_owned());
        }
        Ok(token)
    }

    pub async fn request_device_code(&self) -> Result<DeviceCodeResponse, CoreError> {
        let endpoint = self.config.device_auth_url.as_deref().ok_or_else(|| {
            CoreError::OAuth("device_auth_url is not configured for this provider".to_owned())
        })?;
        let scope = self.config.scopes.join(" ");
        let mut form = vec![("client_id", self.config.client_id.as_str())];
        if !scope.is_empty() {
            form.push(("scope", scope.as_str()));
        }

        let resp = self.http.post(endpoint).form(&form).send().await?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(CoreError::OAuth(format!(
                "device code request failed with HTTP {}: {body}",
                status.as_u16()
            )));
        }
        let parsed: DeviceCodeResponse = resp.json().await?;
        Ok(parsed)
    }

    pub async fn exchange_device_code(&self, device_code: &str) -> Result<StoredToken, CoreError> {
        let form = [
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ("client_id", self.config.client_id.as_str()),
            ("device_code", device_code),
        ];
        self.post_token_form(&form).await
    }

    async fn post_token_form(&self, form: &[(&str, &str)]) -> Result<StoredToken, CoreError> {
        let resp = self
            .http
            .post(&self.config.token_url)
            .form(form)
            .send()
            .await?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(CoreError::OAuth(format!(
                "token endpoint returned HTTP {}: {body}",
                status.as_u16()
            )));
        }

        let parsed: TokenEndpointResponse = resp.json().await?;
        let expires_at = parsed
            .expires_in
            .map(|secs| Utc::now() + chrono::Duration::seconds(secs));

        Ok(StoredToken {
            access_token: parsed.access_token,
            refresh_token: parsed.refresh_token,
            expires_at,
            token_type: parsed.token_type.unwrap_or_else(default_token_type),
            scope: parsed.scope,
            account_label: None,
            model: None,
        })
    }
}

async fn write_http_response(
    stream: &mut tokio::net::TcpStream,
    status: &str,
    body: &str,
) -> Result<(), CoreError> {
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(response.as_bytes()).await?;
    stream.flush().await?;
    Ok(())
}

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
            http: Client::new(),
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

    fn env_api_key(&self, provider: &ProviderKind) -> Option<String> {
        match provider {
            ProviderKind::Anthropic => self
                .read_env("ANTHROPIC_API_KEY")
                .or_else(|| self.read_env("DARKHORSE_API_KEY")),
            ProviderKind::OpenAi => self
                .read_env("OPENAI_API_KEY")
                .or_else(|| self.read_env("DARKHORSE_API_KEY")),
            ProviderKind::OpenAiCompatible | ProviderKind::Custom(_) => {
                self.read_env("DARKHORSE_API_KEY")
            }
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

        if self.overrides.auth_mode != Some(AuthMode::ApiKey)
            && let Some(stored) = self.store.get(provider)?
        {
            if !stored.is_expired() {
                return Ok(ResolvedCredential {
                    provider: provider.clone(),
                    auth_mode: AuthMode::OAuth,
                    secret: stored.access_token,
                    base_url: self.overrides.base_url.clone(),
                    account_label: stored.account_label,
                });
            }

            if let (Some(refresh), Some(cfg)) = (
                stored.refresh_token.as_deref(),
                self.effective_oauth_config(provider),
            ) {
                let flow = OAuthFlow::with_client(cfg, self.http.clone());
                let mut refreshed = flow.refresh_token(refresh).await?;
                if refreshed.account_label.is_none() {
                    refreshed.account_label.clone_from(&stored.account_label);
                }
                if refreshed.model.is_none() {
                    refreshed.model.clone_from(&stored.model);
                }
                self.store.set(provider, refreshed.clone())?;
                return Ok(ResolvedCredential {
                    provider: provider.clone(),
                    auth_mode: AuthMode::OAuth,
                    secret: refreshed.access_token,
                    base_url: self.overrides.base_url.clone(),
                    account_label: refreshed.account_label,
                });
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

        Err(CoreError::Unauthenticated {
            provider: provider_key(provider),
            hint: "sign in with OAuth, pass --api-key, set provider API key env var, or configure --cli-binary".to_owned(),
        })
    }

    pub fn connector_statuses(&self) -> Vec<ConnectorStatus> {
        let providers = [
            ProviderKind::Anthropic,
            ProviderKind::OpenAi,
            ProviderKind::OpenAiCompatible,
        ];

        providers
            .into_iter()
            .map(|provider| self.status_for_provider(&provider))
            .collect()
    }

    fn status_for_provider(&self, provider: &ProviderKind) -> ConnectorStatus {
        if self
            .overrides
            .api_key
            .as_deref()
            .is_some_and(|k| !k.trim().is_empty())
        {
            return ConnectorStatus {
                provider: provider.clone(),
                auth_mode: self.overrides.auth_mode.unwrap_or(AuthMode::ApiKey),
                connected: true,
                account_label: Some("cli-override".to_owned()),
                model: None,
                error: None,
            };
        }

        match self.store.get(provider) {
            Ok(Some(token)) if !token.is_expired() => {
                return ConnectorStatus {
                    provider: provider.clone(),
                    auth_mode: AuthMode::OAuth,
                    connected: true,
                    account_label: token.account_label,
                    model: token.model,
                    error: None,
                };
            }
            Ok(Some(token)) => {
                return ConnectorStatus {
                    provider: provider.clone(),
                    auth_mode: AuthMode::OAuth,
                    connected: false,
                    account_label: token.account_label,
                    model: token.model,
                    error: Some("stored OAuth token expired".to_owned()),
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
                };
            }
        }

        if self.env_api_key(provider).is_some() {
            return ConnectorStatus {
                provider: provider.clone(),
                auth_mode: AuthMode::ApiKey,
                connected: true,
                account_label: Some("env".to_owned()),
                model: None,
                error: None,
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
            };
        }

        ConnectorStatus {
            provider: provider.clone(),
            auth_mode: AuthMode::OAuth,
            connected: false,
            account_label: None,
            model: None,
            error: Some("not authenticated".to_owned()),
        }
    }
}
