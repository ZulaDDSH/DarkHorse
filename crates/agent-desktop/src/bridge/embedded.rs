use std::path::PathBuf;
use std::sync::Arc;

use agent_core::{
    AnthropicProvider, ContextCompactor, CredentialStore, HierarchyStore, JsonlSessionStore,
    LlmProvider, MockProvider, OpenAiProvider, StreamEvent, TokenUsage, ToolRegistry,
};
use agent_harness::{
    ApprovalBroker, HarnessConfig, HarnessRuntime, PolicyEngine, SandboxPolicy, dispatch_request,
};
use agent_tools::register_builtin_tools;
use tokio::sync::broadcast;
use tokio::sync::mpsc;
use tracing::{debug, warn};

use crate::bridge::DesktopApp;
use crate::bridge::ws::UPSTREAM_QUEUE_CAPACITY;
use crate::error::DesktopError;
use crate::state::HarnessConnectionState;

#[derive(Debug)]
pub struct EmbeddedHarness {
    pub runtime: Arc<HarnessRuntime>,
}

pub fn embedded_provider() -> Arc<dyn LlmProvider> {
    if let Ok(key) = std::env::var("ANTHROPIC_API_KEY")
        && !key.trim().is_empty()
    {
        return Arc::new(AnthropicProvider::new(
            key,
            agent_protocol::AuthMode::ApiKey,
        ));
    }
    if let Ok(key) = std::env::var("OPENAI_API_KEY")
        && !key.trim().is_empty()
    {
        return Arc::new(OpenAiProvider::new(key));
    }
    let turns: Vec<Vec<Result<StreamEvent, agent_core::CoreError>>> = (0..128)
        .map(|idx| {
            vec![
                Ok(StreamEvent::TextDelta(format!(
                    "[embedded mock response #{}] configure ANTHROPIC_API_KEY or OPENAI_API_KEY for live completions.",
                    idx + 1
                ))),
                Ok(StreamEvent::Usage(TokenUsage {
                    input_tokens: 12,
                    output_tokens: 8,
                    total_tokens: 20,
                })),
                Ok(StreamEvent::Finished {
                    stop_reason: Some("end_turn".to_owned()),
                }),
            ]
        })
        .collect();
    Arc::new(MockProvider::new(turns))
}

impl DesktopApp {
    #[allow(clippy::too_many_lines)]
    pub fn boot_embedded_harness(
        &self,
        workspace: Option<&std::path::Path>,
    ) -> Result<EmbeddedHarness, DesktopError> {
        let workspace_dir = workspace
            .map(std::path::Path::to_path_buf)
            .or_else(|| self.config.workspace.clone())
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
        let mut registry = ToolRegistry::new();
        register_builtin_tools(&mut registry);
        let policy = Arc::new(
            PolicyEngine::new(SandboxPolicy::workspace_default(workspace_dir.clone())).map_err(
                |err| DesktopError::Rpc {
                    method: "policy/new".to_owned(),
                    message: err.to_string(),
                },
            )?,
        );
        let sessions = JsonlSessionStore::new(workspace_dir.join(".darkhorse").join("sessions"));
        let runtime = Arc::new(
            HarnessRuntime::new(
                embedded_provider(),
                Arc::new(registry),
                policy,
                Arc::new(ApprovalBroker::default()),
                sessions,
                ContextCompactor::new(100_000, 12),
                HarnessConfig::new(workspace_dir.clone(), "claude-sonnet-4-20250514"),
            )
            .with_hierarchy_store(HierarchyStore::new(
                workspace_dir.join(".darkhorse").join("projects"),
            ))
            .with_auth_resolver(Arc::new(agent_core::AuthResolver::new(
                CredentialStore::new(workspace_dir.join(".darkhorse").join("credentials.json")),
                agent_core::AuthOverrides::default(),
            ))),
        );
        if let Err(err) = runtime.recover_incomplete_turns() {
            warn!(error = %err, "embedded harness recovery failed");
        }
        let embedded = EmbeddedHarness { runtime };
        let app = self.clone();
        let runtime2 = Arc::clone(&embedded.runtime);
        tokio::spawn(async move {
            let (tx, mut rx) =
                mpsc::channel::<agent_protocol::JsonRpcRequest>(UPSTREAM_QUEUE_CAPACITY);
            {
                let mut guard = app.upstream_tx.write().await;
                *guard = Some(tx);
            }
            {
                let mut store = app.store.write().await;
                store.set_harness_status(HarnessConnectionState::Connected, None);
            }
            let mut events = runtime2.subscribe();
            let dispatch_app = app.clone();
            let dispatch_runtime = Arc::clone(&runtime2);
            tokio::spawn(async move {
                let git_semaphore = Arc::new(tokio::sync::Semaphore::new(4));
                let model_locks: Arc<
                    tokio::sync::Mutex<
                        std::collections::HashMap<String, Arc<tokio::sync::Mutex<()>>>,
                    >,
                > = Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new()));
                while let Some(req) = rx.recv().await {
                    let method = req.method.clone();
                    let req_id = req.id.clone();
                    let rt = Arc::clone(&dispatch_runtime);
                    let app_clone = dispatch_app.clone();
                    let is_git_rpc = matches!(
                        method.as_str(),
                        agent_protocol::methods::names::WORKSPACE_GIT_STATUS
                            | agent_protocol::methods::names::WORKSPACE_GIT_DIFF
                            | agent_protocol::methods::names::WORKSPACE_GIT_ACCEPT
                            | agent_protocol::methods::names::WORKSPACE_GIT_REVERT
                    );
                    let is_model_update =
                        method.as_str() == agent_protocol::methods::names::THREAD_SET_MODEL;
                    let model_thread_key = if is_model_update {
                        req.params
                            .as_ref()
                            .and_then(|p| p.get("thread_id"))
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or("__default__")
                            .to_owned()
                    } else {
                        String::new()
                    };
                    let git_permit = if is_git_rpc {
                        git_semaphore.clone().acquire_owned().await.ok()
                    } else {
                        None
                    };
                    let thread_lock = if is_model_update {
                        let mut map = model_locks.lock().await;
                        Some(
                            map.entry(model_thread_key)
                                .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
                                .clone(),
                        )
                    } else {
                        None
                    };
                    tokio::spawn(async move {
                        let _git_guard = git_permit;
                        let _model_guard = match &thread_lock {
                            Some(lock) => Some(lock.lock().await),
                            None => None,
                        };
                        let resp =
                            match tokio::task::spawn_blocking(move || dispatch_request(&rt, req))
                                .await
                            {
                                Ok(resp) => resp,
                                Err(err) => agent_protocol::JsonRpcResponse::err(
                                    Some(req_id),
                                    agent_protocol::JsonRpcError::internal_error(err.to_string()),
                                ),
                            };
                        app_clone.apply_rpc_response(&method, &resp).await;
                        let _ = app_clone.handle_rpc_message(resp).await;
                    });
                }
            });
            app.broadcast_status().await;
            let _ = app.refresh_from_harness().await;
            loop {
                match events.recv().await {
                    Ok(event) => {
                        app.apply_harness_event_direct(event).await;
                    }
                    Err(broadcast::error::RecvError::Lagged(n)) => {
                        debug!(skipped = n, "embedded harness events lagged");
                        let _ = app.refresh_from_harness().await;
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        });
        Ok(embedded)
    }
}
