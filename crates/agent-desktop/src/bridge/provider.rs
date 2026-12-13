use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;

use agent_core::{
    AnthropicProvider, CompletionRequest, CoreError, CredentialStore, LlmProvider, MessageRole,
    OpenAiCompatibleProvider, OpenAiProvider, ProviderEventStream, StoredToken, StreamEvent,
};
use agent_protocol::{AuthMode, ProviderKind};
use async_trait::async_trait;
use tokio::io::AsyncReadExt;
use tokio::sync::mpsc;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone)]
pub(super) struct DynamicEmbeddedProvider {
    cred_store: CredentialStore,
    workspace_dir: PathBuf,
}

impl DynamicEmbeddedProvider {
    pub(super) fn new(cred_store: CredentialStore, workspace_dir: PathBuf) -> Self {
        Self {
            cred_store,
            workspace_dir,
        }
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

    fn stored_api_secret(&self, provider: &ProviderKind) -> Option<(String, String)> {
        let token = self.cred_store.get(provider).ok().flatten()?;
        if Self::is_cli_placeholder(&token) {
            return None;
        }
        Some((token.access_token.trim().to_owned(), token.token_type))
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

    fn extract_cli_prompt(request: &CompletionRequest) -> String {
        let user_msgs: Vec<_> = request
            .messages
            .iter()
            .filter(|m| m.role == MessageRole::User && !m.content.trim().is_empty())
            .collect();
        let non_system_count = request
            .messages
            .iter()
            .filter(|m| m.role != MessageRole::System && !m.content.trim().is_empty())
            .count();
        if non_system_count <= 1
            && let Some(only) = user_msgs.last()
        {
            return only.content.trim().to_owned();
        }
        let mut lines = Vec::new();
        for msg in &request.messages {
            let body = msg.content.trim();
            if body.is_empty() {
                continue;
            }
            let role = match msg.role {
                MessageRole::System => "System",
                MessageRole::User => "User",
                MessageRole::Assistant => "Assistant",
                MessageRole::Tool => "Tool",
                _ => "Message",
            };
            lines.push(format!("{role}: {body}"));
        }
        lines.join("\n\n")
    }

    fn build_cli_command(bin: &str, args: &[String], cwd: &Path) -> tokio::process::Command {
        #[cfg(windows)]
        let mut cmd = {
            let mut c = tokio::process::Command::new("cmd");
            c.arg("/C").arg(bin).args(args);
            c.creation_flags(CREATE_NO_WINDOW);
            c
        };
        #[cfg(not(windows))]
        let mut cmd = {
            let mut c = tokio::process::Command::new(bin);
            c.args(args);
            c
        };
        cmd.current_dir(cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        cmd
    }

    fn stream_cli_command(
        bin: &str,
        args: &[String],
        cwd: &Path,
        provider_label: &str,
    ) -> Result<ProviderEventStream, CoreError> {
        let mut cmd = Self::build_cli_command(bin, args, cwd);
        let mut child = cmd.spawn().map_err(|err| {
            CoreError::InvalidConfig(format!(
                "failed to launch {provider_label} CLI (`{bin}`): {err}"
            ))
        })?;
        let Some(mut stdout) = child.stdout.take() else {
            return Err(CoreError::InvalidConfig(format!(
                "{provider_label} CLI did not expose stdout"
            )));
        };
        let stderr = child.stderr.take();
        let (tx, rx) = mpsc::channel::<Result<StreamEvent, CoreError>>(64);
        let provider_name = provider_label.to_owned();

        tokio::spawn(async move {
            let stderr_task = tokio::spawn(async move {
                let mut err_buf = Vec::new();
                if let Some(mut err_pipe) = stderr {
                    let _ = err_pipe.read_to_end(&mut err_buf).await;
                }
                String::from_utf8_lossy(&err_buf).trim().to_owned()
            });

            let mut buf = [0u8; 4096];
            let mut emitted_any = false;
            loop {
                match stdout.read(&mut buf).await {
                    Ok(0) => break,
                    Ok(n) => {
                        let chunk = String::from_utf8_lossy(&buf[..n]).into_owned();
                        if !chunk.is_empty() {
                            emitted_any = true;
                            if tx.send(Ok(StreamEvent::TextDelta(chunk))).await.is_err() {
                                let _ = child.kill().await;
                                return;
                            }
                        }
                    }
                    Err(err) => {
                        let _ = tx
                            .send(Err(CoreError::InvalidConfig(format!(
                                "{provider_name} CLI read error: {err}"
                            ))))
                            .await;
                        return;
                    }
                }
            }

            let status = child.wait().await;
            let stderr_text = stderr_task.await.unwrap_or_default();
            match status {
                Ok(exit) if exit.success() => {
                    let _ = tx
                        .send(Ok(StreamEvent::Finished {
                            stop_reason: Some("end_turn".to_owned()),
                        }))
                        .await;
                }
                Ok(exit) => {
                    let code = u16::try_from(exit.code().unwrap_or(1).clamp(1, 65535)).unwrap_or(1);
                    if emitted_any {
                        let _ = tx
                            .send(Ok(StreamEvent::Finished {
                                stop_reason: Some("error".to_owned()),
                            }))
                            .await;
                    } else {
                        let msg = if stderr_text.is_empty() {
                            format!("{provider_name} CLI exited with status {exit}")
                        } else {
                            stderr_text
                        };
                        let _ = tx
                            .send(Err(CoreError::ProviderApi {
                                provider: provider_name,
                                status: code,
                                message: msg,
                            }))
                            .await;
                    }
                }
                Err(err) => {
                    let _ = tx
                        .send(Err(CoreError::InvalidConfig(format!(
                            "{provider_name} CLI wait error: {err}"
                        ))))
                        .await;
                }
            }
        });

        let stream = futures_util::stream::unfold(rx, |mut rx| async move {
            rx.recv().await.map(|item| (item, rx))
        });
        Ok(Box::pin(stream))
    }
}

#[async_trait]
impl LlmProvider for DynamicEmbeddedProvider {
    fn provider_kind(&self) -> ProviderKind {
        ProviderKind::Anthropic
    }

    async fn stream_completion(
        &self,
        request: CompletionRequest,
    ) -> Result<ProviderEventStream, CoreError> {
        let model = request.model.trim().to_owned();
        let lower = model.to_ascii_lowercase();

        if lower.starts_with("opencode/") || lower.starts_with("opencode-go/") {
            let prompt = Self::extract_cli_prompt(&request);
            return Self::stream_cli_command(
                "opencode",
                &[
                    "run".to_owned(),
                    "--pure".to_owned(),
                    "-m".to_owned(),
                    model,
                    prompt,
                ],
                &self.workspace_dir,
                "opencode",
            );
        }

        if lower.starts_with("claude") {
            if let Ok(key) = std::env::var("ANTHROPIC_API_KEY")
                && !key.trim().is_empty()
            {
                return AnthropicProvider::new(key, AuthMode::ApiKey)
                    .stream_completion(request)
                    .await;
            }
            if let Some((secret, token_type)) = self.stored_api_secret(&ProviderKind::Anthropic) {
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
            let prompt = Self::extract_cli_prompt(&request);
            return Self::stream_cli_command(
                "claude",
                &["-p".to_owned(), "--model".to_owned(), model, prompt],
                &self.workspace_dir,
                "claude",
            );
        }

        if lower.starts_with("gpt")
            || lower.starts_with("o1")
            || lower.starts_with("o3")
            || lower.starts_with("o4")
            || lower.starts_with("codex")
            || lower.starts_with("chatgpt")
        {
            if let Ok(key) = std::env::var("OPENAI_API_KEY")
                && !key.trim().is_empty()
            {
                return OpenAiProvider::new(key).stream_completion(request).await;
            }
            if let Some((secret, _)) = self.stored_api_secret(&ProviderKind::OpenAi) {
                return OpenAiProvider::new(secret).stream_completion(request).await;
            }
            let prompt = Self::extract_cli_prompt(&request);
            return Self::stream_cli_command(
                "codex",
                &["exec".to_owned(), "--model".to_owned(), model, prompt],
                &self.workspace_dir,
                "codex",
            );
        }

        if lower.contains("freebuff") || lower.contains("flint") || lower.contains("codebuff") {
            return Err(CoreError::InvalidConfig(
                "Freebuff CLI currently only supports interactive terminal sessions. Pick an OpenCode, Claude, OpenAI, or OpenAI-Compatible model for Studio chat."
                    .to_owned(),
            ));
        }

        if let Some((base_url, secret)) = self.stored_compat_endpoint() {
            return OpenAiCompatibleProvider::new(base_url, secret)
                .stream_completion(request)
                .await;
        }

        Err(CoreError::InvalidConfig(format!(
            "No live provider configured for model `{}`. Connect a provider in Settings -> Connectors & MCP.",
            request.model
        )))
    }
}

pub(super) fn embedded_provider_with_store(
    cred_store: CredentialStore,
    workspace_dir: PathBuf,
) -> Arc<dyn LlmProvider> {
    Arc::new(DynamicEmbeddedProvider::new(cred_store, workspace_dir))
}
