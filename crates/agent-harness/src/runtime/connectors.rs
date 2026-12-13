use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use agent_core::{CredentialStore, OAuthConfig, OAuthFlow, StoredToken};
use agent_protocol::{
    AuthMode, ConnectorConfigureParams, ConnectorOAuthStartParams, ConnectorOAuthStartResult,
    ConnectorStatus, McpServerConfig, ProviderKind,
};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tracing::{info, warn};

use crate::error::HarnessError;
use crate::runtime::HarnessRuntime;

impl HarnessRuntime {
    fn credential_store(&self) -> Result<CredentialStore, HarnessError> {
        if let Some(resolver) = &self.auth_resolver {
            return Ok(resolver.store().clone());
        }
        Ok(CredentialStore::default_store()?)
    }

    fn mcp_config_path(&self) -> Option<PathBuf> {
        let resolver = self.auth_resolver.as_ref()?;
        let parent = resolver.store().path().parent()?;
        Some(parent.join("mcp_servers.json"))
    }

    pub(crate) fn persist_mcp_servers(
        &self,
        servers: &[McpServerConfig],
    ) -> Result<(), HarnessError> {
        let Some(path) = self.mcp_config_path() else {
            return Ok(());
        };
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let serialized = serde_json::to_string_pretty(servers)?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, serialized)?;
        fs::rename(&tmp, &path)?;
        Ok(())
    }

    pub fn configure_connector(
        &self,
        params: ConnectorConfigureParams,
    ) -> Result<ConnectorStatus, HarnessError> {
        let store = self.credential_store()?;
        let (secret, token_type, account_label) = match params.auth_mode {
            AuthMode::ApiKey => {
                let key = params
                    .api_key
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| {
                        HarnessError::InvalidState(
                            "api_key is required when auth_mode is api_key".to_owned(),
                        )
                    })?;
                let label = params
                    .base_url
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .or_else(|| Some("api-key".to_owned()));
                (key.to_owned(), "ApiKey".to_owned(), label)
            }
            AuthMode::Cli => {
                let bin = params
                    .cli_binary
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| {
                        HarnessError::InvalidState(
                            "cli_binary is required when auth_mode is cli".to_owned(),
                        )
                    })?;
                (bin.to_owned(), "Cli".to_owned(), Some(bin.to_owned()))
            }
            AuthMode::OAuth => {
                return Err(HarnessError::InvalidState(
                    "use connector/oauth_start to initiate an OAuth 2.0 PKCE login".to_owned(),
                ));
            }
            _ => {
                return Err(HarnessError::InvalidState(
                    "unsupported auth_mode".to_owned(),
                ));
            }
        };

        store.set(
            &params.provider,
            StoredToken {
                access_token: secret,
                refresh_token: None,
                expires_at: None,
                token_type,
                scope: None,
                account_label: account_label.clone(),
                model: None,
            },
        )?;

        Ok(ConnectorStatus {
            provider: params.provider,
            auth_mode: params.auth_mode,
            connected: true,
            account_label,
            model: None,
            error: None,
        })
    }

    pub fn logout_connector(
        &self,
        provider: &ProviderKind,
    ) -> Result<ConnectorStatus, HarnessError> {
        let store = self.credential_store()?;
        let _ = store.remove(provider)?;

        if let Some(resolver) = &self.auth_resolver
            && let Some(status) = resolver
                .connector_statuses()
                .into_iter()
                .find(|s| &s.provider == provider)
        {
            return Ok(status);
        }

        Ok(ConnectorStatus {
            provider: provider.clone(),
            auth_mode: AuthMode::OAuth,
            connected: false,
            account_label: None,
            model: None,
            error: Some("not authenticated".to_owned()),
        })
    }

    pub fn start_connector_oauth(
        &self,
        params: ConnectorOAuthStartParams,
    ) -> Result<ConnectorOAuthStartResult, HarnessError> {
        let defaults = default_oauth_for(&params.provider);
        let pick = |value: &Option<String>, fallback: Option<&str>| -> Option<String> {
            value
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .or_else(|| fallback.map(str::to_owned))
        };
        let missing = || {
            HarnessError::InvalidState(
                "OAuth client_id, auth_url, and token_url are required for this provider; supply them explicitly or configure a known provider (anthropic, open_ai, google, github)"
                    .to_owned(),
            )
        };
        let client_id = pick(
            &params.client_id,
            defaults.as_ref().map(|d| d.client_id.as_str()),
        )
        .ok_or_else(missing)?;
        let auth_url =
            pick(&params.auth_url, defaults.as_ref().map(|d| d.auth_url)).ok_or_else(missing)?;
        let token_url =
            pick(&params.token_url, defaults.as_ref().map(|d| d.token_url)).ok_or_else(missing)?;

        let std_listener = std::net::TcpListener::bind("127.0.0.1:0")?;
        std_listener.set_nonblocking(true)?;
        let port = std_listener.local_addr()?.port();
        let redirect_uri = format!("http://127.0.0.1:{port}/callback");

        let scopes = if params.scopes.is_empty() {
            defaults
                .as_ref()
                .map_or_else(Vec::new, |d| d.scopes.clone())
        } else {
            params.scopes.clone()
        };
        let extra_params = defaults.map_or_else(BTreeMap::new, |d| d.extra_params);

        let config = OAuthConfig {
            client_id,
            auth_url,
            token_url,
            device_auth_url: None,
            redirect_uri,
            scopes,
            extra_params,
        };
        let flow = OAuthFlow::new(config);
        let pkce = OAuthFlow::generate_pkce();
        let state = OAuthFlow::generate_state();
        let authorize_url = flow.build_authorize_url(&state, &pkce)?;
        let store = self.credential_store()?;
        let provider = params.provider;
        let expected_state = state.clone();

        if let Ok(listener) = TcpListener::from_std(std_listener) {
            tokio::spawn(async move {
                match await_loopback_code(listener, port, &expected_state, Duration::from_secs(300))
                    .await
                {
                    Ok(code) => match flow.exchange_code(&code, &pkce.verifier).await {
                        Ok(token) => {
                            if let Err(err) = store.set(&provider, token) {
                                warn!(error = %err, "failed to persist OAuth token");
                            } else {
                                info!(?provider, "OAuth token stored via loopback callback");
                            }
                        }
                        Err(err) => warn!(error = %err, "OAuth token exchange failed"),
                    },
                    Err(err) => warn!(error = %err, "OAuth loopback callback failed"),
                }
            });
        }

        Ok(ConnectorOAuthStartResult {
            auth_url: authorize_url.to_string(),
            state,
        })
    }

    pub fn add_mcp_server(
        &self,
        config: McpServerConfig,
    ) -> Result<Vec<McpServerConfig>, HarnessError> {
        if config.name.trim().is_empty() {
            return Err(HarnessError::InvalidState(
                "MCP server name cannot be empty".to_owned(),
            ));
        }

        let updated = {
            let mut guard = self
                .mcp_servers
                .lock()
                .map_err(|_| HarnessError::InvalidState("mcp_servers lock poisoned".to_owned()))?;
            if let Some(existing) = guard.iter_mut().find(|s| s.name == config.name) {
                *existing = config;
            } else {
                guard.push(config);
            }
            guard.clone()
        };

        self.persist_mcp_servers(&updated)?;
        Ok(updated)
    }

    pub fn remove_mcp_server(&self, name: &str) -> Result<Vec<McpServerConfig>, HarnessError> {
        let updated = {
            let mut guard = self
                .mcp_servers
                .lock()
                .map_err(|_| HarnessError::InvalidState("mcp_servers lock poisoned".to_owned()))?;
            let before = guard.len();
            guard.retain(|s| s.name != name);
            if guard.len() == before {
                return Err(HarnessError::InvalidState(format!(
                    "unknown MCP server `{name}`"
                )));
            }
            guard.clone()
        };

        self.persist_mcp_servers(&updated)?;
        Ok(updated)
    }
}

#[derive(Debug, Clone)]
struct OAuthDefaults {
    client_id: String,
    auth_url: &'static str,
    token_url: &'static str,
    scopes: Vec<String>,
    extra_params: BTreeMap<String, String>,
}

fn default_oauth_for(provider: &ProviderKind) -> Option<OAuthDefaults> {
    let known = match provider {
        ProviderKind::Anthropic => Some((
            "anthropic",
            "https://console.anthropic.com/oauth/authorize",
            "https://console.anthropic.com/oauth/token",
            vec!["user:inference"],
            Vec::new(),
        )),
        ProviderKind::OpenAi => Some((
            "openai",
            "https://auth.openai.com/oauth/authorize",
            "https://auth.openai.com/oauth/token",
            vec!["openid", "profile", "email", "offline_access"],
            vec![("id_token_add_organizations", "true")],
        )),
        ProviderKind::Custom(name) => {
            let normalized = name
                .trim()
                .trim_start_matches("custom:")
                .to_ascii_lowercase();
            custom_oauth_defaults(&normalized).or_else(|| known_provider_by_name(&normalized))
        }
        _ => None,
    };
    let (id, auth_url, token_url, scopes, extra) = known?;
    let client_id = env_value(&format!(
        "DARKHORSE_{}_OAUTH_CLIENT_ID",
        id.to_ascii_uppercase()
    ))
    .or_else(|| env_value(&format!("{}_OAUTH_CLIENT_ID", id.to_ascii_uppercase())))
    .filter(|v| !v.is_empty())
    .unwrap_or_else(|| id.to_owned());
    let mut extra_params = BTreeMap::new();
    for (key, value) in extra {
        extra_params.insert(key.to_owned(), value.to_owned());
    }
    Some(OAuthDefaults {
        client_id,
        auth_url,
        token_url,
        scopes: scopes.into_iter().map(str::to_owned).collect(),
        extra_params,
    })
}

type KnownOAuthSpec = (
    &'static str,
    &'static str,
    &'static str,
    Vec<&'static str>,
    Vec<(&'static str, &'static str)>,
);

fn known_provider_by_name(name: &str) -> Option<KnownOAuthSpec> {
    match name {
        "anthropic" | "claude" => Some((
            "anthropic",
            "https://console.anthropic.com/oauth/authorize",
            "https://console.anthropic.com/oauth/token",
            vec!["user:inference"],
            Vec::new(),
        )),
        "openai" | "open_ai" | "chatgpt" => Some((
            "openai",
            "https://auth.openai.com/oauth/authorize",
            "https://auth.openai.com/oauth/token",
            vec!["openid", "profile", "email", "offline_access"],
            vec![("id_token_add_organizations", "true")],
        )),
        "google" | "gemini" => Some((
            "google",
            "https://accounts.google.com/o/oauth2/v2/auth",
            "https://oauth2.googleapis.com/token",
            vec![
                "openid",
                "https://www.googleapis.com/auth/cloud-platform",
                "https://www.googleapis.com/auth/generative-language.retriever",
            ],
            vec![("access_type", "offline"), ("prompt", "consent")],
        )),
        "github" => Some((
            "github",
            "https://github.com/login/oauth/authorize",
            "https://github.com/login/oauth/access_token",
            vec!["repo", "read:user", "user:email"],
            Vec::new(),
        )),
        _ => None,
    }
}

fn custom_oauth_defaults(name: &str) -> Option<KnownOAuthSpec> {
    known_provider_by_name(name)
}

fn env_value(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
}

async fn await_loopback_code(
    listener: TcpListener,
    port: u16,
    expected_state: &str,
    timeout: Duration,
) -> Result<String, String> {
    let accepted = tokio::time::timeout(timeout, listener.accept())
        .await
        .map_err(|_| "oauth loopback callback timed out".to_owned())?
        .map_err(|err| err.to_string())?;
    let (mut stream, _) = accepted;

    let mut reader = BufReader::new(&mut stream);
    let mut request_line = String::new();
    let bytes = reader
        .read_line(&mut request_line)
        .await
        .map_err(|err| err.to_string())?;
    if bytes == 0 {
        return Err("empty callback request".to_owned());
    }

    let target = request_line
        .split_whitespace()
        .nth(1)
        .ok_or_else(|| "malformed HTTP request line".to_owned())?;
    let query = target.split_once('?').map_or("", |(_, q)| q);

    let mut code = None;
    let mut state = None;
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            match k {
                "code" => code = Some(v.to_owned()),
                "state" => state = Some(v.to_owned()),
                _ => {}
            }
        }
    }

    if state.as_deref() != Some(expected_state) {
        let body = "<html><body>State mismatch.</body></html>";
        let resp = format!(
            "HTTP/1.1 400 Bad Request\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let _ = stream.write_all(resp.as_bytes()).await;
        return Err(format!("oauth state mismatch on port {port}"));
    }

    let auth_code = code.ok_or_else(|| "missing `code` parameter".to_owned())?;
    let body =
        "<html><body>DarkHorse authentication complete. You may close this window.</body></html>";
    let resp = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(resp.as_bytes()).await;
    let _ = stream.flush().await;
    Ok(auth_code)
}

#[cfg(test)]
mod tests {
    use agent_protocol::ProviderKind;

    use super::default_oauth_for;

    #[test]
    fn anthropic_and_openai_have_defaults() {
        let Some(a) = default_oauth_for(&ProviderKind::Anthropic) else {
            assert!(default_oauth_for(&ProviderKind::Anthropic).is_some());
            return;
        };
        assert!(a.auth_url.starts_with("https://"));
        assert!(a.token_url.starts_with("https://"));
        assert_ne!(a.client_id, "");
        assert_ne!(a.scopes, [] as [String; 0]);

        let Some(o) = default_oauth_for(&ProviderKind::OpenAi) else {
            assert!(default_oauth_for(&ProviderKind::OpenAi).is_some());
            return;
        };
        assert!(o.auth_url.starts_with("https://"));
        assert!(o.token_url.starts_with("https://"));
        assert_ne!(o.client_id, "");
    }

    #[test]
    fn google_and_github_custom_names_have_defaults() {
        for name in ["google", "github", "gemini", "chatgpt"] {
            let provider = ProviderKind::Custom(name.to_owned());
            assert!(default_oauth_for(&provider).is_some(), "missing {name}");
        }
        assert!(default_oauth_for(&ProviderKind::OpenAiCompatible).is_none());
        assert!(default_oauth_for(&ProviderKind::Custom("unknown-xyz".to_owned())).is_none());
    }
}
