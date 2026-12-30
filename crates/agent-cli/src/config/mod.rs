use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use agent_core::{
    AnthropicProvider, AuthOverrides, AuthResolver, CredentialStore, HierarchyStore,
    JsonlSessionStore, LlmProvider, MockProvider, OpenAiCompatibleProvider, OpenAiProvider,
    ProfileConfig, ProfileManager, StreamEvent, TokenUsage, default_darkhorse_dir,
};
use agent_protocol::{AuthMode, McpServerConfig, ProviderKind};
use anyhow::{Context, Result, bail};
use directories::ProjectDirs;

use crate::cli::{ProviderArg, ProviderFlags};

#[derive(Debug, Clone)]
pub struct CliPaths {
    config_dir: PathBuf,
    profile_root: PathBuf,
}

impl CliPaths {
    pub fn resolve(override_dir: Option<PathBuf>) -> Result<Self> {
        let (config_dir, profile_root) = if let Some(dir) = override_dir {
            (dir.clone(), dir)
        } else {
            let dirs = ProjectDirs::from("dev", "darkhorse", "DarkHorse")
                .context("unable to resolve OS config directory")?;
            (dirs.config_dir().to_path_buf(), default_darkhorse_dir())
        };
        Ok(Self {
            config_dir,
            profile_root,
        })
    }

    pub fn config_dir(&self) -> &Path {
        &self.config_dir
    }

    pub fn profile_root(&self) -> &Path {
        &self.profile_root
    }

    pub fn profile_manager(&self) -> ProfileManager {
        ProfileManager::new(self.profile_root.clone())
    }

    pub fn credentials_path(&self) -> PathBuf {
        self.config_dir.join("credentials.json")
    }

    pub fn mcp_config_path(&self) -> PathBuf {
        self.config_dir.join("mcp_servers.json")
    }

    pub fn credential_store(&self) -> CredentialStore {
        CredentialStore::new(self.credentials_path())
    }

    pub fn session_store(&self, workspace: &Path) -> JsonlSessionStore {
        JsonlSessionStore::new(workspace.join(".darkhorse").join("sessions"))
    }

    pub fn hierarchy_store(&self) -> HierarchyStore {
        HierarchyStore::new(self.config_dir.join("projects"))
    }

    pub fn load_mcp_servers(&self) -> Result<Vec<McpServerConfig>> {
        let path = self.mcp_config_path();
        if !path.is_file() {
            return Ok(Vec::new());
        }
        let raw = fs::read_to_string(&path)
            .with_context(|| format!("failed to read MCP config at {}", path.display()))?;
        if raw.trim().is_empty() {
            return Ok(Vec::new());
        }
        let servers: Vec<McpServerConfig> = serde_json::from_str(&raw)
            .with_context(|| format!("failed to parse MCP config at {}", path.display()))?;
        Ok(servers)
    }

    pub fn save_mcp_servers(&self, servers: &[McpServerConfig]) -> Result<()> {
        let path = self.mcp_config_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).with_context(|| {
                format!("failed to create config directory {}", parent.display())
            })?;
        }
        let serialized = serde_json::to_string_pretty(servers)?;
        let tmp_path = path.with_extension("json.tmp");
        fs::write(&tmp_path, serialized)?;
        fs::rename(&tmp_path, &path)?;
        Ok(())
    }
}

pub fn parse_provider_kind(raw: &str) -> ProviderKind {
    ProviderKind::from_name(raw)
}

pub fn parse_provider_arg(raw: &str) -> Option<ProviderArg> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "anthropic" | "claude" => Some(ProviderArg::Anthropic),
        "openai" | "codex" => Some(ProviderArg::OpenAi),
        "openai-compatible" | "openai_compatible" | "local" => Some(ProviderArg::OpenAiCompatible),
        "mock" => Some(ProviderArg::Mock),
        _ => None,
    }
}

pub const fn env_var_for_provider_arg(arg: ProviderArg) -> &'static str {
    match arg {
        ProviderArg::Anthropic | ProviderArg::Mock => "ANTHROPIC_API_KEY",
        ProviderArg::OpenAi | ProviderArg::OpenAiCompatible => "OPENAI_API_KEY",
    }
}

pub fn provider_arg_to_kind(arg: ProviderArg) -> ProviderKind {
    match arg {
        ProviderArg::Anthropic => ProviderKind::Anthropic,
        ProviderArg::OpenAi => ProviderKind::OpenAi,
        ProviderArg::OpenAiCompatible => ProviderKind::OpenAiCompatible,
        ProviderArg::Mock => ProviderKind::Custom("mock".to_owned()),
    }
}

pub const fn default_model_for(arg: ProviderArg) -> &'static str {
    match arg {
        ProviderArg::Anthropic => "claude-sonnet-4-20250514",
        ProviderArg::OpenAi => "gpt-4.1",
        ProviderArg::OpenAiCompatible => "local-model",
        ProviderArg::Mock => "mock-v1",
    }
}

pub fn resolved_provider(flags: &ProviderFlags) -> ProviderArg {
    flags.provider.unwrap_or(ProviderArg::Anthropic)
}

pub fn resolve_profile_flags(flags: &ProviderFlags, profile_cfg: &ProfileConfig) -> ProviderFlags {
    let mut resolved = flags.clone();
    if resolved.provider.is_none() {
        resolved.provider = profile_cfg
            .default_provider
            .as_deref()
            .and_then(parse_provider_arg);
    }
    if resolved.provider.is_none() {
        resolved.provider = Some(ProviderArg::Anthropic);
    }
    if resolved.model.is_none() {
        resolved.model.clone_from(&profile_cfg.default_model);
    }
    if resolved.base_url.is_none() {
        resolved.base_url.clone_from(&profile_cfg.custom_base_url);
    }
    resolved
}

pub fn build_auth_resolver(flags: &ProviderFlags, paths: &CliPaths) -> AuthResolver {
    let overrides = AuthOverrides {
        auth_mode: flags.auth_mode.map(Into::into),
        api_key: flags.api_key.clone(),
        base_url: flags.base_url.clone(),
        oauth_client_id: None,
        oauth_auth_url: None,
        oauth_token_url: None,
        cli_binary: None,
    };
    AuthResolver::new(paths.credential_store(), overrides)
}

// Only the desktop app spawns CLI connectors; here the binary name must never be sent as a key.
fn ensure_api_credential(kind: &ProviderKind, auth_mode: AuthMode) -> Result<()> {
    if auth_mode == AuthMode::Cli {
        bail!(
            "provider `{kind:?}` is signed in through a CLI connector, which this CLI cannot run yet; \
             sign in with `darkhorse auth login` using --api-key or OAuth, or use the desktop app"
        );
    }
    Ok(())
}

pub async fn build_provider(
    flags: &ProviderFlags,
    paths: &CliPaths,
    mock_turns: usize,
) -> Result<Arc<dyn LlmProvider>> {
    let provider = resolved_provider(flags);
    if provider == ProviderArg::Mock {
        let turns = (0..mock_turns.max(1))
            .map(|idx| {
                vec![
                    Ok(StreamEvent::TextDelta(format!(
                        "[mock response #{}] completed successfully.",
                        idx + 1
                    ))),
                    Ok(StreamEvent::Usage(TokenUsage {
                        input_tokens: 12,
                        output_tokens: 8,
                        total_tokens: 20,
                        ..TokenUsage::default()
                    })),
                    Ok(StreamEvent::Finished {
                        stop_reason: Some("end_turn".to_owned()),
                    }),
                ]
            })
            .collect();
        return Ok(Arc::new(MockProvider::new(turns)));
    }

    let resolver = build_auth_resolver(flags, paths);
    let kind = provider_arg_to_kind(provider);
    let cred = resolver.resolve(&kind).await.with_context(|| {
        format!("failed to authenticate provider `{kind:?}`; run `darkhorse auth login` or pass --api-key")
    })?;
    ensure_api_credential(&kind, cred.auth_mode)?;

    match provider {
        ProviderArg::Anthropic => {
            let mut p = AnthropicProvider::new(cred.secret, cred.auth_mode);
            if let Some(url) = cred.base_url {
                p = p.with_base_url(url);
            }
            Ok(Arc::new(p))
        }
        ProviderArg::OpenAi => {
            let mut p = OpenAiProvider::new(cred.secret);
            if let Some(url) = cred.base_url {
                p = p.with_base_url(url);
            }
            Ok(Arc::new(p))
        }
        ProviderArg::OpenAiCompatible => {
            let base_url = cred
                .base_url
                .or_else(|| flags.base_url.clone())
                .ok_or_else(|| {
                    anyhow::anyhow!("--base-url is required for openai-compatible provider")
                })?;
            Ok(Arc::new(OpenAiCompatibleProvider::new(
                base_url,
                cred.secret,
            )))
        }
        ProviderArg::Mock => bail!("unreachable mock branch"),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use agent_core::ProfileConfig;
    use agent_protocol::{AuthMode, ProviderKind};

    use super::{ensure_api_credential, resolve_profile_flags, resolved_provider};
    use crate::cli::{ProviderArg, ProviderFlags};

    fn flags() -> ProviderFlags {
        ProviderFlags {
            workspace: PathBuf::from("."),
            provider: None,
            model: None,
            auth_mode: None,
            api_key: None,
            base_url: None,
            allow_network: false,
            context_window: None,
        }
    }

    #[test]
    fn cli_connector_credential_fails_instead_of_sending_the_binary_name() {
        assert!(
            ensure_api_credential(&ProviderKind::Anthropic, AuthMode::Cli)
                .is_err_and(|err| err.to_string().contains("CLI connector"))
        );
    }

    #[test]
    fn api_key_and_oauth_credentials_are_accepted() {
        assert!(ensure_api_credential(&ProviderKind::Anthropic, AuthMode::ApiKey).is_ok());
        assert!(ensure_api_credential(&ProviderKind::OpenAi, AuthMode::OAuth).is_ok());
    }

    #[test]
    fn profile_defaults_fill_missing_provider_model_and_base_url() {
        let cfg = ProfileConfig {
            default_provider: Some("mock".to_owned()),
            default_model: Some("profile-model".to_owned()),
            custom_base_url: Some("https://profile.example/v1".to_owned()),
            ..ProfileConfig::default()
        };
        let resolved = resolve_profile_flags(&flags(), &cfg);
        assert_eq!(resolved.provider, Some(ProviderArg::Mock));
        assert_eq!(resolved.model.as_deref(), Some("profile-model"));
        assert_eq!(
            resolved.base_url.as_deref(),
            Some("https://profile.example/v1")
        );
    }

    #[test]
    fn explicit_cli_flags_win_over_profile_defaults() {
        let cfg = ProfileConfig {
            default_provider: Some("mock".to_owned()),
            default_model: Some("profile-model".to_owned()),
            custom_base_url: Some("https://profile.example/v1".to_owned()),
            ..ProfileConfig::default()
        };
        let mut flags = flags();
        flags.provider = Some(ProviderArg::OpenAi);
        flags.model = Some("cli-model".to_owned());
        flags.base_url = Some("https://cli.example/v1".to_owned());
        let resolved = resolve_profile_flags(&flags, &cfg);
        assert_eq!(resolved.provider, Some(ProviderArg::OpenAi));
        assert_eq!(resolved.model.as_deref(), Some("cli-model"));
        assert_eq!(resolved.base_url.as_deref(), Some("https://cli.example/v1"));
    }

    #[test]
    fn missing_profile_provider_falls_back_to_anthropic() {
        let resolved = resolve_profile_flags(&flags(), &ProfileConfig::default());
        assert_eq!(resolved.provider, Some(ProviderArg::Anthropic));
        assert_eq!(resolved_provider(&resolved), ProviderArg::Anthropic);
    }
}
