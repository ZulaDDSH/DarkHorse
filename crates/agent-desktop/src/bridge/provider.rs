use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};

static GIT_COMMIT_USER_ONLY: AtomicBool = AtomicBool::new(true);

const GIT_USER_ONLY_RULE: &str = "Git commit attribution rule: Attribute all git commits strictly to the configured git user only. NEVER add Co-Authored-By, Generated with, or any AI/app attribution trailers to commit messages or PR bodies.";

pub fn set_git_commit_user_only(user_only: bool) {
    GIT_COMMIT_USER_ONLY.store(user_only, Ordering::Relaxed);
}

pub fn is_git_commit_user_only() -> bool {
    GIT_COMMIT_USER_ONLY.load(Ordering::Relaxed)
}

pub use agent_core::provider::cli::is_safe_cli_identifier;
use agent_core::provider::cli::{
    CliProcessGuard, CliStreamFormat, OpenCodeSessionMap, TempFileGuard, build_claude_cli_args,
    ensure_safe_cli_identifier, extract_cli_prompt, stream_cli_command, write_temp_system_prompt,
};
use agent_core::{
    AnthropicProvider, AuthOverrides, AuthResolver, CompletionRequest, CoreError, CredentialStore,
    LlmProvider, MessageRole, OpenAiCompatibleProvider, OpenAiProvider, ProviderEventStream,
    StoredToken,
};
use agent_protocol::{AuthMode, ProviderKind};
use async_trait::async_trait;

struct DesktopCliGuard(agent_tools::ProcessTreeGuard);

impl CliProcessGuard for DesktopCliGuard {
    fn disarm(&mut self) {
        self.0.disarm();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ModelRoute {
    OpenCode,
    Anthropic,
    OpenAi,
    OpenRouter,
    DeepSeek,
    Meta,
    Gemini,
    Groq,
    Xai,
    Freebuff,
    GenericCompat,
}

fn classify_model_route(model: &str, has_openrouter: bool) -> ModelRoute {
    let lower = model.trim().to_ascii_lowercase();
    if lower.starts_with("opencode/")
        || lower.starts_with("opencode-go/")
        || lower.starts_with("opencode_go/")
    {
        return ModelRoute::OpenCode;
    }
    if super::freebuff_pty::is_freebuff_model(&lower) {
        return ModelRoute::Freebuff;
    }
    if lower.starts_with("groq/") {
        return ModelRoute::Groq;
    }
    if lower.starts_with("claude") {
        return ModelRoute::Anthropic;
    }
    if lower.starts_with("gpt")
        || lower.starts_with("o1")
        || lower.starts_with("o3")
        || lower.starts_with("o4")
        || lower.starts_with("codex")
        || lower.starts_with("chatgpt")
    {
        return ModelRoute::OpenAi;
    }
    if lower.starts_with("openrouter/") || (lower.contains('/') && has_openrouter) {
        return ModelRoute::OpenRouter;
    }
    if lower.starts_with("deepseek") {
        return ModelRoute::DeepSeek;
    }
    if lower.starts_with("llama") || lower.starts_with("meta") {
        return ModelRoute::Meta;
    }
    if lower.starts_with("gemini") {
        return ModelRoute::Gemini;
    }
    if lower.starts_with("grok") || lower.starts_with("xai") {
        return ModelRoute::Xai;
    }
    ModelRoute::GenericCompat
}

fn normalize_openai_compat_base_url(base_url: &str) -> String {
    let trimmed = base_url.trim().trim_end_matches('/');
    let tail = trimmed.get(trimmed.len().saturating_sub(3)..);
    if matches!(tail, Some(tail) if tail.eq_ignore_ascii_case("/v1")) {
        trimmed
            .get(..trimmed.len() - 3)
            .unwrap_or(trimmed)
            .trim_end_matches('/')
            .to_owned()
    } else {
        trimmed.to_owned()
    }
}

const OPENCODE_ZEN_BASE_URL: &str = "https://opencode.ai/zen/v1";
const OPENCODE_GO_BASE_URL: &str = "https://opencode.ai/zen/go/v1";

fn is_opencode_go_model(model: &str) -> bool {
    let lower = model.trim().to_ascii_lowercase();
    lower.starts_with("opencode-go/") || lower.starts_with("opencode_go/")
}

fn opencode_uses_anthropic_messages(bare_model: &str) -> bool {
    let lower = bare_model.trim().to_ascii_lowercase();
    lower.starts_with("claude") || lower.starts_with("minimax")
}

fn opencode_request_header_id() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    format!("req_darkhorse_{nanos:x}")
}

fn resolve_opencode_base_url(model: &str, stored_base_url: &str) -> String {
    let normalized = normalize_openai_compat_base_url(stored_base_url);
    if is_opencode_go_model(model) && normalized.eq_ignore_ascii_case("https://opencode.ai/zen") {
        normalize_openai_compat_base_url(OPENCODE_GO_BASE_URL)
    } else {
        normalized
    }
}

fn is_opencode_go_balance_error(err: &CoreError) -> bool {
    let msg = err.to_string().to_ascii_lowercase();
    msg.contains("402")
        && (msg.contains("go subscription")
            || msg.contains("opencode go")
            || msg.contains("billed from your balance"))
}

fn map_opencode_cli_variant(raw: Option<&str>) -> Option<&'static str> {
    match raw?.trim().to_ascii_lowercase().as_str() {
        "none" | "off" => Some("none"),
        "minimal" => Some("minimal"),
        "fast" | "low" => Some("low"),
        "medium" => Some("medium"),
        "high" => Some("high"),
        "xhigh" => Some("xhigh"),
        "max" | "ultracode" | "ultrathink" => Some("max"),
        _ => None,
    }
}

fn map_codex_cli_effort(raw: Option<&str>) -> Option<&'static str> {
    match raw?.trim().to_ascii_lowercase().as_str() {
        "none" | "off" => Some("none"),
        "minimal" => Some("minimal"),
        "fast" | "low" => Some("low"),
        "medium" => Some("medium"),
        "high" => Some("high"),
        "xhigh" | "max" | "ultracode" | "ultrathink" => Some("xhigh"),
        _ => None,
    }
}

fn opencode_session_header_id(session_key: &str) -> String {
    // FNV-1a: the session id must be stable per conversation for routing and caching.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in session_key.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("ses_darkhorse_{hash:016x}")
}

fn strip_opencode_model_prefix(model: &str) -> String {
    let trimmed = model.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("opencode/") {
        trimmed["opencode/".len()..].to_owned()
    } else if lower.starts_with("opencode-go/") {
        trimmed["opencode-go/".len()..].to_owned()
    } else if lower.starts_with("opencode_go/") {
        trimmed["opencode_go/".len()..].to_owned()
    } else {
        trimmed.to_owned()
    }
}

#[derive(Debug, Clone)]
pub(super) struct DynamicEmbeddedProvider {
    cred_store: CredentialStore,
    workspace_dir: Arc<RwLock<PathBuf>>,
    opencode_sessions: OpenCodeSessionMap,
}

impl DynamicEmbeddedProvider {
    pub(super) fn new(cred_store: CredentialStore, workspace_dir: Arc<RwLock<PathBuf>>) -> Self {
        Self {
            cred_store,
            workspace_dir,
            opencode_sessions: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    fn resolve_request_cwd(&self, request: &CompletionRequest) -> PathBuf {
        if let Some(sys) = request.system.as_deref() {
            for line in sys.lines() {
                if let Some(rest) = line.trim().strip_prefix("Working directory:") {
                    let candidate = PathBuf::from(rest.trim());
                    if candidate.is_dir() {
                        return candidate;
                    }
                }
            }
        }
        self.workspace_dir
            .read()
            .map_or_else(|_| PathBuf::from("."), |guard| guard.clone())
    }

    fn opencode_session_key(model: &str, request: &CompletionRequest) -> String {
        if let Some(session_id) = request
            .session_id
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty())
        {
            return format!("thread:{session_id}");
        }
        let first = request
            .messages
            .first()
            .map(|m| format!("{:?}:{}", m.role, m.content.trim()))
            .unwrap_or_default();
        format!("{}|{}", model.trim().to_ascii_lowercase(), first)
    }

    fn is_cli_placeholder(token: &StoredToken) -> bool {
        let tt = token.token_type.trim();
        let val = token.access_token.trim();
        tt.eq_ignore_ascii_case("cli")
            || val.is_empty()
            || val.eq_ignore_ascii_case("cli")
            || val.eq_ignore_ascii_case("cli-authenticated")
            || val.starts_with("cli:")
    }

    async fn stored_api_secret(&self, provider: &ProviderKind) -> Option<(String, String)> {
        let mut token = self.cred_store.get(provider).ok().flatten()?;
        if token.is_expired() {
            // A failed refresh leaves the CLI fallback to the caller.
            token = AuthResolver::new(self.cred_store.clone(), AuthOverrides::default())
                .usable_token(provider)
                .await
                .inspect_err(|err| tracing::warn!(error = %err, "OAuth token refresh failed"))
                .ok()
                .flatten()?;
        }
        if Self::is_cli_placeholder(&token) {
            return None;
        }
        Some((token.access_token.trim().to_owned(), token.token_type))
    }

    fn resolve_custom_compat_token(
        token: &StoredToken,
        default_base_url: &str,
    ) -> Option<(String, String)> {
        if Self::is_cli_placeholder(token) {
            return None;
        }
        let access = token.access_token.trim();
        let access_is_url = access.starts_with("http://") || access.starts_with("https://");
        if access.is_empty() || access_is_url {
            return None;
        }
        let base_url = token
            .scope
            .as_deref()
            .map(str::trim)
            .filter(|v| v.starts_with("http://") || v.starts_with("https://"))
            .or_else(|| {
                token
                    .account_label
                    .as_deref()
                    .map(str::trim)
                    .filter(|v| v.starts_with("http://") || v.starts_with("https://"))
            })
            .unwrap_or(default_base_url)
            .to_owned();
        Some((base_url, access.to_owned()))
    }

    fn stored_custom_compat_endpoint(
        &self,
        provider_name: &str,
        default_base_url: &str,
        env_var: Option<&str>,
    ) -> Option<(String, String)> {
        let provider = ProviderKind::Custom(provider_name.to_owned());
        if let Some(token) = self.cred_store.get(&provider).ok().flatten()
            && let Some(resolved) = Self::resolve_custom_compat_token(&token, default_base_url)
        {
            return Some(resolved);
        }
        if let Some(var) = env_var
            && let Ok(key) = std::env::var(var)
            && !key.trim().is_empty()
        {
            return Some((default_base_url.to_owned(), key.trim().to_owned()));
        }
        None
    }

    fn openrouter_endpoint(&self) -> Option<(String, String)> {
        self.stored_custom_compat_endpoint(
            "openrouter",
            "https://openrouter.ai/api/v1",
            Some("OPENROUTER_API_KEY"),
        )
    }

    /// Endpoint of a route served by one hosted chat completions API.
    fn hosted_compat_endpoint(
        &self,
        route: ModelRoute,
        openrouter_endpoint: Option<(String, String)>,
    ) -> Option<(String, String)> {
        let (name, default_base_url, env_var) = match route {
            ModelRoute::OpenRouter => return openrouter_endpoint,
            ModelRoute::DeepSeek => (
                "deepseek",
                "https://api.deepseek.com/v1",
                "DEEPSEEK_API_KEY",
            ),
            ModelRoute::Meta => ("meta", "https://api.llama.com/compat/v1", "LLAMA_API_KEY"),
            ModelRoute::Gemini => (
                "gemini",
                "https://generativelanguage.googleapis.com/v1beta/openai",
                "GEMINI_API_KEY",
            ),
            ModelRoute::Groq => ("groq", "https://api.groq.com/openai/v1", "GROQ_API_KEY"),
            ModelRoute::Xai => ("xai", "https://api.x.ai/v1", "XAI_API_KEY"),
            ModelRoute::OpenCode
            | ModelRoute::Anthropic
            | ModelRoute::OpenAi
            | ModelRoute::Freebuff
            | ModelRoute::GenericCompat => return None,
        };
        self.stored_custom_compat_endpoint(name, default_base_url, Some(env_var))
    }

    fn stored_compat_endpoint(&self) -> Option<(String, String)> {
        let token = self
            .cred_store
            .get(&ProviderKind::OpenAiCompatible)
            .ok()
            .flatten()?;
        let label = token.account_label.as_deref().map_or("", str::trim);
        let access = token.access_token.trim();
        let label_is_url = label.starts_with("http://") || label.starts_with("https://");
        let access_is_url = access.starts_with("http://") || access.starts_with("https://");
        if label_is_url {
            let key = if access.is_empty() || access_is_url {
                token.scope.unwrap_or_default().trim().to_owned()
            } else {
                access.to_owned()
            };
            return Some((label.to_owned(), key));
        }
        if access_is_url {
            let key = token.scope.unwrap_or_default().trim().to_owned();
            return Some((access.to_owned(), key));
        }
        None
    }
}

#[async_trait]
impl LlmProvider for DynamicEmbeddedProvider {
    fn provider_kind(&self) -> ProviderKind {
        ProviderKind::Anthropic
    }

    #[allow(clippy::too_many_lines)]
    async fn stream_completion(
        &self,
        mut request: CompletionRequest,
    ) -> Result<ProviderEventStream, CoreError> {
        if is_git_commit_user_only() {
            match request.system.as_mut() {
                Some(sys) => {
                    if !sys.contains("Git commit attribution rule:") {
                        sys.push('\n');
                        sys.push_str(GIT_USER_ONLY_RULE);
                    }
                }
                None => {
                    request.system = Some(GIT_USER_ONLY_RULE.to_owned());
                }
            }
        }
        let model = request.model.trim().to_owned();
        let openrouter_endpoint = self.openrouter_endpoint();

        match classify_model_route(&model, openrouter_endpoint.is_some()) {
            ModelRoute::OpenCode => {
                let session_key = Self::opencode_session_key(&model, &request);
                if let Some((base_url, secret)) = self.stored_custom_compat_endpoint(
                    "opencode",
                    OPENCODE_ZEN_BASE_URL,
                    Some("OPENCODE_API_KEY"),
                ) {
                    let opencode_session_id = opencode_session_header_id(&session_key);
                    let opencode_request_id = opencode_request_header_id();
                    let mut api_request = request;
                    api_request.model = strip_opencode_model_prefix(&model);
                    let normalized_base = resolve_opencode_base_url(&model, &base_url);
                    let is_official_opencode = normalized_base
                        .trim()
                        .to_ascii_lowercase()
                        .starts_with("https://opencode.ai/");
                    let use_anthropic = is_official_opencode
                        && opencode_uses_anthropic_messages(&api_request.model);
                    let primary = if use_anthropic {
                        AnthropicProvider::new(secret.clone(), AuthMode::ApiKey)
                            .with_base_url(normalized_base.clone())
                            .with_header("x-opencode-session", opencode_session_id.clone())
                            .with_header("x-opencode-request", opencode_request_id.clone())
                            .stream_completion(api_request.clone())
                            .await
                    } else {
                        OpenAiCompatibleProvider::new(normalized_base.clone(), secret.clone())
                            .with_header("x-opencode-session", opencode_session_id.clone())
                            .with_header("x-opencode-request", opencode_request_id.clone())
                            .stream_completion(api_request.clone())
                            .await
                    };
                    match primary {
                        Ok(stream) => return Ok(stream),
                        Err(err)
                            if is_opencode_go_balance_error(&err)
                                && normalized_base
                                    .eq_ignore_ascii_case("https://opencode.ai/zen") =>
                        {
                            let go_base = normalize_openai_compat_base_url(OPENCODE_GO_BASE_URL);
                            if use_anthropic {
                                return AnthropicProvider::new(secret, AuthMode::ApiKey)
                                    .with_base_url(go_base)
                                    .with_header("x-opencode-session", opencode_session_id)
                                    .with_header("x-opencode-request", opencode_request_id)
                                    .stream_completion(api_request)
                                    .await;
                            }
                            return OpenAiCompatibleProvider::new(go_base, secret)
                                .with_header("x-opencode-session", opencode_session_id)
                                .with_header("x-opencode-request", opencode_request_id)
                                .stream_completion(api_request)
                                .await;
                        }
                        Err(err) => return Err(err),
                    }
                }
                ensure_safe_cli_identifier("model id", &model)?;
                let msg_count = request.messages.len();
                let reuse_session = self.opencode_sessions.lock().ok().and_then(|guard| {
                    guard
                        .get(&session_key)
                        .filter(|(_, prev_count)| msg_count == prev_count.saturating_add(2))
                        .map(|(sid, _)| sid.clone())
                        .filter(|sid| is_safe_cli_identifier(sid))
                });
                let (mut args, prompt) =
                    if let (Some(sid), Some(last_user)) =
                        (
                            reuse_session,
                            request.messages.iter().rev().find(|m| {
                                m.role == MessageRole::User && !m.content.trim().is_empty()
                            }),
                        )
                    {
                        (
                            vec![
                                "run".to_owned(),
                                "--pure".to_owned(),
                                "--format".to_owned(),
                                "json".to_owned(),
                                "--session".to_owned(),
                                sid,
                                "-m".to_owned(),
                                model,
                            ],
                            last_user.content.trim().to_owned(),
                        )
                    } else {
                        (
                            vec![
                                "run".to_owned(),
                                "--pure".to_owned(),
                                "--format".to_owned(),
                                "json".to_owned(),
                                "-m".to_owned(),
                                model,
                            ],
                            extract_cli_prompt(&request),
                        )
                    };
                if let Some(variant) = map_opencode_cli_variant(request.reasoning_effort.as_deref())
                {
                    args.push("--variant".to_owned());
                    args.push(variant.to_owned());
                }
                let cwd = self.resolve_request_cwd(&request);
                return stream_cli_command(
                    "opencode",
                    &args,
                    prompt,
                    &cwd,
                    "opencode",
                    CliStreamFormat::OpenCodeJson,
                    Some((Arc::clone(&self.opencode_sessions), session_key, msg_count)),
                    None,
                    |pid| DesktopCliGuard(agent_tools::ProcessTreeGuard::new(Some(pid), None)),
                );
            }
            ModelRoute::Anthropic => {
                if let Ok(key) = std::env::var("ANTHROPIC_API_KEY")
                    && !key.trim().is_empty()
                {
                    return AnthropicProvider::new(key, AuthMode::ApiKey)
                        .stream_completion(request)
                        .await;
                }
                if let Some((secret, token_type)) =
                    self.stored_api_secret(&ProviderKind::Anthropic).await
                {
                    let mode = if token_type.eq_ignore_ascii_case("bearer")
                        && !secret.starts_with("sk-ant-api")
                    {
                        AuthMode::OAuth
                    } else {
                        AuthMode::ApiKey
                    };
                    return AnthropicProvider::new(secret, mode)
                        .stream_completion(request)
                        .await;
                }
                ensure_safe_cli_identifier("model id", &model)?;
                let cwd = self.resolve_request_cwd(&request);
                let prompt = extract_cli_prompt(&request);
                let temp_sys_guard = match request.system.as_deref() {
                    Some(sys) => write_temp_system_prompt(sys)?,
                    None => None,
                };
                let claude_args = build_claude_cli_args(
                    &model,
                    &request,
                    temp_sys_guard.as_ref().and_then(TempFileGuard::path),
                );
                return stream_cli_command(
                    "claude",
                    &claude_args,
                    prompt,
                    &cwd,
                    "claude",
                    CliStreamFormat::ClaudeStreamJson,
                    None,
                    temp_sys_guard,
                    |pid| DesktopCliGuard(agent_tools::ProcessTreeGuard::new(Some(pid), None)),
                );
            }
            ModelRoute::OpenAi => {
                if let Ok(key) = std::env::var("OPENAI_API_KEY")
                    && !key.trim().is_empty()
                {
                    return OpenAiProvider::new(key).stream_completion(request).await;
                }
                if let Some((secret, _)) = self.stored_api_secret(&ProviderKind::OpenAi).await {
                    return OpenAiProvider::new(secret).stream_completion(request).await;
                }
                ensure_safe_cli_identifier("model id", &model)?;
                let cwd = self.resolve_request_cwd(&request);
                let prompt = extract_cli_prompt(&request);
                let mut codex_args = vec!["exec".to_owned(), "--model".to_owned(), model];
                if let Some(effort) = map_codex_cli_effort(request.reasoning_effort.as_deref()) {
                    codex_args.push("-c".to_owned());
                    codex_args.push(format!("model_reasoning_effort=\"{effort}\""));
                }
                return stream_cli_command(
                    "codex",
                    &codex_args,
                    prompt,
                    &cwd,
                    "codex",
                    CliStreamFormat::PlainText,
                    None,
                    None,
                    |pid| DesktopCliGuard(agent_tools::ProcessTreeGuard::new(Some(pid), None)),
                );
            }
            ModelRoute::Freebuff => {
                let cwd = self.resolve_request_cwd(&request);
                let non_system: Vec<_> = request
                    .messages
                    .iter()
                    .filter(|m| m.role != MessageRole::System && !m.content.trim().is_empty())
                    .collect();
                let prompt = if non_system.len() <= 1 {
                    non_system
                        .last()
                        .map_or_else(String::new, |m| m.content.trim().to_owned())
                } else {
                    let latest = non_system.last().map_or("", |m| m.content.trim());
                    let prior = &non_system[..non_system.len() - 1];
                    let mut full_transcript = String::new();
                    for (idx, msg) in prior.iter().enumerate() {
                        let role = match msg.role {
                            MessageRole::User => "User",
                            MessageRole::Assistant => "Assistant",
                            MessageRole::Tool => "Tool",
                            _ => "Note",
                        };
                        let _ = write!(
                            full_transcript,
                            "### Turn {} ({role})\n{}\n\n",
                            idx + 1,
                            msg.content.trim()
                        );
                    }
                    if full_transcript.chars().count() <= 3_500 {
                        let inline = prior
                            .iter()
                            .map(|msg| {
                                let role = match msg.role {
                                    MessageRole::User => "User",
                                    MessageRole::Assistant => "Assistant",
                                    MessageRole::Tool => "Tool",
                                    _ => "Note",
                                };
                                format!("{role}: {}", msg.content.trim())
                            })
                            .collect::<Vec<_>>()
                            .join(" | ");
                        format!("Conversation context: {inline} | Latest user request: {latest}")
                    } else {
                        let ctx_dir = cwd.join(".darkhorse");
                        let ctx_file = ctx_dir.join("freebuff-thread-context.md");
                        let saved_path = std::fs::create_dir_all(&ctx_dir)
                            .and_then(|()| std::fs::write(&ctx_file, &full_transcript))
                            .ok()
                            .map(|()| ctx_file.to_string_lossy().into_owned());
                        let recent_tail: String = prior
                            .last()
                            .map(|m| {
                                let chars: Vec<char> = m.content.trim().chars().collect();
                                if chars.len() <= 2_000 {
                                    chars.into_iter().collect()
                                } else {
                                    chars[chars.len() - 2_000..].iter().collect()
                                }
                            })
                            .unwrap_or_default();
                        if let Some(path) = saved_path {
                            format!(
                                "Full prior conversation transcript (including all earlier lists/reports) is saved at `{path}` — read it first so you have every item verbatim. Recent tail: {recent_tail} | Latest user request: {latest}"
                            )
                        } else {
                            format!(
                                "Recent prior message tail: {recent_tail} | Latest user request: {latest}"
                            )
                        }
                    }
                };
                let prompt = if is_git_commit_user_only() {
                    let lower_p = prompt.to_ascii_lowercase();
                    if lower_p.contains("commit")
                        || lower_p.contains("pull request")
                        || lower_p.contains("open a pr")
                        || lower_p.contains(" pr ")
                        || lower_p.contains("push")
                    {
                        format!(
                            "[Rule: Attribute git commits strictly to the git user only — NEVER add Co-Authored-By or Generated with Codebuff trailers.] {prompt}"
                        )
                    } else {
                        prompt
                    }
                } else {
                    prompt
                };
                return super::freebuff_pty::stream_freebuff_pty(prompt, &cwd);
            }
            route => {
                if let Some((base_url, secret)) =
                    self.hosted_compat_endpoint(route, openrouter_endpoint)
                {
                    let normalized_base = normalize_openai_compat_base_url(&base_url);
                    if route == ModelRoute::Groq
                        && let Some(stripped) = request
                            .model
                            .trim()
                            .strip_prefix("groq/")
                            .or_else(|| request.model.trim().strip_prefix("GROQ/"))
                    {
                        request.model = stripped.to_owned();
                    }
                    return OpenAiCompatibleProvider::new(normalized_base, secret)
                        .stream_completion(request)
                        .await;
                }
            }
        }

        if let Some((base_url, secret)) = self.stored_compat_endpoint() {
            let normalized_base = normalize_openai_compat_base_url(&base_url);
            return OpenAiCompatibleProvider::new(normalized_base, secret)
                .stream_completion(request)
                .await;
        }

        Err(CoreError::InvalidConfig(format!(
            "No live provider configured for model `{}`. Connect a provider in Settings -> Connectors & MCP.",
            request.model
        )))
    }

    /// Only a user-configured compatible endpoint can report a served window.
    async fn context_window(&self, model: &str) -> Option<u64> {
        let model = model.trim();
        let openrouter_endpoint = self.openrouter_endpoint();
        let route = classify_model_route(model, openrouter_endpoint.is_some());
        if matches!(
            route,
            ModelRoute::OpenCode
                | ModelRoute::Anthropic
                | ModelRoute::OpenAi
                | ModelRoute::Freebuff
        ) || self
            .hosted_compat_endpoint(route, openrouter_endpoint)
            .is_some()
        {
            return None;
        }
        let (base_url, secret) = self.stored_compat_endpoint()?;
        OpenAiCompatibleProvider::new(normalize_openai_compat_base_url(&base_url), secret)
            .context_window(model)
            .await
    }
}

pub(super) fn resolve_default_configured_model(cred_store: &CredentialStore) -> String {
    let has_env = |var: &str| std::env::var(var).is_ok_and(|val| !val.trim().is_empty());
    let has_cred = |kind: &ProviderKind| cred_store.get(kind).ok().flatten().is_some();

    if has_env("ANTHROPIC_API_KEY") || has_cred(&ProviderKind::Anthropic) {
        return "claude-sonnet-4-6".to_owned();
    }
    if has_env("OPENAI_API_KEY") || has_cred(&ProviderKind::OpenAi) {
        return "gpt-5.4".to_owned();
    }
    if has_env("GEMINI_API_KEY") || has_cred(&ProviderKind::Custom("gemini".to_owned())) {
        return "gemini-3.5-flash-lite".to_owned();
    }
    if has_env("GROQ_API_KEY") || has_cred(&ProviderKind::Custom("groq".to_owned())) {
        return "groq/llama-3.3-70b-versatile".to_owned();
    }
    if has_env("DEEPSEEK_API_KEY") || has_cred(&ProviderKind::Custom("deepseek".to_owned())) {
        return "deepseek-chat".to_owned();
    }
    if has_env("OPENROUTER_API_KEY") || has_cred(&ProviderKind::Custom("openrouter".to_owned())) {
        return "openrouter/anthropic/claude-sonnet-4.6".to_owned();
    }
    if has_cred(&ProviderKind::Custom("opencode".to_owned())) {
        return "opencode/claude-sonnet-4-6".to_owned();
    }
    if has_env("XAI_API_KEY") || has_cred(&ProviderKind::Custom("xai".to_owned())) {
        return "grok-4".to_owned();
    }
    if has_cred(&ProviderKind::OpenAiCompatible) {
        return "gpt-4o".to_owned();
    }
    "claude-sonnet-4-6".to_owned()
}

pub(super) fn embedded_provider_with_store(
    cred_store: CredentialStore,
    workspace_dir: PathBuf,
) -> Arc<dyn LlmProvider> {
    embedded_provider_with_shared_workspace(cred_store, Arc::new(RwLock::new(workspace_dir)))
}

pub(super) fn embedded_provider_with_shared_workspace(
    cred_store: CredentialStore,
    workspace_dir: Arc<RwLock<PathBuf>>,
) -> Arc<dyn LlmProvider> {
    Arc::new(DynamicEmbeddedProvider::new(cred_store, workspace_dir))
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_core::provider::cli::parse_claude_line;
    use agent_protocol::AccessMode;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    const MAX_CLI_IDENTIFIER_LEN: usize = 256;

    #[test]
    fn cli_identifier_validator_accepts_model_and_session_ids() {
        for ok in [
            "claude-opus-4-5",
            "opus[1m]",
            "gpt-5.1-codex",
            "opencode/anthropic/claude-sonnet-4.5",
            "openrouter/meta-llama/llama-3.1-70b@latest",
            "vendor:model+variant",
            "ses_01JABCDEF0123456789",
        ] {
            assert!(is_safe_cli_identifier(ok), "{ok} should be accepted");
        }
    }

    #[test]
    fn cli_identifier_validator_rejects_cmd_metacharacters_and_flags() {
        for bad in [
            "",
            "gpt-5&calc",
            "model|whoami",
            "model>out.txt",
            "model<in",
            "a^b",
            "%COMSPEC%",
            "model!x!",
            "model(1)",
            "model\"x",
            "two words",
            "tab\tsep",
            "line\nbreak",
            "--dangerous-flag",
            "-m",
        ] {
            assert!(!is_safe_cli_identifier(bad), "{bad:?} should be rejected");
        }
        assert!(!is_safe_cli_identifier(
            &"a".repeat(MAX_CLI_IDENTIFIER_LEN + 1)
        ));
        assert!(ensure_safe_cli_identifier("model id", "gpt&calc").is_err());
    }

    #[test]
    fn resolve_custom_compat_token_uses_default_or_custom_base_url() {
        let default_tok = StoredToken {
            access_token: "sk-test-123".to_owned(),
            refresh_token: None,
            expires_at: None,
            token_type: "ApiKey".to_owned(),
            scope: None,
            account_label: Some("Personal".to_owned()),
            model: None,
        };
        assert_eq!(
            DynamicEmbeddedProvider::resolve_custom_compat_token(
                &default_tok,
                "https://api.deepseek.com/v1"
            ),
            Some((
                "https://api.deepseek.com/v1".to_owned(),
                "sk-test-123".to_owned()
            ))
        );

        let custom_tok = StoredToken {
            scope: Some("https://proxy.example.com/v1".to_owned()),
            ..default_tok.clone()
        };
        assert_eq!(
            DynamicEmbeddedProvider::resolve_custom_compat_token(
                &custom_tok,
                "https://api.deepseek.com/v1"
            ),
            Some((
                "https://proxy.example.com/v1".to_owned(),
                "sk-test-123".to_owned()
            ))
        );

        let cli_tok = StoredToken {
            access_token: "opencode".to_owned(),
            token_type: "Cli".to_owned(),
            ..default_tok
        };
        assert_eq!(
            DynamicEmbeddedProvider::resolve_custom_compat_token(
                &cli_tok,
                "https://opencode.ai/zen/v1"
            ),
            None
        );
    }

    #[test]
    fn opencode_models_route_to_opencode_and_strip_prefix_and_v1_base_url() {
        assert_eq!(
            classify_model_route("opencode/gpt-5.1-codex", true),
            ModelRoute::OpenCode
        );
        assert_eq!(
            classify_model_route("opencode/claude-sonnet-4-5", true),
            ModelRoute::OpenCode
        );
        assert_eq!(
            classify_model_route("opencode-go/big-pickle", false),
            ModelRoute::OpenCode
        );
        assert_eq!(
            classify_model_route("gpt-5.1-codex", true),
            ModelRoute::OpenAi
        );
        assert_eq!(
            classify_model_route("claude-sonnet-4-5", true),
            ModelRoute::Anthropic
        );

        assert_eq!(
            strip_opencode_model_prefix("opencode/gpt-5.1-codex"),
            "gpt-5.1-codex"
        );
        assert_eq!(
            strip_opencode_model_prefix("opencode/claude-sonnet-4-5"),
            "claude-sonnet-4-5"
        );
        assert_eq!(
            strip_opencode_model_prefix("opencode-go/big-pickle"),
            "big-pickle"
        );

        assert_eq!(
            normalize_openai_compat_base_url("https://opencode.ai/zen/v1"),
            "https://opencode.ai/zen"
        );
        assert_eq!(
            normalize_openai_compat_base_url("https://api.deepseek.com/v1/"),
            "https://api.deepseek.com"
        );
        assert_eq!(
            normalize_openai_compat_base_url("https://openrouter.ai/api/v1"),
            "https://openrouter.ai/api"
        );
        assert_eq!(
            super::resolve_opencode_base_url(
                "opencode-go/big-pickle",
                "https://opencode.ai/zen/v1"
            ),
            "https://opencode.ai/zen/go"
        );
        assert_eq!(
            super::resolve_opencode_base_url(
                "opencode/gpt-5.1-codex",
                "https://opencode.ai/zen/v1"
            ),
            "https://opencode.ai/zen"
        );
        assert_eq!(
            super::resolve_opencode_base_url(
                "opencode-go/big-pickle",
                "https://opencode.ai/zen/go/v1"
            ),
            "https://opencode.ai/zen/go"
        );
        assert!(super::opencode_uses_anthropic_messages("claude-sonnet-4-5"));
        assert!(super::opencode_uses_anthropic_messages("minimax-m2.5"));
        assert!(!super::opencode_uses_anthropic_messages(
            "deepseek-v4.1-flash"
        ));
        assert_eq!(
            strip_opencode_model_prefix("opencode_go/glm-5.2"),
            "glm-5.2"
        );
        assert!(super::is_opencode_go_balance_error(
            &CoreError::InvalidConfig(
                "provider `openai` returned HTTP 402: This model is from OpenCode API, which is billed from your balance, not your Go subscription.".to_owned(),
            )
        ));
    }

    #[test]
    fn freebuff_models_route_to_freebuff_even_with_openrouter_configured() {
        assert_eq!(
            classify_model_route("freebuff/DeepSeek V4.1 Flash", true),
            ModelRoute::Freebuff
        );
        assert_eq!(
            classify_model_route("DeepSeek V4.1 Flash", true),
            ModelRoute::Freebuff
        );
        assert_eq!(
            classify_model_route("fbc/sonnet", true),
            ModelRoute::Freebuff
        );
        assert_eq!(
            classify_model_route("deepseek-chat", true),
            ModelRoute::DeepSeek
        );
    }

    #[test]
    fn base_url_normalization_keeps_non_ascii_suffixes_intact() {
        assert_eq!(
            normalize_openai_compat_base_url("https://proxy.example.com/éé"),
            "https://proxy.example.com/éé"
        );
        assert_eq!(
            normalize_openai_compat_base_url("https://proxy.example.com/é/v1"),
            "https://proxy.example.com/é"
        );
        assert_eq!(normalize_openai_compat_base_url("/v1"), "");
        assert_eq!(normalize_openai_compat_base_url("é"), "é");
    }

    #[test]
    fn gemini_groq_and_openrouter_free_route_cleanly() {
        assert_eq!(
            classify_model_route("gemini-2.5-flash", true),
            ModelRoute::Gemini
        );
        assert_eq!(
            classify_model_route("gemini-2.5-flash-lite", false),
            ModelRoute::Gemini
        );
        assert_eq!(
            classify_model_route("groq/llama-3.3-70b-versatile", true),
            ModelRoute::Groq
        );
        assert_eq!(
            classify_model_route("openrouter/free", true),
            ModelRoute::OpenRouter
        );
    }

    #[test]
    fn parse_claude_line_surfaces_api_and_result_errors() {
        let mut saw_deltas = false;
        let mut usage = None;
        let assistant_err = r#"{"type":"assistant","is_api_error_message":true,"error":"rate_limit","message":{"content":[{"type":"text","text":"You've hit your weekly limit"}]}}"#;
        let evs = parse_claude_line(assistant_err, &mut saw_deltas, &mut usage);
        assert!(evs.is_empty());
        assert!(!saw_deltas);

        let result_err = r#"{"type":"result","is_error":true,"api_error_status":429,"result":"You've hit your weekly limit"}"#;
        let evs = parse_claude_line(result_err, &mut saw_deltas, &mut usage);
        assert_eq!(evs.len(), 1);
        assert!(matches!(
            &evs[0],
            Err(CoreError::ProviderApi {
                provider,
                status: 429,
                message,
            }) if provider == "claude" && message.contains("weekly limit")
        ));

        let errors_array_err = r#"{"type":"result","subtype":"error_during_execution","is_error":true,"errors":["permission denied","tool failed"]}"#;
        let evs = parse_claude_line(errors_array_err, &mut saw_deltas, &mut usage);
        assert_eq!(evs.len(), 1);
        assert!(matches!(
            &evs[0],
            Err(CoreError::ProviderApi {
                provider,
                status: 500,
                message,
            }) if provider == "claude" && message == "permission denied; tool failed"
        ));
    }

    #[test]
    fn build_claude_cli_args_respects_read_only_even_with_tools() {
        let sample_tool = agent_core::ToolSpec {
            name: "write_file".to_owned(),
            description: "write".to_owned(),
            input_schema: serde_json::json!({"type": "object"}),
        };
        let read_only_req = CompletionRequest {
            model: "claude-sonnet-4-6".to_owned(),
            system: None,
            messages: Vec::new(),
            tools: vec![sample_tool.clone()],
            max_tokens: None,
            temperature: None,
            reasoning_effort: None,
            session_id: None,
            access_mode: Some(AccessMode::ReadOnly),
        };
        let ro_args = build_claude_cli_args("claude-sonnet-4-6", &read_only_req, None);
        assert!(ro_args.iter().any(|a| a == "--tools"));
        assert!(ro_args.iter().any(|a| a == "mcp__*"));
        assert!(!ro_args.iter().any(|a| a == "bypassPermissions"));

        let write_req = CompletionRequest {
            access_mode: Some(AccessMode::WorkspaceWrite),
            ..read_only_req.clone()
        };
        let rw_args = build_claude_cli_args("claude-sonnet-4-6", &write_req, None);
        assert!(rw_args.iter().any(|a| a == "bypassPermissions"));

        let unset_req = CompletionRequest {
            access_mode: None,
            ..read_only_req
        };
        let unset_args = build_claude_cli_args("claude-sonnet-4-6", &unset_req, None);
        assert!(!unset_args.iter().any(|a| a == "bypassPermissions"));
    }

    #[tokio::test]
    #[allow(clippy::expect_used)]
    async fn context_window_comes_from_the_user_endpoint_only() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let url = format!("http://{}/v1", listener.local_addr().expect("address"));
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.expect("accept");
            let mut request = [0u8; 2048];
            let _ = stream.read(&mut request).await;
            let body = r#"{"models":[{"name":"qwen2.5:7b","context_length":8192}]}"#;
            let reply = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(reply.as_bytes()).await;
        });
        let dir = tempfile::tempdir().expect("tempdir");
        let store = CredentialStore::new(dir.path().join("credentials.json"));
        store
            .set(
                &ProviderKind::OpenAiCompatible,
                StoredToken {
                    access_token: url,
                    refresh_token: None,
                    expires_at: None,
                    token_type: "ApiKey".to_owned(),
                    scope: None,
                    account_label: None,
                    model: None,
                },
            )
            .expect("store endpoint");
        let provider =
            DynamicEmbeddedProvider::new(store, Arc::new(RwLock::new(dir.path().to_path_buf())));

        assert_eq!(provider.context_window("claude-sonnet-4-5").await, None);
        assert_eq!(provider.context_window("qwen2.5:7b").await, Some(8192));
        server.await.expect("server");
    }
}
