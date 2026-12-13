use std::collections::BTreeMap;
use std::fs;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::time::Duration;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn cli_command_sync(bin: &str, args: &[&str]) -> std::process::Command {
    #[cfg(windows)]
    {
        let mut cmd = std::process::Command::new("cmd");
        cmd.arg("/C").arg(bin).args(args);
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd
    }
    #[cfg(not(windows))]
    {
        let mut cmd = std::process::Command::new(bin);
        cmd.args(args);
        cmd
    }
}

const CLI_PROBE_TIMEOUT: Duration = Duration::from_secs(5);

fn cli_command_async(bin: &str, args: &[&str]) -> tokio::process::Command {
    #[cfg(windows)]
    {
        let mut cmd = tokio::process::Command::new("cmd");
        cmd.arg("/C").arg(bin).args(args);
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd.kill_on_drop(true);
        cmd
    }
    #[cfg(not(windows))]
    {
        let mut cmd = tokio::process::Command::new(bin);
        cmd.args(args);
        cmd.kill_on_drop(true);
        cmd
    }
}

fn run_blocking<Fut, T>(fut: Fut) -> Result<T, HarnessError>
where
    Fut: std::future::Future<Output = Result<T, HarnessError>> + Send,
    T: Send,
{
    let current_handle = tokio::runtime::Handle::try_current().ok();
    if let Some(handle) = current_handle.as_ref()
        && handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread
    {
        return tokio::task::block_in_place(|| handle.block_on(fut));
    }
    std::thread::scope(|scope| {
        let joined = scope.spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|err| {
                    HarnessError::InvalidState(format!("failed to start async runtime: {err}"))
                })?;
            runtime.block_on(fut)
        });
        match joined.join() {
            Ok(result) => result,
            Err(_) => Err(HarnessError::InvalidState(
                "async connector operation failed".to_owned(),
            )),
        }
    })
}

async fn cli_command_timed_output(
    bin: &str,
    args: &[&str],
    missing_message: &str,
) -> Result<std::process::Output, HarnessError> {
    let mut cmd = cli_command_async(bin, args);
    cmd.stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let output = tokio::time::timeout(CLI_PROBE_TIMEOUT, cmd.output())
        .await
        .map_err(|_| {
            HarnessError::InvalidState(format!("CLI binary `{bin}` timed out after 5 seconds"))
        })?
        .map_err(|err| HarnessError::InvalidState(format!("{missing_message}: {err}")))?;
    Ok(output)
}

use agent_core::{CredentialStore, OAuthConfig, OAuthFlow, StoredToken};
use agent_protocol::{
    AuthMode, ConnectorAccountSummary, ConnectorConfigureParams, ConnectorOAuthStartParams,
    ConnectorOAuthStartResult, ConnectorStatus, ConnectorSwitchAccountParams, McpServerConfig,
    ProviderKind,
};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tracing::{info, warn};

use crate::error::HarnessError;
use crate::runtime::HarnessRuntime;

async fn run_oauth_callback_task(
    listener: TcpListener,
    port: u16,
    expected_state: &str,
    flow: OAuthFlow,
    pkce: agent_core::PkceChallenge,
    store: CredentialStore,
    provider: ProviderKind,
) {
    match await_loopback_code(listener, port, expected_state, Duration::from_secs(300)).await {
        Ok(code) => match flow.exchange_code(&code, &pkce.verifier).await {
            Ok(token) => {
                let label = token.account_label.clone();
                if let Err(err) =
                    store.add_or_update_account(&provider, None, label.as_deref(), token)
                {
                    warn!(error = %err, "failed to persist OAuth token");
                } else {
                    info!(?provider, "OAuth token stored via loopback callback");
                }
            }
            Err(err) => warn!(error = %err, "OAuth token exchange failed"),
        },
        Err(err) => warn!(error = %err, "OAuth loopback callback failed"),
    }
}

fn stored_account_auth_mode(token_type: &str) -> AuthMode {
    match token_type.trim().to_ascii_lowercase().as_str() {
        "apikey" | "api_key" | "api-key" => AuthMode::ApiKey,
        "cli" => AuthMode::Cli,
        _ => AuthMode::OAuth,
    }
}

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
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        let serialized = serde_json::to_string_pretty(servers)?;
        let tmp = path.with_extension("json.tmp");
        let persist_result = (|| -> Result<(), HarnessError> {
            fs::write(&tmp, serialized)?;
            fs::rename(&tmp, &path)?;
            Ok(())
        })();
        if persist_result.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        persist_result
    }

    fn status_from_store(
        &self,
        provider: &ProviderKind,
        auth_mode: AuthMode,
    ) -> Result<ConnectorStatus, HarnessError> {
        let store = self.credential_store()?;
        let (stored_accounts, active_id) = store.list_accounts(provider)?;
        let active = active_id
            .as_ref()
            .and_then(|id| stored_accounts.iter().find(|account| &account.id == id));
        let summaries: Vec<ConnectorAccountSummary> = stored_accounts
            .iter()
            .map(|account| ConnectorAccountSummary {
                id: account.id.clone(),
                label: account.label.clone(),
                auth_mode: stored_account_auth_mode(&account.token.token_type),
                active: active_id.as_deref() == Some(account.id.as_str()),
                model: account.token.model.clone(),
            })
            .collect();
        let connected = active.is_some_and(|account| !account.token.is_expired());
        let account_label = active.map(|account| account.label.clone());
        let base_url = active.and_then(|account| {
            let is_compat = matches!(provider, ProviderKind::OpenAiCompatible)
                || matches!(provider, ProviderKind::Custom(name) if name.trim().eq_ignore_ascii_case("openai-compatible") || name.trim().eq_ignore_ascii_case("open_ai_compatible") || name.trim().eq_ignore_ascii_case("local") || name.trim().eq_ignore_ascii_case("ollama"));
            if !is_compat {
                return None;
            }
            let access = account.token.access_token.trim();
            if access.starts_with("http://") || access.starts_with("https://") {
                return Some(access.to_owned());
            }
            account
                .token
                .account_label
                .as_deref()
                .map(str::trim)
                .filter(|v| v.starts_with("http://") || v.starts_with("https://"))
                .map(str::to_owned)
        });
        Ok(ConnectorStatus {
            provider: provider.clone(),
            auth_mode,
            connected,
            account_label,
            base_url,
            model: active.and_then(|account| account.token.model.clone()),
            error: if connected {
                None
            } else {
                Some("not authenticated".to_owned())
            },
            accounts: summaries,
            active_account_id: active_id,
        })
    }

    pub fn configure_connector(
        &self,
        params: &ConnectorConfigureParams,
    ) -> Result<ConnectorStatus, HarnessError> {
        run_blocking(self.configure_connector_async(params))
    }

    #[allow(clippy::too_many_lines)]
    pub async fn configure_connector_async(
        &self,
        params: &ConnectorConfigureParams,
    ) -> Result<ConnectorStatus, HarnessError> {
        let store = self.credential_store()?;
        let requested_label = params
            .account_label
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        let requested_id = params
            .account_id
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        let (secret, token_type, account_label, stored_base_url) = match params.auth_mode {
            AuthMode::ApiKey => {
                let base_url = params
                    .base_url
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned);
                let key = params
                    .api_key
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned);
                let is_compat = matches!(params.provider, ProviderKind::OpenAiCompatible)
                    || matches!(&params.provider, ProviderKind::Custom(n) if n.eq_ignore_ascii_case("openai-compatible") || n.eq_ignore_ascii_case("open_ai_compatible") || n.eq_ignore_ascii_case("local") || n.eq_ignore_ascii_case("ollama"));
                if is_compat {
                    if base_url.is_none() && key.is_none() {
                        return Err(HarnessError::InvalidState(
                            "base_url is required for OpenAI-compatible endpoints (api_key is optional for local servers such as Ollama, LM Studio and vLLM)".to_owned(),
                        ));
                    }
                    let secret = key.unwrap_or_default();
                    (
                        secret,
                        "ApiKey".to_owned(),
                        requested_label.clone().or_else(|| base_url.clone()),
                        base_url,
                    )
                } else {
                    let key = key.ok_or_else(|| {
                        HarnessError::InvalidState(
                            "api_key is required when auth_mode is api_key".to_owned(),
                        )
                    })?;
                    let label = requested_label
                        .clone()
                        .or_else(|| base_url.clone())
                        .or_else(|| Some("api-key".to_owned()));
                    (key, "ApiKey".to_owned(), label, base_url)
                }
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
                let verified = verify_cli_connector_async(bin).await?;
                (
                    bin.to_owned(),
                    "Cli".to_owned(),
                    Some(requested_label.clone().unwrap_or(verified)),
                    None,
                )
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

        store.add_or_update_account(
            &params.provider,
            requested_id.as_deref(),
            account_label.as_deref(),
            StoredToken {
                access_token: secret,
                refresh_token: None,
                expires_at: None,
                token_type,
                scope: stored_base_url,
                account_label: account_label.clone(),
                model: None,
            },
        )?;

        self.status_from_store(&params.provider, params.auth_mode)
    }

    pub fn switch_connector_account(
        &self,
        params: &ConnectorSwitchAccountParams,
    ) -> Result<ConnectorStatus, HarnessError> {
        let store = self.credential_store()?;
        let account = store.switch_account(&params.provider, &params.account_id)?;
        let auth_mode = stored_account_auth_mode(&account.token.token_type);
        self.status_from_store(&params.provider, auth_mode)
    }

    pub fn logout_connector(
        &self,
        provider: &ProviderKind,
        account_id: Option<&str>,
    ) -> Result<ConnectorStatus, HarnessError> {
        let target_id = match account_id {
            Some(raw) => {
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    return Err(HarnessError::InvalidState(
                        "account_id must not be blank".to_owned(),
                    ));
                }
                Some(trimmed)
            }
            None => None,
        };
        let store = self.credential_store()?;
        let (affected_token_type, was_cli_backed) = if let Some(target) = target_id {
            let (accounts, _) = store.list_accounts(provider)?;
            let token_type = accounts
                .iter()
                .find(|account| account.id == target)
                .map(|account| account.token.token_type.clone());
            let cli_backed = token_type
                .as_deref()
                .is_some_and(|value| value.trim().eq_ignore_ascii_case("cli"));
            (token_type, cli_backed)
        } else {
            let token_type = store.get(provider)?.map(|token| token.token_type);
            let cli_backed = token_type
                .as_deref()
                .is_some_and(|value| value.trim().eq_ignore_ascii_case("cli"));
            (token_type, cli_backed)
        };
        let removed = store.remove_account(provider, target_id)?;
        if target_id.is_none() {
            if let ProviderKind::Custom(name) = provider {
                let lowered = name.trim().to_ascii_lowercase();
                if lowered == "github" || lowered == "github-mcp" {
                    let alias = ProviderKind::Custom(if lowered == "github" {
                        "github-mcp".to_owned()
                    } else {
                        "github".to_owned()
                    });
                    let _ = store.remove_account(&alias, None);
                }
            }
        }
        if removed && was_cli_backed && is_cli_browser_provider(provider) {
            run_cli_logout(provider);
        }
        let default_mode = match provider {
            ProviderKind::OpenAi | ProviderKind::OpenAiCompatible => AuthMode::ApiKey,
            ProviderKind::Custom(_) => AuthMode::Cli,
            _ => AuthMode::OAuth,
        };
        let auth_mode = affected_token_type
            .as_deref()
            .map_or(default_mode, stored_account_auth_mode);
        let mut status = self.status_from_store(provider, auth_mode)?;
        if target_id.is_none() {
            status.connected = false;
            status.account_label = None;
            status.model = None;
            status.error = Some("not authenticated".to_owned());
            status.active_account_id = None;
        } else if status.active_account_id.is_none() {
            status.connected = false;
            status.account_label = None;
            status.model = None;
            status.error = Some("not authenticated".to_owned());
        }
        Ok(status)
    }

    pub fn start_connector_oauth(
        &self,
        params: ConnectorOAuthStartParams,
    ) -> Result<ConnectorOAuthStartResult, HarnessError> {
        run_blocking(self.start_connector_oauth_async(params))
    }

    #[allow(clippy::too_many_lines)]
    pub async fn start_connector_oauth_async(
        &self,
        params: ConnectorOAuthStartParams,
    ) -> Result<ConnectorOAuthStartResult, HarnessError> {
        let has_explicit_oauth = params
            .client_id
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
            || params
                .auth_url
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty());

        if !has_explicit_oauth {
            if matches!(params.provider, ProviderKind::Anthropic)
                || matches!(&params.provider, ProviderKind::Custom(n) if n.eq_ignore_ascii_case("claude") || n.eq_ignore_ascii_case("anthropic"))
            {
                return self.start_claude_browser_auth_async(&params.provider).await;
            }
            if matches!(&params.provider, ProviderKind::Custom(n) if n.trim().eq_ignore_ascii_case("github") || n.trim().eq_ignore_ascii_case("github-mcp"))
            {
                let normalized = ProviderKind::Custom("github".to_owned());
                return self.start_github_browser_auth_async(&normalized).await;
            }
            if matches!(params.provider, ProviderKind::OpenAiCompatible) {
                return Err(HarnessError::InvalidState(
                    "OpenAI-compatible endpoints use connector/configure with base_url instead of browser OAuth".to_owned(),
                ));
            }
        }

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

        let preferred_port = if has_explicit_oauth {
            None
        } else {
            defaults.as_ref().and_then(|d| d.preferred_port)
        };
        let callback_path = if has_explicit_oauth {
            "/callback"
        } else {
            defaults.as_ref().map_or("/callback", |d| d.callback_path)
        };
        let std_listener = match preferred_port {
            Some(port) => std::net::TcpListener::bind(("127.0.0.1", port))
                .or_else(|_| std::net::TcpListener::bind("127.0.0.1:0"))?,
            None => std::net::TcpListener::bind("127.0.0.1:0")?,
        };
        std_listener.set_nonblocking(true)?;
        let port = std_listener.local_addr()?.port();
        let redirect_host = if preferred_port.is_some() {
            "localhost"
        } else {
            "127.0.0.1"
        };
        let redirect_uri = format!("http://{redirect_host}:{port}{callback_path}");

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

        let can_spawn_on_current = tokio::runtime::Handle::try_current()
            .is_ok_and(|h| h.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread);
        if can_spawn_on_current {
            match TcpListener::from_std(std_listener) {
                Ok(listener) => {
                    tokio::spawn(async move {
                        run_oauth_callback_task(
                            listener,
                            port,
                            &expected_state,
                            flow,
                            pkce,
                            store,
                            provider,
                        )
                        .await;
                    });
                }
                Err(err) => {
                    warn!(error = %err, "failed to convert loopback listener for OAuth callback");
                }
            }
        } else {
            let _ = std::thread::Builder::new()
                .name("darkhorse-oauth-cb".to_owned())
                .spawn(move || {
                    if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                    {
                        rt.block_on(async move {
                            match TcpListener::from_std(std_listener) {
                                Ok(listener) => {
                                    run_oauth_callback_task(
                                        listener,
                                        port,
                                        &expected_state,
                                        flow,
                                        pkce,
                                        store,
                                        provider,
                                    )
                                    .await;
                                }
                                Err(err) => {
                                    warn!(error = %err, "failed to convert loopback listener for OAuth callback");
                                }
                            }
                        });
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
    preferred_port: Option<u16>,
    callback_path: &'static str,
}

impl HarnessRuntime {
    async fn start_claude_browser_auth_async(
        &self,
        provider: &ProviderKind,
    ) -> Result<ConnectorOAuthStartResult, HarnessError> {
        let store = self.credential_store()?;
        let already_connected = store.get(provider)?.is_some_and(|t| !t.is_expired());
        if !already_connected && let Ok(label) = probe_claude_cli_account_async().await {
            store.add_or_update_account(
                provider,
                None,
                Some(label.as_str()),
                StoredToken {
                    access_token: "claude".to_owned(),
                    refresh_token: None,
                    expires_at: None,
                    token_type: "Cli".to_owned(),
                    scope: Some("claude.ai".to_owned()),
                    account_label: Some(label.clone()),
                    model: None,
                },
            )?;
            return Ok(ConnectorOAuthStartResult {
                auth_url: String::new(),
                state: "connected".to_owned(),
            });
        }
        let provider_owned = provider.clone();
        tokio::spawn(async move {
            let status = cli_command_async("claude", &["auth", "login"])
                .status()
                .await;
            if matches!(status, Ok(s) if s.success())
                && let Ok(label) = probe_claude_cli_account_async().await
            {
                let _ = store.add_or_update_account(
                    &provider_owned,
                    None,
                    Some(label.as_str()),
                    StoredToken {
                        access_token: "claude".to_owned(),
                        refresh_token: None,
                        expires_at: None,
                        token_type: "Cli".to_owned(),
                        scope: Some("claude.ai".to_owned()),
                        account_label: Some(label.clone()),
                        model: None,
                    },
                );
            }
        });
        Ok(ConnectorOAuthStartResult {
            auth_url: String::new(),
            state: "claude-cli-login".to_owned(),
        })
    }

    async fn start_github_browser_auth_async(
        &self,
        provider: &ProviderKind,
    ) -> Result<ConnectorOAuthStartResult, HarnessError> {
        let store = self.credential_store()?;
        let already_connected = store.get(provider)?.is_some_and(|t| !t.is_expired());
        if !already_connected && let Ok(label) = probe_gh_cli_account_async().await {
            store.add_or_update_account(
                provider,
                None,
                Some(label.as_str()),
                StoredToken {
                    access_token: "gh".to_owned(),
                    refresh_token: None,
                    expires_at: None,
                    token_type: "Cli".to_owned(),
                    scope: Some("github.com".to_owned()),
                    account_label: Some(label.clone()),
                    model: None,
                },
            )?;
            return Ok(ConnectorOAuthStartResult {
                auth_url: String::new(),
                state: "connected".to_owned(),
            });
        }
        let provider_owned = provider.clone();
        tokio::spawn(async move {
            #[cfg(windows)]
            let status = tokio::process::Command::new("cmd")
                .args([
                    "/C",
                    "start",
                    "/WAIT",
                    "DarkHorse GitHub Login",
                    "gh",
                    "auth",
                    "login",
                    "--web",
                    "-h",
                    "github.com",
                ])
                .status()
                .await;
            #[cfg(not(windows))]
            let status = cli_command_async("gh", &["auth", "login", "--web", "-h", "github.com"])
                .status()
                .await;
            if matches!(status, Ok(s) if s.success())
                && let Ok(label) = probe_gh_cli_account_async().await
            {
                let _ = store.add_or_update_account(
                    &provider_owned,
                    None,
                    Some(label.as_str()),
                    StoredToken {
                        access_token: "gh".to_owned(),
                        refresh_token: None,
                        expires_at: None,
                        token_type: "Cli".to_owned(),
                        scope: Some("github.com".to_owned()),
                        account_label: Some(label.clone()),
                        model: None,
                    },
                );
            }
        });
        Ok(ConnectorOAuthStartResult {
            auth_url: String::new(),
            state: "gh-cli-login".to_owned(),
        })
    }
}

fn is_cli_browser_provider(provider: &ProviderKind) -> bool {
    matches!(provider, ProviderKind::Anthropic)
        || matches!(&provider, ProviderKind::Custom(n) if n.trim().eq_ignore_ascii_case("github") || n.trim().eq_ignore_ascii_case("github-mcp") || n.trim().eq_ignore_ascii_case("claude") || n.trim().eq_ignore_ascii_case("anthropic"))
}

fn normalized_provider_name(provider: &ProviderKind) -> String {
    match provider {
        ProviderKind::Anthropic => "anthropic".to_owned(),
        ProviderKind::OpenAi => "openai".to_owned(),
        ProviderKind::OpenAiCompatible => "openai_compatible".to_owned(),
        ProviderKind::Custom(name) => name.trim().to_ascii_lowercase(),
        _ => "unknown".to_owned(),
    }
}

fn run_cli_logout(provider: &ProviderKind) {
    let name = normalized_provider_name(provider);
    if name == "github" || name == "github-mcp" {
        let _ = cli_command_sync("gh", &["auth", "logout", "--hostname", "github.com"])
            .stdin(std::process::Stdio::piped())
            .output();
        return;
    }
    if name == "anthropic" || name == "claude" {
        let _ = cli_command_sync("claude", &["auth", "logout"]).output();
    }
}

async fn verify_cli_connector_async(bin: &str) -> Result<String, HarnessError> {
    let lower = bin.trim().to_ascii_lowercase();
    if lower == "claude"
        || lower.ends_with("\\claude.exe")
        || lower.ends_with("\\claude.cmd")
        || lower.ends_with("/claude")
    {
        return probe_claude_cli_account_async().await;
    }
    if lower == "gh" || lower.ends_with("\\gh.exe") || lower.ends_with("/gh") {
        return probe_gh_cli_account_async().await;
    }
    let output = cli_command_timed_output(
        bin,
        &["--version"],
        &format!("CLI binary `{bin}` could not be executed"),
    )
    .await?;
    if !output.status.success() {
        return Err(HarnessError::InvalidState(format!(
            "CLI binary `{bin}` exited with status {}",
            output.status
        )));
    }
    let version = String::from_utf8_lossy(&output.stdout)
        .lines()
        .next()
        .unwrap_or(bin)
        .trim()
        .to_owned();
    Ok(if version.is_empty() {
        bin.to_owned()
    } else {
        version
    })
}

async fn probe_claude_cli_account_async() -> Result<String, HarnessError> {
    let output = cli_command_timed_output(
        "claude",
        &["auth", "status"],
        "Claude CLI (`claude`) not found or failed to run",
    )
    .await?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed: serde_json::Value = serde_json::from_str(&stdout).map_err(|_| {
        HarnessError::InvalidState(
            "Claude CLI is installed but not signed in; run `claude auth login`".to_owned(),
        )
    })?;
    let logged_in = parsed
        .get("loggedIn")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    if !logged_in {
        return Err(HarnessError::InvalidState(
            "Claude CLI is not signed in; click Connect with Browser to sign in on claude.ai"
                .to_owned(),
        ));
    }
    let email = parsed
        .get("email")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("claude.ai");
    let method = parsed
        .get("authMethod")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("claude.ai");
    let plan = parsed
        .get("subscriptionType")
        .and_then(serde_json::Value::as_str);
    Ok(match plan {
        Some(p) if !p.is_empty() => format!("{email} ({method} • {p})"),
        _ => format!("{email} ({method})"),
    })
}

async fn probe_gh_cli_account_async() -> Result<String, HarnessError> {
    let output = cli_command_timed_output(
        "gh",
        &["auth", "status", "--hostname", "github.com"],
        "GitHub CLI (`gh`) not found or failed to run",
    )
    .await?;
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    if !output.status.success() {
        return Err(HarnessError::InvalidState(
            "GitHub CLI (`gh`) is not signed in; click Connect with Browser to sign in".to_owned(),
        ));
    }
    let mut current_account: Option<String> = None;
    let mut fallback_account: Option<String> = None;
    for line in combined.lines() {
        if let Some((_, rest)) = line.split_once("account ") {
            let name = rest.split_whitespace().next().unwrap_or("").trim();
            if !name.is_empty() {
                current_account = Some(name.to_owned());
                if fallback_account.is_none() {
                    fallback_account = Some(name.to_owned());
                }
            }
        } else if line.contains("Active account: true")
            && let Some(acct) = current_account.clone()
        {
            return Ok(format!("@{acct} (github.com)"));
        }
    }
    if let Some(acct) = fallback_account {
        return Ok(format!("@{acct} (github.com)"));
    }
    Ok("github.com (gh CLI)".to_owned())
}

fn default_oauth_for(provider: &ProviderKind) -> Option<OAuthDefaults> {
    let known = match provider {
        ProviderKind::Anthropic => Some((
            "anthropic",
            "https://claude.ai/oauth/authorize",
            "https://console.anthropic.com/v1/oauth/token",
            vec!["user:inference"],
            Vec::new(),
            None,
            "/callback",
            None,
        )),
        ProviderKind::OpenAi => Some((
            "openai",
            "https://auth.openai.com/oauth/authorize",
            "https://auth.openai.com/oauth/token",
            vec!["openid", "profile", "email", "offline_access"],
            vec![
                ("id_token_add_organizations", "true"),
                ("codex_cli_simplified_flow", "true"),
                ("originator", "codex_cli_rs"),
            ],
            Some(1455),
            "/auth/callback",
            Some("app_EMoamEEZ73f0CkXaXp7hrann"),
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
    let (id, auth_url, token_url, scopes, extra, preferred_port, callback_path, default_client_id) =
        known?;
    let client_id = env_value(&format!(
        "DARKHORSE_{}_OAUTH_CLIENT_ID",
        id.to_ascii_uppercase()
    ))
    .or_else(|| env_value(&format!("{}_OAUTH_CLIENT_ID", id.to_ascii_uppercase())))
    .filter(|v| !v.is_empty())
    .or_else(|| default_client_id.map(str::to_owned))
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
        preferred_port,
        callback_path,
    })
}

type KnownOAuthSpec = (
    &'static str,
    &'static str,
    &'static str,
    Vec<&'static str>,
    Vec<(&'static str, &'static str)>,
    Option<u16>,
    &'static str,
    Option<&'static str>,
);

fn known_provider_by_name(name: &str) -> Option<KnownOAuthSpec> {
    match name {
        "anthropic" | "claude" => Some((
            "anthropic",
            "https://claude.ai/oauth/authorize",
            "https://console.anthropic.com/v1/oauth/token",
            vec!["user:inference"],
            Vec::new(),
            None,
            "/callback",
            None,
        )),
        "openai" | "open_ai" | "chatgpt" => Some((
            "openai",
            "https://auth.openai.com/oauth/authorize",
            "https://auth.openai.com/oauth/token",
            vec!["openid", "profile", "email", "offline_access"],
            vec![
                ("id_token_add_organizations", "true"),
                ("codex_cli_simplified_flow", "true"),
                ("originator", "codex_cli_rs"),
            ],
            Some(1455),
            "/auth/callback",
            Some("app_EMoamEEZ73f0CkXaXp7hrann"),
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
            None,
            "/callback",
            None,
        )),
        "github" => Some((
            "github",
            "https://github.com/login/device",
            "https://github.com/login/oauth/access_token",
            vec!["repo", "read:user", "user:email"],
            Vec::new(),
            None,
            "/callback",
            None,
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
