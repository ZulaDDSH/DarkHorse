use std::collections::BTreeMap;
use std::fs;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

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

fn cli_command_async(bin: &str, args: &[&str]) -> tokio::process::Command {
    #[cfg(windows)]
    {
        let mut cmd = tokio::process::Command::new("cmd");
        cmd.arg("/C").arg(bin).args(args);
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd
    }
    #[cfg(not(windows))]
    {
        let mut cmd = tokio::process::Command::new(bin);
        cmd.args(args);
        cmd
    }
}

/// Longest an account probe may delay a `connector/oauth_start` reply.
const CLI_PROBE_TIMEOUT: Duration = Duration::from_secs(8);

async fn bounded_output(
    mut cmd: tokio::process::Command,
    limit: Duration,
) -> std::io::Result<std::process::Output> {
    cmd.stdin(std::process::Stdio::null()).kill_on_drop(true);
    tokio::time::timeout(limit, cmd.output())
        .await
        .unwrap_or_else(|_| Err(std::io::ErrorKind::TimedOut.into()))
}

use agent_core::{CredentialStore, OAuthConfig, OAuthFlow, StoredToken};
use agent_protocol::{
    AuthMode, ConnectorAccountSummary, ConnectorCliPackageStatus, ConnectorConfigureParams,
    ConnectorOAuthStartParams, ConnectorOAuthStartResult, ConnectorStatus,
    ConnectorSwitchAccountParams, ConnectorUpdateCliResult, ConnectorUsageSummary, McpServerConfig,
    ProviderKind,
};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tracing::{info, warn};

use crate::error::HarnessError;
use crate::runtime::HarnessRuntime;

const FIRST_CLASS_API_KEY_PROVIDERS: &[(&str, &str, &[&str])] = &[
    (
        "deepseek",
        "https://api.deepseek.com/v1",
        &[
            "deepseek-flash",
            "deepseek-v4.1-flash-1214",
            "deepseek-v4-pro",
            "deepseek-reasoner",
            "deepseek-chat",
        ],
    ),
    (
        "meta",
        "https://api.llama.com/compat/v1",
        &[
            "Llama-4-Maverick-17B-128E-Instruct-FP8",
            "Llama-4-Scout-17B-16E-Instruct-FP8",
        ],
    ),
    (
        "gemini",
        "https://generativelanguage.googleapis.com/v1beta/openai",
        &[
            "gemini-4-argon",
            "gemini-3.8-flash",
            "gemini-3.5-flash-lite",
        ],
    ),
    ("xai", "https://api.x.ai/v1", &["grok-4.7", "grok-4-fast"]),
    (
        "openrouter",
        "https://openrouter.ai/api/v1",
        &[
            "openrouter/auto",
            "openrouter/free",
            "anthropic/claude-opus-5-5",
            "anthropic/claude-sonnet-5-5",
            "deepseek/deepseek-v4.1-flash-1214",
        ],
    ),
    (
        "groq",
        "https://api.groq.com/openai/v1",
        &["groq/llama-3.3-70b-versatile", "groq/llama-3.1-8b-instant"],
    ),
];

const OPENCODE_DEFAULT_API_BASE_URL: &str = "https://opencode.ai/zen/v1";
const OPENCODE_GO_API_BASE_URL: &str = "https://opencode.ai/zen/go/v1";

const OPENCODE_DEFAULT_MODELS: &[&str] = &[
    "opencode/deepseek-v4.1-flash-1214",
    "opencode/deepseek-v4.1-flash",
    "opencode/deepseek-v4-pro",
    "opencode/claude-opus-5-5",
    "opencode/claude-sonnet-5-5",
    "opencode/claude-haiku-5-5",
    "opencode/gpt-6.3-astra",
    "opencode/gpt-6.2-sol",
    "opencode/gpt-6.1-terra",
    "opencode/gpt-6-luna",
    "opencode/gemini-4-argon",
    "opencode/gemini-3.8-flash",
    "opencode/glm-5.4",
    "opencode/kimi-k3.1-pro",
    "opencode/qwen4-max",
    "opencode/grok-4.7",
];

fn normalize_opencode_model_id(id: &str) -> String {
    let trimmed = id.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("opencode/") || lower.starts_with("opencode-go/") {
        trimmed.to_owned()
    } else {
        format!("opencode/{trimmed}")
    }
}

const ANTHROPIC_DEFAULT_MODELS: &[&str] = &[
    "claude-fable-5-2",
    "claude-opus-5-5",
    "claude-sonnet-5-5",
    "claude-haiku-5-5",
];

const FREEBUFF_DEFAULT_MODELS: &[&str] = &["freebuff/default"];

const OPENAI_DEFAULT_MODELS: &[&str] = &["gpt-6.3-astra", "gpt-6.2-sol", "gpt-6-luna"];

fn default_models_for_provider(provider: &ProviderKind) -> Vec<String> {
    match provider {
        ProviderKind::Anthropic => ANTHROPIC_DEFAULT_MODELS
            .iter()
            .map(|m| (*m).to_owned())
            .collect(),
        ProviderKind::OpenAi => {
            let mut models = read_codex_cli_cached_models();
            models.extend(OPENAI_DEFAULT_MODELS.iter().map(|m| (*m).to_owned()));
            dedup_models(models)
        }
        ProviderKind::Custom(name) if name.trim().eq_ignore_ascii_case("freebuff") => {
            let mut models = Vec::new();
            if let Some(configured) = freebuff_configured_model() {
                models.push(configured);
            }
            models.extend(FREEBUFF_DEFAULT_MODELS.iter().map(|m| (*m).to_owned()));
            dedup_models(models)
        }
        ProviderKind::Custom(name) if name.trim().eq_ignore_ascii_case("opencode") => {
            OPENCODE_DEFAULT_MODELS
                .iter()
                .map(|m| (*m).to_owned())
                .collect()
        }
        ProviderKind::Custom(name) => first_class_api_key_spec(name)
            .map(|(_, _, models)| models.iter().map(|m| (*m).to_owned()).collect())
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

fn first_class_api_key_spec(
    name: &str,
) -> Option<(&'static str, &'static str, &'static [&'static str])> {
    let lowered = name.trim().to_ascii_lowercase();
    match lowered.as_str() {
        "deepseek" => FIRST_CLASS_API_KEY_PROVIDERS.first().copied(),
        "meta" | "llama" => FIRST_CLASS_API_KEY_PROVIDERS.get(1).copied(),
        "gemini" | "google" => FIRST_CLASS_API_KEY_PROVIDERS.get(2).copied(),
        "xai" | "grok" => FIRST_CLASS_API_KEY_PROVIDERS.get(3).copied(),
        "openrouter" => FIRST_CLASS_API_KEY_PROVIDERS.get(4).copied(),
        "groq" => FIRST_CLASS_API_KEY_PROVIDERS.get(5).copied(),
        _ => None,
    }
}

fn default_api_base_url_for(provider: &ProviderKind) -> Option<&'static str> {
    match provider {
        ProviderKind::Custom(name) => {
            if name.trim().eq_ignore_ascii_case("opencode") {
                return Some(OPENCODE_DEFAULT_API_BASE_URL);
            }
            first_class_api_key_spec(name).map(|(_, base_url, _)| base_url)
        }
        _ => None,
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
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let serialized = serde_json::to_string_pretty(servers)?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, serialized)?;
        fs::rename(&tmp, &path)?;
        Ok(())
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
        let connected = active.is_some_and(|account| store.is_usable(&account.token));
        let account_label = active.map(|account| account.label.clone());
        let default_models = if connected {
            default_models_for_provider(provider)
        } else {
            Vec::new()
        };
        Ok(ConnectorStatus {
            provider: provider.clone(),
            auth_mode,
            connected,
            account_label,
            model: active.and_then(|account| account.token.model.clone()),
            error: if connected {
                None
            } else {
                Some("not authenticated".to_owned())
            },
            accounts: summaries,
            active_account_id: active_id,
            usage: None,
            available_models: default_models,
            cli_package: None,
        })
    }

    #[allow(clippy::too_many_lines)]
    pub async fn connector_statuses_async(&self) -> Vec<ConnectorStatus> {
        let mut statuses = self.connector_statuses();
        for &(name, _, _) in FIRST_CLASS_API_KEY_PROVIDERS {
            let already_present = statuses.iter().any(|s| {
                matches!(&s.provider, ProviderKind::Custom(n) if n.trim().eq_ignore_ascii_case(name))
            });
            if !already_present {
                let provider = ProviderKind::Custom(name.to_owned());
                if let Ok(status) = self.status_from_store(&provider, AuthMode::ApiKey) {
                    statuses.push(status);
                }
            }
        }
        let has_freebuff = statuses.iter().any(
            |s| s.connected && matches!(&s.provider, ProviderKind::Custom(n) if n.eq_ignore_ascii_case("freebuff")),
        );
        if offline_registry_enabled() {
            for status in &mut statuses {
                if status.connected && status.available_models.is_empty() {
                    let defaults = default_models_for_provider(&status.provider);
                    if !defaults.is_empty() {
                        status.available_models = defaults;
                    }
                }
            }
            if has_freebuff && let Some(usage) = fetch_freebuff_usage_async().await {
                for status in &mut statuses {
                    if matches!(&status.provider, ProviderKind::Custom(n) if n.eq_ignore_ascii_case("freebuff"))
                    {
                        status.usage = Some(usage.clone());
                    }
                }
            }
            return statuses;
        }
        let store = self.credential_store().ok();
        let tasks = statuses.into_iter().map(|mut status| {
            let token = if status.connected {
                store
                    .as_ref()
                    .and_then(|s| s.get(&status.provider).ok().flatten())
            } else {
                None
            };
            let env_key = if status.connected {
                match &status.provider {
                    ProviderKind::Anthropic => env_value("ANTHROPIC_API_KEY"),
                    ProviderKind::OpenAi => env_value("OPENAI_API_KEY"),
                    _ => None,
                }
            } else {
                None
            };
            let is_connected_freebuff = status.connected
                && matches!(&status.provider, ProviderKind::Custom(n) if n.eq_ignore_ascii_case("freebuff"));
            async move {
                let cli_fut = probe_cli_package_status_async(&status.provider);
                let models_fut = async {
                    if !status.connected {
                        return Vec::new();
                    }
                    fetch_provider_models_async(
                        &status.provider,
                        token.as_ref(),
                        env_key.as_deref(),
                        status.model.as_deref(),
                    )
                    .await
                };
                let usage_fut = async {
                    if !status.connected {
                        return None;
                    }
                    if is_connected_freebuff {
                        fetch_freebuff_usage_async().await
                    } else if matches!(&status.provider, ProviderKind::Custom(n) if n.eq_ignore_ascii_case("github") || n.eq_ignore_ascii_case("github-mcp")) {
                        fetch_github_usage_async().await
                    } else if matches!(status.provider, ProviderKind::Anthropic) {
                        fetch_anthropic_usage_async().await
                    } else if matches!(status.provider, ProviderKind::OpenAi) {
                        Some(fetch_openai_usage(token.as_ref()))
                    } else {
                        None
                    }
                };
                let (cli_pkg, models, usage) = tokio::join!(cli_fut, models_fut, usage_fut);
                status.cli_package = cli_pkg;
                if !models.is_empty() {
                    status.available_models = models;
                } else if status.connected && status.available_models.is_empty() {
                    let defaults = default_models_for_provider(&status.provider);
                    if !defaults.is_empty() {
                        status.available_models = defaults;
                    }
                }
                if let Some(u) = usage {
                    status.usage = Some(u);
                }
                status
            }
        });
        futures_util::future::join_all(tasks).await
    }

    pub async fn update_connector_cli_async(
        &self,
        provider: &ProviderKind,
    ) -> Result<ConnectorUpdateCliResult, HarnessError> {
        let Some((package_name, _binary)) = cli_package_spec(provider) else {
            return Err(HarnessError::InvalidState(
                "this provider does not have a managed npm CLI package".to_owned(),
            ));
        };
        let target_spec = format!("{package_name}@latest");
        let mut cmd = cli_command_async("npm", &["install", "-g", target_spec.as_str()]);
        cmd.kill_on_drop(true);
        let output = tokio::time::timeout(Duration::from_secs(120), cmd.output())
            .await
            .map_err(|_| {
                HarnessError::InvalidState(format!("timed out installing `{target_spec}` via npm"))
            })?
            .map_err(|err| {
                HarnessError::InvalidState(format!(
                    "failed to run npm to install `{target_spec}`: {err}"
                ))
            })?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            let detail = if stderr.is_empty() {
                format!("exit status {}", output.status)
            } else {
                stderr.lines().last().unwrap_or(&stderr).to_owned()
            };
            return Err(HarnessError::InvalidState(format!(
                "npm install `{target_spec}` failed: {detail}"
            )));
        }
        invalidate_npm_version_cache(package_name);
        let cli_pkg = probe_cli_package_status_async(provider).await;
        let installed_version = cli_pkg.as_ref().and_then(|c| c.installed_version.clone());
        let mut status = self
            .connector_statuses_async()
            .await
            .into_iter()
            .find(|s| &s.provider == provider)
            .unwrap_or(ConnectorStatus {
                provider: provider.clone(),
                auth_mode: AuthMode::Cli,
                connected: false,
                account_label: None,
                model: None,
                error: Some("not authenticated".to_owned()),
                accounts: Vec::new(),
                active_account_id: None,
                usage: None,
                available_models: Vec::new(),
                cli_package: cli_pkg,
            });
        if status.cli_package.is_none() {
            status.cli_package = probe_cli_package_status_async(provider).await;
        }
        Ok(ConnectorUpdateCliResult {
            status,
            installed_version,
        })
    }

    #[allow(clippy::too_many_lines)]
    pub fn configure_connector(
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
                    let effective_base_url = base_url
                        .or_else(|| default_api_base_url_for(&params.provider).map(str::to_owned));
                    let label = requested_label
                        .clone()
                        .or_else(|| effective_base_url.clone())
                        .or_else(|| Some("api-key".to_owned()));
                    (key, "ApiKey".to_owned(), label, effective_base_url)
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
                let verified = verify_cli_connector(bin)?;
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
        if matches!(params.provider, ProviderKind::Anthropic) {
            if let Ok((_, Some(prev_id))) = store.list_accounts(&params.provider) {
                snapshot_claude_credentials(&prev_id);
            }
        }
        let account = store.switch_account(&params.provider, &params.account_id)?;
        if matches!(params.provider, ProviderKind::Anthropic) {
            restore_claude_credentials(&account.id);
            invalidate_anthropic_usage_cache();
        }
        let auth_mode = stored_account_auth_mode(&account.token.token_type);
        self.status_from_store(&params.provider, auth_mode)
    }

    pub fn logout_connector(
        &self,
        provider: &ProviderKind,
        account_id: Option<&str>,
    ) -> Result<ConnectorStatus, HarnessError> {
        let store = self.credential_store()?;
        let target_id = account_id.map(str::trim).filter(|value| !value.is_empty());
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
            ProviderKind::Custom(name) if first_class_api_key_spec(name).is_some() => {
                AuthMode::ApiKey
            }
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

    #[allow(clippy::too_many_lines)]
    pub async fn start_connector_oauth(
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
                return self.start_claude_browser_auth(&params.provider).await;
            }
            if matches!(&params.provider, ProviderKind::Custom(n) if n.trim().eq_ignore_ascii_case("github") || n.trim().eq_ignore_ascii_case("github-mcp"))
            {
                let normalized = ProviderKind::Custom("github".to_owned());
                return self.start_github_browser_auth(&normalized).await;
            }
            if matches!(&params.provider, ProviderKind::Custom(n) if n.trim().eq_ignore_ascii_case("freebuff"))
            {
                let normalized = ProviderKind::Custom("freebuff".to_owned());
                return self.start_freebuff_browser_auth(&normalized).await;
            }
            if matches!(&params.provider, ProviderKind::Custom(n) if n.trim().eq_ignore_ascii_case("opencode"))
            {
                let normalized = ProviderKind::Custom("opencode".to_owned());
                return self.start_opencode_browser_auth(&normalized).await;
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

        if let Ok(listener) = TcpListener::from_std(std_listener) {
            tokio::spawn(async move {
                match await_loopback_code(
                    listener,
                    port,
                    callback_path,
                    &expected_state,
                    Duration::from_secs(300),
                )
                .await
                {
                    Ok(code) => match flow.exchange_code(&code, &pkce.verifier).await {
                        Ok(token) => {
                            let label = token.account_label.clone();
                            let refresh = token.refresh_token.clone();
                            if let Err(err) = store.add_or_update_account(
                                &provider,
                                None,
                                label.as_deref(),
                                token,
                            ) {
                                warn!(error = %err, "failed to persist OAuth token");
                            } else {
                                info!(?provider, "OAuth token stored via loopback callback");
                                if let Some(refresh) = refresh
                                    && let Err(err) =
                                        store.set_oauth_client(&refresh, flow.config())
                                {
                                    warn!(error = %err, "failed to persist OAuth client");
                                }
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
    preferred_port: Option<u16>,
    callback_path: &'static str,
}

impl HarnessRuntime {
    async fn start_claude_browser_auth(
        &self,
        provider: &ProviderKind,
    ) -> Result<ConnectorOAuthStartResult, HarnessError> {
        let store = self.credential_store()?;
        let already_connected = store.get(provider)?.is_some_and(|t| !t.is_expired());
        if !already_connected && let Ok(label) = probe_claude_cli_account_async().await {
            let saved_id = store.add_or_update_account(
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
            snapshot_claude_credentials(&saved_id);
            invalidate_anthropic_usage_cache();
            return Ok(ConnectorOAuthStartResult {
                auth_url: String::new(),
                state: "connected".to_owned(),
            });
        }
        if let Ok((_, Some(current_id))) = store.list_accounts(provider) {
            snapshot_claude_credentials(&current_id);
        }
        let provider_owned = provider.clone();
        tokio::spawn(async move {
            let status = cli_command_async("claude", &["auth", "login"])
                .status()
                .await;
            if matches!(status, Ok(s) if s.success())
                && let Ok(label) = probe_claude_cli_account_async().await
                && let Ok(new_id) = store.add_or_update_account(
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
                )
            {
                snapshot_claude_credentials(&new_id);
                invalidate_anthropic_usage_cache();
            }
        });
        Ok(ConnectorOAuthStartResult {
            auth_url: String::new(),
            state: "claude-cli-login".to_owned(),
        })
    }

    async fn start_github_browser_auth(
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

    async fn start_freebuff_browser_auth(
        &self,
        provider: &ProviderKind,
    ) -> Result<ConnectorOAuthStartResult, HarnessError> {
        let store = self.credential_store()?;
        let already_connected = store.get(provider)?.is_some_and(|t| !t.is_expired());
        if !already_connected && let Ok(label) = probe_freebuff_cli_account_async().await {
            store.add_or_update_account(
                provider,
                None,
                Some(label.as_str()),
                StoredToken {
                    access_token: "freebuff".to_owned(),
                    refresh_token: None,
                    expires_at: None,
                    token_type: "Cli".to_owned(),
                    scope: Some("codebuff.com".to_owned()),
                    account_label: Some(label.clone()),
                    model: freebuff_configured_model(),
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
                    "DarkHorse Freebuff Login",
                    "freebuff",
                    "login",
                ])
                .status()
                .await;
            #[cfg(not(windows))]
            let status = cli_command_async("freebuff", &["login"]).status().await;
            if matches!(status, Ok(s) if s.success())
                && let Ok(label) = probe_freebuff_cli_account_async().await
            {
                let _ = store.add_or_update_account(
                    &provider_owned,
                    None,
                    Some(label.as_str()),
                    StoredToken {
                        access_token: "freebuff".to_owned(),
                        refresh_token: None,
                        expires_at: None,
                        token_type: "Cli".to_owned(),
                        scope: Some("codebuff.com".to_owned()),
                        account_label: Some(label.clone()),
                        model: freebuff_configured_model(),
                    },
                );
            }
        });
        Ok(ConnectorOAuthStartResult {
            auth_url: String::new(),
            state: "freebuff-cli-login".to_owned(),
        })
    }

    async fn start_opencode_browser_auth(
        &self,
        provider: &ProviderKind,
    ) -> Result<ConnectorOAuthStartResult, HarnessError> {
        let store = self.credential_store()?;
        let already_connected = store.get(provider)?.is_some_and(|t| !t.is_expired());
        if !already_connected && let Ok(label) = probe_opencode_cli_account_async().await {
            store.add_or_update_account(
                provider,
                None,
                Some(label.as_str()),
                StoredToken {
                    access_token: "opencode".to_owned(),
                    refresh_token: None,
                    expires_at: None,
                    token_type: "Cli".to_owned(),
                    scope: Some("opencode".to_owned()),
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
                    "DarkHorse OpenCode Login",
                    "opencode",
                    "auth",
                    "login",
                ])
                .status()
                .await;
            #[cfg(not(windows))]
            let status = cli_command_async("opencode", &["auth", "login"])
                .status()
                .await;
            if matches!(status, Ok(s) if s.success())
                && let Ok(label) = probe_opencode_cli_account_async().await
            {
                let _ = store.add_or_update_account(
                    &provider_owned,
                    None,
                    Some(label.as_str()),
                    StoredToken {
                        access_token: "opencode".to_owned(),
                        refresh_token: None,
                        expires_at: None,
                        token_type: "Cli".to_owned(),
                        scope: Some("opencode".to_owned()),
                        account_label: Some(label.clone()),
                        model: None,
                    },
                );
            }
        });
        Ok(ConnectorOAuthStartResult {
            auth_url: String::new(),
            state: "opencode-cli-login".to_owned(),
        })
    }
}

fn is_cli_browser_provider(provider: &ProviderKind) -> bool {
    matches!(provider, ProviderKind::Anthropic)
        || matches!(&provider, ProviderKind::Custom(n) if n.trim().eq_ignore_ascii_case("github") || n.trim().eq_ignore_ascii_case("github-mcp") || n.trim().eq_ignore_ascii_case("claude") || n.trim().eq_ignore_ascii_case("anthropic") || n.trim().eq_ignore_ascii_case("freebuff") || n.trim().eq_ignore_ascii_case("opencode"))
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

fn verify_cli_connector(bin: &str) -> Result<String, HarnessError> {
    let lower = bin.trim().to_ascii_lowercase();
    if lower == "claude"
        || lower.ends_with("\\claude.exe")
        || lower.ends_with("\\claude.cmd")
        || lower.ends_with("/claude")
    {
        return probe_claude_cli_account();
    }
    if lower == "gh" || lower.ends_with("\\gh.exe") || lower.ends_with("/gh") {
        return probe_gh_cli_account();
    }
    if lower == "freebuff"
        || lower.ends_with("\\freebuff.exe")
        || lower.ends_with("\\freebuff.cmd")
        || lower.ends_with("/freebuff")
    {
        return probe_freebuff_cli_account();
    }
    if lower == "opencode"
        || lower.ends_with("\\opencode.exe")
        || lower.ends_with("\\opencode.cmd")
        || lower.ends_with("/opencode")
    {
        return probe_opencode_cli_account();
    }
    let output = cli_command_sync(bin, &["--version"])
        .output()
        .map_err(|err| {
            HarnessError::InvalidState(format!("CLI binary `{bin}` could not be executed: {err}"))
        })?;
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

const CLAUDE_STATUS_ARGS: &[&str] = &["auth", "status"];

fn probe_claude_cli_account() -> Result<String, HarnessError> {
    parse_claude_account(cli_command_sync("claude", CLAUDE_STATUS_ARGS).output())
}

async fn probe_claude_cli_account_async() -> Result<String, HarnessError> {
    let cmd = cli_command_async("claude", CLAUDE_STATUS_ARGS);
    parse_claude_account(bounded_output(cmd, CLI_PROBE_TIMEOUT).await)
}

fn parse_claude_account(
    output: std::io::Result<std::process::Output>,
) -> Result<String, HarnessError> {
    let output = output.map_err(|err| {
        HarnessError::InvalidState(format!(
            "Claude CLI (`claude`) not found or failed to run: {err}"
        ))
    })?;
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

const GH_STATUS_ARGS: &[&str] = &["auth", "status", "--hostname", "github.com"];

fn probe_gh_cli_account() -> Result<String, HarnessError> {
    parse_gh_account(cli_command_sync("gh", GH_STATUS_ARGS).output())
}

async fn probe_gh_cli_account_async() -> Result<String, HarnessError> {
    let cmd = cli_command_async("gh", GH_STATUS_ARGS);
    parse_gh_account(bounded_output(cmd, CLI_PROBE_TIMEOUT).await)
}

fn parse_gh_account(output: std::io::Result<std::process::Output>) -> Result<String, HarnessError> {
    let output = output.map_err(|err| {
        HarnessError::InvalidState(format!(
            "GitHub CLI (`gh`) not found or failed to run: {err}"
        ))
    })?;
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

fn read_claude_cli_oauth_token() -> Option<String> {
    let base = directories::BaseDirs::new()?;
    let path = base.home_dir().join(".claude").join(".credentials.json");
    let raw = fs::read_to_string(path).ok()?;
    let parsed: serde_json::Value = serde_json::from_str(&raw).ok()?;
    parsed
        .get("claudeAiOauth")
        .and_then(|v| v.get("accessToken"))
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn read_codex_cli_cached_models() -> Vec<String> {
    let Some(base) = directories::BaseDirs::new() else {
        return Vec::new();
    };
    let codex_dir = base.home_dir().join(".codex");
    let mut out = Vec::new();
    if let Ok(raw_cfg) = fs::read_to_string(codex_dir.join("config.toml")) {
        for line in raw_cfg.lines() {
            let trimmed = line.trim();
            if let Some(rest) = trimmed.strip_prefix("model") {
                let rest = rest.trim_start();
                if let Some(val) = rest.strip_prefix('=') {
                    let slug = val.trim().trim_matches('"').trim_matches('\'').trim();
                    if !slug.is_empty() && !is_opaque_model_digest(slug) {
                        out.push(slug.to_owned());
                    }
                }
            }
        }
    }
    if let Ok(raw_cache) = fs::read_to_string(codex_dir.join("models_cache.json")) {
        out.extend(parse_codex_models_cache_json(&raw_cache));
    }
    dedup_models(out)
}

fn parse_codex_models_cache_json(raw: &str) -> Vec<String> {
    let Ok(parsed) = serde_json::from_str::<serde_json::Value>(raw) else {
        return Vec::new();
    };
    let Some(models) = parsed.get("models").and_then(serde_json::Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in models {
        let visibility = entry
            .get("visibility")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("list");
        if visibility.eq_ignore_ascii_case("hide") {
            continue;
        }
        if let Some(slug) = entry
            .get("slug")
            .or_else(|| entry.get("id"))
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty() && !is_opaque_model_digest(s))
        {
            out.push(slug.to_owned());
        }
    }
    dedup_models(out)
}

fn freebuff_config_dir() -> Option<PathBuf> {
    let base = directories::BaseDirs::new()?;
    Some(base.home_dir().join(".config").join("manicode"))
}

fn freebuff_configured_model() -> Option<String> {
    let path = freebuff_config_dir()?.join("settings.json");
    let raw = fs::read_to_string(path).ok()?;
    let parsed: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let key = parsed
        .get("freebuffModelKey")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && !is_opaque_model_digest(s))?;
    if key.to_ascii_lowercase().starts_with("freebuff/") {
        Some(key.to_owned())
    } else {
        Some(format!("freebuff/{key}"))
    }
}

fn read_freebuff_token() -> Option<String> {
    let cred_path = freebuff_config_dir()?.join("credentials.json");
    #[cfg(any(windows, target_os = "macos"))]
    {
        let cred_path_str = cred_path.to_string_lossy().into_owned();
        let target = format!("freebuff-cli/{cred_path_str}");
        if let Ok(entry) = keyring::Entry::new_with_target(&target, "freebuff-cli", &cred_path_str)
        {
            if let Ok(secret) = entry.get_secret() {
                if let Some(tok) = decode_keyring_bytes(&secret) {
                    return Some(tok);
                }
            }
            if let Ok(pw) = entry.get_password() {
                let trimmed = pw.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_owned());
                }
            }
        }
    }
    let raw = fs::read_to_string(cred_path).ok()?;
    let parsed: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let containers = [Some(&parsed), parsed.get("default")];
    for container in containers.into_iter().flatten() {
        for key in ["authToken", "token", "accessToken"] {
            if let Some(val) = container
                .get(key)
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                return Some(val.to_owned());
            }
        }
    }
    None
}

#[cfg(any(windows, target_os = "macos"))]
fn decode_keyring_bytes(bytes: &[u8]) -> Option<String> {
    if bytes.is_empty() {
        return None;
    }
    if bytes.contains(&0) && bytes.len() >= 2 && bytes.len() % 2 == 0 {
        let utf16: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        let decoded = String::from_utf16_lossy(&utf16);
        let trimmed = decoded.trim_matches('\0').trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_owned());
        }
    }
    let decoded = String::from_utf8_lossy(bytes);
    let trimmed = decoded.trim_matches('\0').trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

fn probe_freebuff_cli_account() -> Result<String, HarnessError> {
    parse_freebuff_account(cli_command_sync("freebuff", &["--version"]).output())
}

async fn probe_freebuff_cli_account_async() -> Result<String, HarnessError> {
    let cmd = cli_command_async("freebuff", &["--version"]);
    parse_freebuff_account(bounded_output(cmd, CLI_PROBE_TIMEOUT).await)
}

fn parse_freebuff_account(
    version_output: std::io::Result<std::process::Output>,
) -> Result<String, HarnessError> {
    let version_output = version_output.map_err(|err| {
        HarnessError::InvalidState(format!(
            "Freebuff CLI (`freebuff`) not found or failed to run: {err}"
        ))
    })?;
    if !version_output.status.success() {
        return Err(HarnessError::InvalidState(
            "Freebuff CLI (`freebuff`) is not available on PATH".to_owned(),
        ));
    }
    let version = String::from_utf8_lossy(&version_output.stdout)
        .lines()
        .next()
        .unwrap_or("")
        .trim()
        .to_owned();
    let has_token = read_freebuff_token().is_some();
    if !has_token {
        return Err(HarnessError::InvalidState(
            "Freebuff CLI is not signed in; click Connect Browser to run `freebuff login`"
                .to_owned(),
        ));
    }
    let email_or_user = freebuff_config_dir()
        .map(|d| d.join("credentials.json"))
        .and_then(|p| fs::read_to_string(p).ok())
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
        .and_then(|v| {
            v.get("email")
                .or_else(|| v.get("name"))
                .or_else(|| v.get("user").and_then(|u| u.get("email")))
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        });
    Ok(match (email_or_user, version.is_empty()) {
        (Some(user), false) => format!("{user} (freebuff v{version})"),
        (Some(user), true) => format!("{user} (freebuff)"),
        (None, false) => format!("freebuff v{version}"),
        (None, true) => "freebuff CLI".to_owned(),
    })
}

fn offline_registry_enabled() -> bool {
    std::env::var("DARKHORSE_OFFLINE_REGISTRY")
        .is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
}

fn dedup_models(models: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for model in models {
        let trimmed = model.trim().to_owned();
        if !trimmed.is_empty() && seen.insert(trimmed.clone()) {
            out.push(trimmed);
        }
    }
    out
}

fn extract_model_ids(
    body: &serde_json::Value,
    array_keys: &[&str],
    id_keys: &[&str],
) -> Vec<String> {
    let mut models = Vec::new();
    for array_key in array_keys {
        if let Some(rows) = body.get(*array_key).and_then(serde_json::Value::as_array) {
            for row in rows {
                for id_key in id_keys {
                    if let Some(id) = row.get(*id_key).and_then(serde_json::Value::as_str) {
                        let trimmed = id.trim();
                        if !trimmed.is_empty() {
                            models.push(trimmed.to_owned());
                            break;
                        }
                    }
                }
            }
            if !models.is_empty() {
                return models;
            }
        }
    }
    models
}

fn is_openai_chat_model(id: &str) -> bool {
    let lowered = id.trim().to_ascii_lowercase();
    lowered.starts_with("gpt-")
        || lowered.starts_with("o1")
        || lowered.starts_with("o3")
        || lowered.starts_with("o4")
        || lowered.starts_with("chatgpt-")
        || lowered.starts_with("codex")
}

fn live_models_cache() -> &'static Mutex<BTreeMap<String, Vec<String>>> {
    static CACHE: OnceLock<Mutex<BTreeMap<String, Vec<String>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(BTreeMap::new()))
}

fn live_models_cache_key(
    provider: &ProviderKind,
    token: Option<&StoredToken>,
    endpoint: Option<&str>,
) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mix = |bytes: &[u8]| {
        for &b in bytes {
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        hash ^= 0xff;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    };
    if let Some(ep) = endpoint.map(str::trim).filter(|s| !s.is_empty()) {
        mix(ep.to_ascii_lowercase().as_bytes());
    }
    if let Some(tok) = token {
        mix(tok.token_type.trim().as_bytes());
        if let Some(label) = tok.account_label.as_deref() {
            mix(label.trim().as_bytes());
        }
        mix(tok.access_token.trim().as_bytes());
    }
    format!("{}:{hash:016x}", normalized_provider_name(provider))
}

fn cache_live_models(
    provider: &ProviderKind,
    token: Option<&StoredToken>,
    endpoint: Option<&str>,
    models: &[String],
) {
    if models.is_empty() {
        return;
    }
    let key = live_models_cache_key(provider, token, endpoint);
    if let Ok(mut guard) = live_models_cache().lock() {
        guard.insert(key, models.to_vec());
    }
}

fn cached_live_models(
    provider: &ProviderKind,
    token: Option<&StoredToken>,
    endpoint: Option<&str>,
) -> Vec<String> {
    let key = live_models_cache_key(provider, token, endpoint);
    live_models_cache()
        .lock()
        .ok()
        .and_then(|guard| guard.get(&key).cloned())
        .unwrap_or_default()
}

async fn fetch_json_with_timeout(request: reqwest::RequestBuilder) -> Option<serde_json::Value> {
    let resp = tokio::time::timeout(Duration::from_secs(6), request.send())
        .await
        .ok()?
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    tokio::time::timeout(Duration::from_secs(6), resp.json())
        .await
        .ok()?
        .ok()
}

fn compat_base_url(token: Option<&StoredToken>, status_model: Option<&str>) -> Option<String> {
    let _ = status_model;
    let token = token?;
    let (base, _) = compat_split(token);
    base
}

fn compat_split(token: &StoredToken) -> (Option<String>, Option<String>) {
    let label = token.account_label.clone();
    let label_is_url = label.as_deref().is_some_and(|v| {
        let t = v.trim();
        t.starts_with("http://") || t.starts_with("https://")
    });
    let access_is_url = {
        let t = token.access_token.trim();
        t.starts_with("http://") || t.starts_with("https://")
    };
    if label_is_url {
        let key = if token.access_token.trim().is_empty() || access_is_url {
            token.scope.clone().filter(|v| !v.trim().is_empty())
        } else {
            Some(token.access_token.trim().to_owned())
        };
        return (label, key);
    }
    if access_is_url {
        return (
            Some(token.access_token.trim().to_owned()),
            token
                .scope
                .clone()
                .filter(|v| !v.trim().is_empty() && !v.trim().starts_with("http")),
        );
    }
    if let Some(scope) = token.scope.as_deref().filter(|v| {
        let t = v.trim();
        t.starts_with("http://") || t.starts_with("https://")
    }) {
        let key = if token.access_token.trim().is_empty() {
            None
        } else {
            Some(token.access_token.trim().to_owned())
        };
        return (Some(scope.trim().to_owned()), key);
    }
    (None, None)
}

#[allow(clippy::too_many_lines)]
async fn fetch_provider_models_async(
    provider: &ProviderKind,
    token: Option<&StoredToken>,
    env_key: Option<&str>,
    status_model: Option<&str>,
) -> Vec<String> {
    if offline_registry_enabled() {
        return Vec::new();
    }
    match provider {
        ProviderKind::Custom(name) if name.trim().eq_ignore_ascii_case("freebuff") => {
            let mut combined = Vec::new();
            if let Some(freebuff_token) = read_freebuff_token()
                && let Ok(client) = reqwest::Client::builder()
                    .timeout(Duration::from_secs(6))
                    .build()
                && let Some(body) = fetch_json_with_timeout(
                    client
                        .get("https://www.codebuff.com/api/v1/freebuff/models")
                        .bearer_auth(freebuff_token),
                )
                .await
            {
                let raw = extract_model_ids(
                    &body,
                    &["rows", "models", "data"],
                    &["displayName", "name", "id", "key"],
                );
                combined.extend(
                    raw.into_iter()
                        .filter(|id| !is_opaque_model_digest(id))
                        .map(|id| {
                            if id.trim().to_ascii_lowercase().starts_with("freebuff/") {
                                id
                            } else {
                                format!("freebuff/{id}")
                            }
                        }),
                );
            }
            if combined.is_empty() {
                combined.extend(cached_live_models(provider, token, None));
            } else {
                cache_live_models(provider, token, None, &combined);
            }
            if let Some(existing) = status_model
                .map(str::trim)
                .filter(|m| !m.is_empty() && !is_opaque_model_digest(m))
            {
                if existing.to_ascii_lowercase().starts_with("freebuff/") {
                    combined.push(existing.to_owned());
                } else {
                    combined.push(format!("freebuff/{existing}"));
                }
            }
            if let Some(configured) = freebuff_configured_model() {
                combined.push(configured);
            }
            if combined.is_empty() {
                combined.extend(FREEBUFF_DEFAULT_MODELS.iter().map(|m| (*m).to_owned()));
            }
            dedup_models(combined)
        }
        ProviderKind::Custom(name) if name.trim().eq_ignore_ascii_case("opencode") => {
            let mut combined = Vec::new();
            let mut opencode_endpoint: Option<String> = None;
            if let Some(tok) = token
                && stored_account_auth_mode(&tok.token_type) == AuthMode::ApiKey
            {
                let base_url = compat_split(tok)
                    .0
                    .unwrap_or_else(|| OPENCODE_DEFAULT_API_BASE_URL.to_owned());
                let key = tok.access_token.trim().to_owned();
                let is_official_opencode = base_url
                    .trim()
                    .to_ascii_lowercase()
                    .starts_with("https://opencode.ai/");
                opencode_endpoint = Some(base_url.clone());
                let (go_live, zen_live) = if is_official_opencode {
                    tokio::join!(
                        fetch_openai_compat_models_async(OPENCODE_GO_API_BASE_URL, Some(&key)),
                        fetch_openai_compat_models_async(&base_url, Some(&key)),
                    )
                } else {
                    (
                        Vec::new(),
                        fetch_openai_compat_models_async(&base_url, Some(&key)).await,
                    )
                };
                combined.extend(
                    go_live
                        .into_iter()
                        .filter(|id| !is_opaque_model_digest(id))
                        .map(|id| {
                            let trimmed = id.trim();
                            if trimmed.to_ascii_lowercase().starts_with("opencode-go/") {
                                trimmed.to_owned()
                            } else {
                                format!("opencode-go/{trimmed}")
                            }
                        }),
                );
                combined.extend(
                    zen_live
                        .into_iter()
                        .filter(|id| !is_opaque_model_digest(id))
                        .map(|id| normalize_opencode_model_id(&id)),
                );
            }
            let cli_models = fetch_opencode_models_async().await;
            combined.extend(cli_models);
            if combined.is_empty() {
                combined.extend(cached_live_models(
                    provider,
                    token,
                    opencode_endpoint.as_deref(),
                ));
            } else {
                cache_live_models(provider, token, opencode_endpoint.as_deref(), &combined);
            }
            if combined.is_empty() {
                combined.extend(OPENCODE_DEFAULT_MODELS.iter().map(|m| (*m).to_owned()));
            }
            dedup_models(combined)
        }
        ProviderKind::Custom(name) if first_class_api_key_spec(name).is_some() => {
            let Some((_, default_base_url, default_models)) = first_class_api_key_spec(name) else {
                return Vec::new();
            };
            let base_url = token
                .and_then(|t| compat_split(t).0)
                .unwrap_or_else(|| default_base_url.to_owned());
            let key = token
                .map(|t| t.access_token.trim().to_owned())
                .filter(|v| !v.is_empty());
            let mut combined: Vec<String> =
                default_models.iter().map(|m| (*m).to_owned()).collect();
            let live = fetch_openai_compat_models_async(&base_url, key.as_deref()).await;
            combined.extend(live.into_iter().take(40));
            dedup_models(combined)
        }
        ProviderKind::Anthropic => {
            let api_key = token
                .filter(|t| {
                    t.token_type.trim().eq_ignore_ascii_case("apikey")
                        || t.token_type.trim().eq_ignore_ascii_case("api_key")
                        || t.token_type.trim().eq_ignore_ascii_case("api-key")
                })
                .map(|t| t.access_token.trim().to_owned())
                .filter(|v| !v.is_empty())
                .or_else(|| env_key.map(str::to_owned));
            let oauth_bearer = token
                .filter(|t| {
                    let tt = t.token_type.trim();
                    let val = t.access_token.trim();
                    tt.eq_ignore_ascii_case("bearer")
                        && !val.is_empty()
                        && !val.eq_ignore_ascii_case("cli")
                        && !val.eq_ignore_ascii_case("cli-authenticated")
                        && !val.starts_with("cli:")
                })
                .map(|t| t.access_token.trim().to_owned())
                .or_else(read_claude_cli_oauth_token);
            if let Ok(client) = reqwest::Client::builder()
                .timeout(Duration::from_secs(6))
                .build()
            {
                let body = if let Some(api_key) = api_key {
                    fetch_json_with_timeout(
                        client
                            .get("https://api.anthropic.com/v1/models")
                            .header("x-api-key", api_key)
                            .header("anthropic-version", "2023-06-01"),
                    )
                    .await
                } else if let Some(bearer) = oauth_bearer {
                    let first = fetch_json_with_timeout(
                        client
                            .get("https://api.anthropic.com/v1/models")
                            .bearer_auth(&bearer)
                            .header("anthropic-version", "2023-06-01")
                            .header("anthropic-beta", "oauth-2025-04-20"),
                    )
                    .await;
                    if first.is_some() {
                        first
                    } else if let Some(refreshed) = refresh_claude_cli_oauth_token(&client).await {
                        fetch_json_with_timeout(
                            client
                                .get("https://api.anthropic.com/v1/models")
                                .bearer_auth(refreshed)
                                .header("anthropic-version", "2023-06-01")
                                .header("anthropic-beta", "oauth-2025-04-20"),
                        )
                        .await
                    } else {
                        None
                    }
                } else {
                    None
                };
                if let Some(body) = body {
                    let models = dedup_models(extract_model_ids(
                        &body,
                        &["data", "models"],
                        &["id", "name"],
                    ));
                    if !models.is_empty() {
                        cache_live_models(
                            provider,
                            token,
                            Some("https://api.anthropic.com"),
                            &models,
                        );
                        return models;
                    }
                }
            }
            let cached = cached_live_models(provider, token, Some("https://api.anthropic.com"));
            let mut models = if cached.is_empty() {
                default_models_for_provider(&ProviderKind::Anthropic)
            } else {
                cached
            };
            if let Some(existing) = status_model
                .map(str::trim)
                .filter(|m| !m.is_empty() && !is_opaque_model_digest(m))
            {
                models.insert(0, existing.to_owned());
            }
            if let Some(existing) = token
                .and_then(|t| t.model.as_deref())
                .map(str::trim)
                .filter(|m| !m.is_empty() && !is_opaque_model_digest(m))
            {
                models.insert(0, existing.to_owned());
            }
            dedup_models(models)
        }
        ProviderKind::OpenAi => {
            let bearer = token
                .filter(|t| {
                    let tt = t.token_type.trim();
                    let val = t.access_token.trim();
                    !tt.eq_ignore_ascii_case("cli")
                        && !val.is_empty()
                        && !val.eq_ignore_ascii_case("cli")
                        && !val.eq_ignore_ascii_case("cli-authenticated")
                        && !val.starts_with("cli:")
                })
                .map(|t| t.access_token.trim().to_owned())
                .or_else(|| env_key.map(str::to_owned));
            if let Some(bearer) = bearer
                && let Ok(client) = reqwest::Client::builder()
                    .timeout(Duration::from_secs(3))
                    .build()
                && let Some(body) = fetch_json_with_timeout(
                    client
                        .get("https://api.openai.com/v1/models")
                        .bearer_auth(bearer),
                )
                .await
            {
                let mut live = read_codex_cli_cached_models();
                live.extend(
                    extract_model_ids(&body, &["data", "models"], &["id", "name"])
                        .into_iter()
                        .filter(|id| is_openai_chat_model(id)),
                );
                let live = dedup_models(live);
                if !live.is_empty() {
                    return live;
                }
            }
            let mut fallback = default_models_for_provider(&ProviderKind::OpenAi);
            if let Some(existing) = status_model
                .map(str::trim)
                .filter(|m| !m.is_empty() && !is_opaque_model_digest(m))
            {
                fallback.insert(0, existing.to_owned());
            }
            if let Some(existing) = token
                .and_then(|t| t.model.as_deref())
                .map(str::trim)
                .filter(|m| !m.is_empty() && !is_opaque_model_digest(m))
            {
                fallback.insert(0, existing.to_owned());
            }
            dedup_models(fallback)
        }
        ProviderKind::OpenAiCompatible => {
            let Some(base_url) = token.and_then(|t| compat_base_url(Some(t), status_model)) else {
                return Vec::new();
            };
            let key = token.and_then(|t| compat_split(t).1);
            let live = fetch_openai_compat_models_async(&base_url, key.as_deref()).await;
            if !live.is_empty() {
                cache_live_models(provider, token, Some(&base_url), &live);
                return dedup_models(live);
            }
            let mut fallback = cached_live_models(provider, token, Some(&base_url));
            if let Some(existing) = status_model
                .map(str::trim)
                .filter(|m| !m.is_empty() && !is_opaque_model_digest(m))
            {
                fallback.insert(0, existing.to_owned());
            }
            if let Some(existing) = token
                .and_then(|t| t.model.as_deref())
                .map(str::trim)
                .filter(|m| !m.is_empty() && !is_opaque_model_digest(m))
            {
                fallback.insert(0, existing.to_owned());
            }
            dedup_models(fallback)
        }
        _ => Vec::new(),
    }
}

async fn fetch_openai_compat_models_async(base_url: &str, api_key: Option<&str>) -> Vec<String> {
    let url = format!("{}/models", base_url.trim().trim_end_matches('/'));
    let Ok(client) = reqwest::Client::builder()
        .timeout(Duration::from_secs(3))
        .build()
    else {
        return Vec::new();
    };
    let mut request = client.get(url);
    if let Some(key) = api_key.filter(|v| !v.trim().is_empty()) {
        request = request.bearer_auth(key);
    }
    let Some(body) = fetch_json_with_timeout(request).await else {
        return Vec::new();
    };
    dedup_models(extract_model_ids(
        &body,
        &["data", "models"],
        &["id", "name"],
    ))
}

fn is_opaque_model_digest(id: &str) -> bool {
    let trimmed = id.trim();
    if trimmed.is_empty() {
        return true;
    }
    if trimmed.chars().all(|c| c.is_ascii_digit()) {
        return true;
    }
    if let Some(rest) = trimmed
        .strip_prefix("m-")
        .or_else(|| trimmed.strip_prefix("M-"))
    {
        return rest.len() >= 6 && rest.chars().all(|c| c.is_ascii_hexdigit());
    }
    false
}

fn probe_opencode_cli_account() -> Result<String, HarnessError> {
    parse_opencode_account(cli_command_sync("opencode", &["--version"]).output())
}

async fn probe_opencode_cli_account_async() -> Result<String, HarnessError> {
    let cmd = cli_command_async("opencode", &["--version"]);
    parse_opencode_account(bounded_output(cmd, CLI_PROBE_TIMEOUT).await)
}

fn parse_opencode_account(
    output: std::io::Result<std::process::Output>,
) -> Result<String, HarnessError> {
    let output = output.map_err(|err| {
        HarnessError::InvalidState(format!(
            "OpenCode CLI (`opencode`) not found or failed to run: {err}"
        ))
    })?;
    if !output.status.success() {
        return Err(HarnessError::InvalidState(
            "OpenCode CLI (`opencode`) is not available on PATH".to_owned(),
        ));
    }
    let version = String::from_utf8_lossy(&output.stdout)
        .lines()
        .next()
        .unwrap_or("")
        .trim()
        .to_owned();
    Ok(if version.is_empty() {
        "opencode CLI".to_owned()
    } else {
        format!("opencode v{version}")
    })
}

fn cli_probe_semaphore() -> &'static tokio::sync::Semaphore {
    static SEM: OnceLock<tokio::sync::Semaphore> = OnceLock::new();
    SEM.get_or_init(|| tokio::sync::Semaphore::new(2))
}

type OpenCodeModelsCache = Mutex<Option<(Instant, Vec<String>)>>;

fn opencode_models_cache() -> &'static OpenCodeModelsCache {
    static CACHE: OnceLock<OpenCodeModelsCache> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

async fn fetch_opencode_models_async() -> Vec<String> {
    let now = Instant::now();
    if let Ok(guard) = opencode_models_cache().lock()
        && let Some((ts, cached)) = guard.as_ref()
        && now.saturating_duration_since(*ts) < Duration::from_secs(300)
    {
        return cached.clone();
    }
    let _permit = cli_probe_semaphore().acquire().await.ok();
    let mut cmd = cli_command_async("opencode", &["models"]);
    cmd.kill_on_drop(true);
    let Ok(Ok(output)) = tokio::time::timeout(Duration::from_secs(10), cmd.output()).await else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let raw: Vec<String> = stdout
        .lines()
        .map(str::trim)
        .filter(|line| {
            !line.is_empty()
                && !line.contains(' ')
                && (line.starts_with("opencode/") || line.starts_with("opencode-go/"))
        })
        .map(str::to_owned)
        .collect();
    let models = dedup_models(raw);
    if !models.is_empty()
        && let Ok(mut guard) = opencode_models_cache().lock()
    {
        *guard = Some((Instant::now(), models.clone()));
    }
    models
}

fn cli_package_spec(provider: &ProviderKind) -> Option<(&'static str, &'static str)> {
    match provider {
        ProviderKind::Anthropic => Some(("@anthropic-ai/claude-code", "claude")),
        ProviderKind::OpenAi => Some(("@openai/codex", "codex")),
        ProviderKind::Custom(name) if name.trim().eq_ignore_ascii_case("freebuff") => {
            Some(("freebuff", "freebuff"))
        }
        ProviderKind::Custom(name) if name.trim().eq_ignore_ascii_case("opencode") => {
            Some(("opencode-ai", "opencode"))
        }
        _ => None,
    }
}

type InstalledCliVersionCache = Mutex<BTreeMap<String, (Instant, Option<String>)>>;

fn installed_cli_version_cache() -> &'static InstalledCliVersionCache {
    static CACHE: OnceLock<InstalledCliVersionCache> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(BTreeMap::new()))
}

fn npm_version_cache() -> &'static Mutex<BTreeMap<String, (Instant, String)>> {
    static CACHE: OnceLock<Mutex<BTreeMap<String, (Instant, String)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(BTreeMap::new()))
}

fn invalidate_npm_version_cache(package_name: &str) {
    if let Ok(mut guard) = npm_version_cache().lock() {
        guard.remove(package_name);
    }
    if let Ok(mut guard) = installed_cli_version_cache().lock() {
        guard.clear();
    }
}

fn extract_semver(raw: &str) -> Option<String> {
    for token in raw.split(|c: char| c.is_whitespace() || c == '(' || c == ')' || c == ',') {
        let candidate = token.trim().trim_start_matches('v');
        let mut parts = candidate.split('.');
        let (Some(a), Some(b), Some(c)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let c_num = c.split(['-', '+']).next().unwrap_or("");
        if !a.is_empty()
            && !b.is_empty()
            && !c_num.is_empty()
            && a.chars().all(|ch| ch.is_ascii_digit())
            && b.chars().all(|ch| ch.is_ascii_digit())
            && c_num.chars().all(|ch| ch.is_ascii_digit())
        {
            return Some(candidate.to_owned());
        }
    }
    None
}

async fn probe_installed_cli_version(binary: &str) -> Option<String> {
    let now = Instant::now();
    if let Ok(guard) = installed_cli_version_cache().lock()
        && let Some((ts, cached)) = guard.get(binary)
        && now.saturating_duration_since(*ts) < Duration::from_secs(600)
    {
        return cached.clone();
    }
    let _permit = cli_probe_semaphore().acquire().await.ok();
    let mut cmd = cli_command_async(binary, &["--version"]);
    cmd.kill_on_drop(true);
    let version = match tokio::time::timeout(Duration::from_secs(8), cmd.output()).await {
        Ok(Ok(output)) if output.status.success() => {
            let combined = format!(
                "{}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            extract_semver(&combined)
        }
        _ => None,
    };
    if let Ok(mut guard) = installed_cli_version_cache().lock() {
        guard.insert(binary.to_owned(), (Instant::now(), version.clone()));
    }
    version
}

async fn fetch_npm_latest_version(package_name: &str) -> Option<String> {
    if offline_registry_enabled() {
        return None;
    }
    let now = Instant::now();
    if let Ok(guard) = npm_version_cache().lock()
        && let Some((ts, version)) = guard.get(package_name)
        && now.saturating_duration_since(*ts) < Duration::from_secs(600)
    {
        return Some(version.clone());
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(3))
        .build()
        .ok()?;
    let url = format!("https://registry.npmjs.org/{package_name}/latest");
    let body = fetch_json_with_timeout(client.get(url)).await?;
    let version = body
        .get("version")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_owned)?;
    if let Ok(mut guard) = npm_version_cache().lock() {
        guard.insert(package_name.to_owned(), (now, version.clone()));
    }
    Some(version)
}

async fn probe_cli_package_status_async(
    provider: &ProviderKind,
) -> Option<ConnectorCliPackageStatus> {
    let (package_name, binary) = cli_package_spec(provider)?;
    let (installed_version, latest_version) = tokio::join!(
        probe_installed_cli_version(binary),
        fetch_npm_latest_version(package_name)
    );
    let update_available = match (&installed_version, &latest_version) {
        (Some(inst), Some(latest)) => inst != latest,
        _ => false,
    };
    Some(ConnectorCliPackageStatus {
        package_name: package_name.to_owned(),
        binary: binary.to_owned(),
        installed_version,
        latest_version,
        update_available,
    })
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn freebucks_to_hours(fb: f64) -> u32 {
    ((fb.max(0.0) / 5.0) + 1e-9).floor() as u32
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn freebucks_to_hm(fb: f64) -> String {
    let total_mins = ((fb.max(0.0) / 5.0) * 60.0).floor() as u32;
    format!("{}:{:02}", total_mins / 60, total_mins % 60)
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::too_many_lines
)]
async fn fetch_freebuff_usage_async() -> Option<ConnectorUsageSummary> {
    if offline_registry_enabled() {
        return None;
    }
    let token = read_freebuff_token()?;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(3))
        .build()
        .ok()?;
    let resp = client
        .get("https://www.codebuff.com/api/v1/freebuff/session")
        .bearer_auth(token)
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body: serde_json::Value = resp.json().await.ok()?;
    let fb = body.get("freebucks")?;
    let daily = fb.get("daily");
    let now = chrono::Utc::now();
    let open_hours = daily
        .and_then(|d| d.get("openHours"))
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default();

    let mut unused_fb = 0.0_f64;
    let mut first_active_mins: Option<u32> = None;
    for entry in &open_hours {
        let amount = entry
            .get("amount")
            .and_then(serde_json::Value::as_f64)
            .unwrap_or(0.0);
        let mins_left = entry
            .get("endsAt")
            .and_then(serde_json::Value::as_str)
            .and_then(|iso| chrono::DateTime::parse_from_rfc3339(iso).ok())
            .map_or(0.0, |dt| {
                let secs = (dt.with_timezone(&chrono::Utc) - now).num_seconds();
                (secs.max(0) as f64) / 60.0
            });
        unused_fb += amount * mins_left / 60.0;
        if first_active_mins.is_none() {
            first_active_mins = Some(mins_left.round().max(0.0) as u32);
        }
    }

    let daily_remaining = daily
        .and_then(|d| d.get("remaining"))
        .and_then(serde_json::Value::as_f64)
        .unwrap_or(0.0);
    let daily_limit = daily
        .and_then(|d| d.get("limit"))
        .and_then(serde_json::Value::as_f64)
        .map(freebucks_to_hours);
    let daily_left_label = Some(freebucks_to_hm(daily_remaining + unused_fb));
    let daily_reset_at = daily
        .and_then(|d| d.get("resetAt"))
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);

    let monthly = fb.get("wallet").and_then(|w| w.get("monthlyUsage"));
    let monthly_left_hours = monthly
        .and_then(|m| m.get("remaining"))
        .and_then(serde_json::Value::as_f64)
        .map(freebucks_to_hours);
    let monthly_limit_hours = monthly
        .and_then(|m| m.get("limit"))
        .and_then(serde_json::Value::as_f64)
        .map(freebucks_to_hours);

    let plan_status = body
        .get("subscription")
        .and_then(|s| s.get("status"))
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);

    let active_sessions = u32::try_from(open_hours.len()).ok();
    let mut parts = Vec::new();
    if let (Some(left), Some(limit)) = (&daily_left_label, daily_limit) {
        parts.push(format!("{left} / {limit} hrs left today"));
    }
    if let (Some(ml), Some(mlim)) = (monthly_left_hours, monthly_limit_hours) {
        parts.push(format!("{ml} / {mlim} hrs/mo"));
    }
    if let Some(active) = active_sessions
        && active > 0
    {
        if let Some(mins) = first_active_mins {
            parts.push(format!("{active} active ({mins}m left)"));
        } else {
            parts.push(format!("{active} active"));
        }
    }

    Some(ConnectorUsageSummary {
        daily_left_label,
        daily_limit_hours: daily_limit,
        daily_reset_at,
        monthly_left_hours,
        monthly_limit_hours,
        active_sessions,
        active_mins_left: first_active_mins,
        plan_status,
        summary_text: if parts.is_empty() {
            None
        } else {
            Some(parts.join(" · "))
        },
    })
}

async fn fetch_github_usage_async() -> Option<ConnectorUsageSummary> {
    let mut cmd = cli_command_async("gh", &["api", "rate_limit"]);
    cmd.kill_on_drop(true);
    let output = tokio::time::timeout(Duration::from_secs(3), cmd.output())
        .await
        .ok()?
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let body: serde_json::Value = serde_json::from_slice(&output.stdout).ok()?;
    let core = body.pointer("/resources/core")?;
    let remaining = core.get("remaining").and_then(serde_json::Value::as_u64)?;
    let limit = core.get("limit").and_then(serde_json::Value::as_u64)?;
    let reset_epoch = core.get("reset").and_then(serde_json::Value::as_i64);
    let daily_reset_at = reset_epoch
        .and_then(|secs| chrono::DateTime::from_timestamp(secs, 0))
        .map(|dt| dt.to_rfc3339());

    let graphql_part = body.pointer("/resources/graphql").and_then(|g| {
        let g_rem = g.get("remaining").and_then(serde_json::Value::as_u64)?;
        let g_lim = g.get("limit").and_then(serde_json::Value::as_u64)?;
        Some(format!("GraphQL: {g_rem}/{g_lim}"))
    });

    let mut summary_parts = vec![format!("Core API: {remaining}/{limit} left")];
    if let Some(gp) = graphql_part {
        summary_parts.push(gp);
    }

    Some(ConnectorUsageSummary {
        daily_left_label: Some(format!("{remaining} / {limit} API calls")),
        daily_limit_hours: None,
        daily_reset_at,
        monthly_left_hours: None,
        monthly_limit_hours: None,
        active_sessions: None,
        active_mins_left: None,
        plan_status: Some("GitHub API".to_owned()),
        summary_text: Some(summary_parts.join(" · ")),
    })
}

const CLAUDE_OAUTH_CLIENT_ID: &str = "9d1c250a-e61b-44d9-88ed-5944d1962f5e";
const CLAUDE_USAGE_CACHE_TTL: Duration = Duration::from_secs(60);

fn claude_usage_cache() -> &'static Mutex<Option<(Instant, ConnectorUsageSummary)>> {
    static CACHE: OnceLock<Mutex<Option<(Instant, ConnectorUsageSummary)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

fn invalidate_anthropic_usage_cache() {
    if let Ok(mut guard) = claude_usage_cache().lock() {
        *guard = None;
    }
}

fn claude_credentials_path() -> Option<PathBuf> {
    directories::BaseDirs::new()
        .map(|base| base.home_dir().join(".claude").join(".credentials.json"))
}

fn claude_account_snapshot_path(account_id: &str) -> Option<PathBuf> {
    let base = directories::BaseDirs::new()?;
    let safe_id: String = account_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if safe_id.is_empty() {
        return None;
    }
    Some(
        base.home_dir()
            .join(".darkhorse")
            .join("claude-accounts")
            .join(format!("{safe_id}.credentials.json")),
    )
}

fn snapshot_claude_credentials(account_id: &str) {
    let (Some(src), Some(dst)) = (
        claude_credentials_path(),
        claude_account_snapshot_path(account_id),
    ) else {
        return;
    };
    if !src.exists() {
        return;
    }
    if let Some(parent) = dst.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::copy(src, dst);
}

fn restore_claude_credentials(account_id: &str) {
    let (Some(src), Some(dst)) = (
        claude_account_snapshot_path(account_id),
        claude_credentials_path(),
    ) else {
        return;
    };
    if !src.exists() {
        return;
    }
    if let Some(parent) = dst.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::copy(src, dst);
}

async fn refresh_claude_cli_oauth_token(client: &reqwest::Client) -> Option<String> {
    let path = claude_credentials_path()?;
    let raw = fs::read_to_string(&path).ok()?;
    let mut parsed: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let refresh_token = parsed
        .pointer("/claudeAiOauth/refreshToken")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())?
        .to_owned();

    let payload = serde_json::json!({
        "grant_type": "refresh_token",
        "refresh_token": refresh_token,
        "client_id": CLAUDE_OAUTH_CLIENT_ID,
    });

    let resp = client
        .post("https://platform.claude.com/v1/oauth/token")
        .header("accept", "application/json")
        .header("user-agent", "claude-code/2.1.146")
        .json(&payload)
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body: serde_json::Value = resp.json().await.ok()?;
    let new_access = body
        .get("access_token")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())?
        .to_owned();
    let new_refresh = body
        .get("refresh_token")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let expires_in_secs = body
        .get("expires_in")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(28_800);
    let new_expires_ms = chrono::Utc::now()
        .timestamp_millis()
        .saturating_add(i64::try_from(expires_in_secs.saturating_mul(1000)).unwrap_or(28_800_000));

    if let Some(oauth_obj) = parsed
        .get_mut("claudeAiOauth")
        .and_then(serde_json::Value::as_object_mut)
    {
        oauth_obj.insert(
            "accessToken".to_owned(),
            serde_json::Value::String(new_access.clone()),
        );
        oauth_obj.insert(
            "expiresAt".to_owned(),
            serde_json::Value::from(new_expires_ms),
        );
        if let Some(rt) = new_refresh {
            oauth_obj.insert("refreshToken".to_owned(), serde_json::Value::String(rt));
        }
        if let Ok(serialized) = serde_json::to_string(&parsed) {
            let _ = fs::write(&path, serialized);
        }
    }
    Some(new_access)
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::too_many_lines
)]
async fn fetch_anthropic_usage_async() -> Option<ConnectorUsageSummary> {
    if let Ok(guard) = claude_usage_cache().lock()
        && let Some((ts, cached)) = guard.as_ref()
        && ts.elapsed() < CLAUDE_USAGE_CACHE_TTL
    {
        return Some(cached.clone());
    }

    let (sub_type, expires_at_ms) = claude_credentials_path()
        .and_then(|path| fs::read_to_string(path).ok())
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
        .map_or((None, None), |parsed| {
            let sub = parsed
                .pointer("/claudeAiOauth/subscriptionType")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            let exp = parsed
                .pointer("/claudeAiOauth/expiresAt")
                .and_then(serde_json::Value::as_i64);
            (sub, exp)
        });

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(4))
        .build()
        .ok();

    let mut token = read_claude_cli_oauth_token();
    let now_ms = chrono::Utc::now().timestamp_millis();
    let is_expired = expires_at_ms.is_some_and(|exp| exp <= now_ms.saturating_add(60_000));
    if is_expired
        && let Some(ref c) = client
        && let Some(refreshed) = refresh_claude_cli_oauth_token(c).await
    {
        token = Some(refreshed);
    }

    if let (Some(c), Some(tok)) = (client.as_ref(), token) {
        let mut resp = c
            .get("https://api.anthropic.com/api/oauth/usage")
            .bearer_auth(&tok)
            .header("anthropic-beta", "oauth-2025-04-20")
            .header("accept", "application/json")
            .header("user-agent", "claude-code/2.1.146")
            .send()
            .await
            .ok();

        if resp.as_ref().is_some_and(|r| r.status().as_u16() == 401)
            && let Some(refreshed) = refresh_claude_cli_oauth_token(c).await
        {
            resp = c
                .get("https://api.anthropic.com/api/oauth/usage")
                .bearer_auth(&refreshed)
                .header("anthropic-beta", "oauth-2025-04-20")
                .header("accept", "application/json")
                .header("user-agent", "claude-code/2.1.146")
                .send()
                .await
                .ok();
        }

        if let Some(r) = resp
            && r.status().is_success()
            && let Ok(body) = r.json::<serde_json::Value>().await
        {
            let five_h_used = body
                .pointer("/five_hour/utilization")
                .and_then(serde_json::Value::as_f64)
                .map(|v| v.clamp(0.0, 100.0).round() as u32);
            let five_h_reset = body
                .pointer("/five_hour/resets_at")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned);
            let seven_d_used = body
                .pointer("/seven_day/utilization")
                .and_then(serde_json::Value::as_f64)
                .map(|v| v.clamp(0.0, 100.0).round() as u32);

            let mut parts = Vec::new();
            if let Some(used) = five_h_used {
                parts.push(format!(
                    "5h window: {}% left ({used}% used)",
                    100u32.saturating_sub(used)
                ));
            }
            if let Some(used) = seven_d_used {
                parts.push(format!(
                    "7d window: {}% left ({used}% used)",
                    100u32.saturating_sub(used)
                ));
            }

            if !parts.is_empty() {
                let summary = ConnectorUsageSummary {
                    daily_left_label: five_h_used
                        .map(|u| format!("{}% / 100% left (5h)", 100u32.saturating_sub(u))),
                    daily_limit_hours: None,
                    daily_reset_at: five_h_reset,
                    monthly_left_hours: seven_d_used.map(|u| 100u32.saturating_sub(u)),
                    monthly_limit_hours: seven_d_used.map(|_| 100u32),
                    active_sessions: None,
                    active_mins_left: None,
                    plan_status: sub_type.or_else(|| Some("Claude OAuth".to_owned())),
                    summary_text: Some(parts.join(" · ")),
                };
                if let Ok(mut guard) = claude_usage_cache().lock() {
                    *guard = Some((Instant::now(), summary.clone()));
                }
                return Some(summary);
            }
        }
    }

    Some(ConnectorUsageSummary {
        daily_left_label: None,
        daily_limit_hours: None,
        daily_reset_at: None,
        monthly_left_hours: None,
        monthly_limit_hours: None,
        active_sessions: None,
        active_mins_left: None,
        plan_status: sub_type.clone().or_else(|| Some("Claude".to_owned())),
        summary_text: Some(match sub_type {
            Some(plan) => format!("Plan: {plan} · live token usage tracked per turn"),
            None => "Connected · live token usage tracked per turn".to_owned(),
        }),
    })
}

fn fetch_openai_usage(token: Option<&StoredToken>) -> ConnectorUsageSummary {
    let codex_plan = directories::BaseDirs::new().and_then(|base| {
        let raw = fs::read_to_string(base.home_dir().join(".codex").join("auth.json")).ok()?;
        let parsed: serde_json::Value = serde_json::from_str(&raw).ok()?;
        if let Some(plan) = parsed
            .get("plan_type")
            .or_else(|| parsed.pointer("/tokens/plan_type"))
            .and_then(serde_json::Value::as_str)
        {
            return Some(plan.to_owned());
        }
        let id_tok = parsed
            .pointer("/tokens/id_token")
            .and_then(serde_json::Value::as_str)?;
        let payload_b64 = id_tok.split('.').nth(1)?;
        let decoded = decode_base64url(payload_b64)?;
        let claims: serde_json::Value = serde_json::from_slice(&decoded).ok()?;
        claims
            .pointer("/https:~1~1api.openai.com~1auth/chatgpt_plan_type")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
    });

    let plan_label = match codex_plan
        .as_deref()
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("free") => "Free plan".to_owned(),
        Some("plus") => "Plus plan".to_owned(),
        Some("pro") => "Pro plan".to_owned(),
        Some("team") => "Team plan".to_owned(),
        Some("enterprise") => "Enterprise plan".to_owned(),
        Some(other) => format!("{other} plan"),
        None => {
            if token.is_some_and(|t| t.token_type.eq_ignore_ascii_case("apikey")) {
                "Free / API tier".to_owned()
            } else {
                "Free plan".to_owned()
            }
        }
    };

    ConnectorUsageSummary {
        daily_left_label: None,
        daily_limit_hours: None,
        daily_reset_at: None,
        monthly_left_hours: None,
        monthly_limit_hours: None,
        active_sessions: None,
        active_mins_left: None,
        plan_status: Some(plan_label.clone()),
        summary_text: Some(format!(
            "{plan_label} · usage limits apply per OpenAI tier; session tokens tracked below"
        )),
    }
}

fn decode_base64url(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buf: u32 = 0;
    let mut bits: u8 = 0;
    for b in input.bytes() {
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'-' => 62,
            b'_' => 63,
            b'=' => break,
            _ => return None,
        };
        buf = (buf << 6) | u32::from(val);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    Some(out)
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

#[derive(Debug, PartialEq, Eq)]
enum LoopbackCallback {
    /// Not the OAuth callback (favicon, probe, stray client): answer 404 and keep waiting.
    Ignore,
    /// Callback whose state does not match this flow: answer 400 and keep waiting.
    StateMismatch,
    Failed(String),
    Code(String),
}

fn parse_loopback_callback(
    request_line: &str,
    callback_path: &str,
    expected_state: &str,
) -> LoopbackCallback {
    let Some(target) = request_line.split_whitespace().nth(1) else {
        return LoopbackCallback::Ignore;
    };
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if path != callback_path {
        return LoopbackCallback::Ignore;
    }

    let mut code = None;
    let mut state = None;
    let mut error = None;
    for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
        match key.as_ref() {
            "code" => code = Some(value.into_owned()),
            "state" => state = Some(value.into_owned()),
            "error" => error = Some(value.into_owned()),
            _ => {}
        }
    }

    if state.as_deref() != Some(expected_state) {
        return LoopbackCallback::StateMismatch;
    }
    if let Some(err) = error {
        return LoopbackCallback::Failed(format!("oauth provider returned error `{err}`"));
    }
    code.filter(|c| !c.is_empty()).map_or_else(
        || LoopbackCallback::Failed("missing `code` parameter".to_owned()),
        LoopbackCallback::Code,
    )
}

async fn write_loopback_response(stream: &mut tokio::net::TcpStream, status: &str, body: &str) {
    let resp = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(resp.as_bytes()).await;
    let _ = stream.flush().await;
}

async fn await_loopback_code(
    listener: TcpListener,
    port: u16,
    callback_path: &str,
    expected_state: &str,
    timeout: Duration,
) -> Result<String, String> {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        let (mut stream, _) = tokio::time::timeout_at(deadline, listener.accept())
            .await
            .map_err(|_| "oauth loopback callback timed out".to_owned())?
            .map_err(|err| err.to_string())?;

        let read_deadline = deadline.min(tokio::time::Instant::now() + Duration::from_secs(10));
        let mut request_line = String::new();
        let read = tokio::time::timeout_at(read_deadline, async {
            let mut reader = BufReader::new(&mut stream);
            reader.read_line(&mut request_line).await
        })
        .await;
        if !matches!(read, Ok(Ok(n)) if n > 0) {
            continue;
        }

        match parse_loopback_callback(&request_line, callback_path, expected_state) {
            LoopbackCallback::Ignore => {
                write_loopback_response(&mut stream, "404 Not Found", "").await;
            }
            LoopbackCallback::StateMismatch => {
                write_loopback_response(
                    &mut stream,
                    "400 Bad Request",
                    "<html><body>State mismatch.</body></html>",
                )
                .await;
                warn!(
                    port,
                    "ignoring oauth loopback callback with mismatched state"
                );
            }
            LoopbackCallback::Failed(reason) => {
                write_loopback_response(
                    &mut stream,
                    "400 Bad Request",
                    "<html><body>DarkHorse authentication failed. You may close this window.</body></html>",
                )
                .await;
                return Err(reason);
            }
            LoopbackCallback::Code(code) => {
                write_loopback_response(
                    &mut stream,
                    "200 OK",
                    "<html><body>DarkHorse authentication complete. You may close this window.</body></html>",
                )
                .await;
                return Ok(code);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use agent_protocol::ProviderKind;

    use super::default_oauth_for;

    #[cfg(unix)]
    #[tokio::test]
    async fn cli_probe_output_is_bounded() {
        use super::{bounded_output, cli_command_async};
        use std::time::Duration;

        let slow = cli_command_async("sleep", &["30"]);
        let result = bounded_output(slow, Duration::from_millis(100)).await;
        assert!(matches!(result, Err(err) if err.kind() == std::io::ErrorKind::TimedOut));
    }

    #[test]
    fn loopback_callback_decodes_params_and_ignores_other_paths() {
        use super::{LoopbackCallback, parse_loopback_callback};
        assert_eq!(
            parse_loopback_callback(
                "GET /callback?code=a%2Fb%3D%3D&state=s%2B1 HTTP/1.1",
                "/callback",
                "s+1"
            ),
            LoopbackCallback::Code("a/b==".to_owned())
        );
        assert_eq!(
            parse_loopback_callback("GET /favicon.ico HTTP/1.1", "/callback", "s"),
            LoopbackCallback::Ignore
        );
        assert_eq!(
            parse_loopback_callback(
                "GET /callback?code=x&state=other HTTP/1.1",
                "/callback",
                "s"
            ),
            LoopbackCallback::StateMismatch
        );
        assert!(matches!(
            parse_loopback_callback(
                "GET /callback?error=access_denied&state=s HTTP/1.1",
                "/callback",
                "s"
            ),
            LoopbackCallback::Failed(_)
        ));
    }

    #[tokio::test]
    async fn loopback_waits_past_stray_connections() -> Result<(), Box<dyn std::error::Error>> {
        use tokio::io::AsyncWriteExt as _;

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?;
        let waiter = tokio::spawn(super::await_loopback_code(
            listener,
            addr.port(),
            "/callback",
            "st",
            std::time::Duration::from_secs(10),
        ));

        for request in [
            "",
            "GET /favicon.ico HTTP/1.1\r\n\r\n",
            "GET /callback?code=evil&state=wrong HTTP/1.1\r\n\r\n",
            "GET /callback?code=c%2F1&state=st HTTP/1.1\r\n\r\n",
        ] {
            let mut client = tokio::net::TcpStream::connect(addr).await?;
            client.write_all(request.as_bytes()).await?;
            client.shutdown().await?;
        }

        let code = tokio::time::timeout(std::time::Duration::from_secs(10), waiter).await??;
        assert_eq!(code, Ok("c/1".to_owned()));
        Ok(())
    }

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

    #[test]
    fn first_class_api_key_providers_have_base_urls_and_models() {
        use super::{default_api_base_url_for, first_class_api_key_spec};

        let cases = [
            ("deepseek", "https://api.deepseek.com/v1", "deepseek-chat"),
            (
                "meta",
                "https://api.llama.com/compat/v1",
                "Llama-4-Maverick-17B-128E-Instruct-FP8",
            ),
            (
                "gemini",
                "https://generativelanguage.googleapis.com/v1beta/openai",
                "gemini-3.5-flash-lite",
            ),
            ("xai", "https://api.x.ai/v1", "grok-4.7"),
            (
                "openrouter",
                "https://openrouter.ai/api/v1",
                "openrouter/auto",
            ),
            (
                "groq",
                "https://api.groq.com/openai/v1",
                "groq/llama-3.3-70b-versatile",
            ),
        ];

        for (name, expected_url, expected_model) in cases {
            let spec = first_class_api_key_spec(name);
            assert!(spec.is_some(), "missing spec for {name}");
            if let Some((_, url, models)) = spec {
                assert_eq!(url, expected_url);
                assert!(models.contains(&expected_model));
            }
            assert_eq!(
                default_api_base_url_for(&ProviderKind::Custom(name.to_owned())),
                Some(expected_url)
            );
        }
        assert_eq!(
            default_api_base_url_for(&ProviderKind::Custom("opencode".to_owned())),
            Some("https://opencode.ai/zen/v1")
        );
    }

    #[test]
    fn opencode_models_normalize_and_have_defaults() {
        use super::{default_models_for_provider, normalize_opencode_model_id};

        assert_eq!(
            normalize_opencode_model_id("big-pickle"),
            "opencode/big-pickle"
        );
        assert_eq!(
            normalize_opencode_model_id("opencode/claude-sonnet-4-5"),
            "opencode/claude-sonnet-4-5"
        );
        assert_eq!(
            normalize_opencode_model_id("opencode-go/gpt-5.1-codex"),
            "opencode-go/gpt-5.1-codex"
        );
        let defaults = default_models_for_provider(&ProviderKind::Custom("opencode".to_owned()));
        assert_ne!(defaults, Vec::<String>::new());
        assert!(defaults.iter().all(|m| m.starts_with("opencode/")));

        let openai_defaults = default_models_for_provider(&ProviderKind::OpenAi);
        assert_ne!(openai_defaults, Vec::<String>::new());
        assert!(openai_defaults.iter().any(|m| m.starts_with("gpt-")));

        let anthropic_defaults = default_models_for_provider(&ProviderKind::Anthropic);
        assert_ne!(anthropic_defaults, Vec::<String>::new());
        assert!(anthropic_defaults.iter().all(|m| m.starts_with("claude-")));

        let freebuff_defaults =
            default_models_for_provider(&ProviderKind::Custom("freebuff".to_owned()));
        assert_ne!(freebuff_defaults, Vec::<String>::new());
        assert!(freebuff_defaults.iter().any(|m| m.starts_with("freebuff/")));
    }

    #[test]
    fn opaque_model_digest_is_detected() {
        use super::is_opaque_model_digest;

        assert!(is_opaque_model_digest("m-096e75164d"));
        assert!(is_opaque_model_digest("M-abcdef1234"));
        assert!(!is_opaque_model_digest("freebuff/default"));
        assert!(!is_opaque_model_digest("claude-opus-4-6"));
    }

    #[test]
    fn parses_codex_models_cache_slugs() {
        use super::parse_codex_models_cache_json;

        let raw = r#"{"models":[{"slug":"gpt-6-luna","visibility":"list"},{"slug":"gpt-5.6-terra","visibility":"list"},{"slug":"hidden-internal","visibility":"hide"},{"slug":"codex-auto-review"}]}"#;
        let slugs = parse_codex_models_cache_json(raw);
        assert_eq!(
            slugs,
            vec!["gpt-6-luna", "gpt-5.6-terra", "codex-auto-review"]
        );
    }
}
