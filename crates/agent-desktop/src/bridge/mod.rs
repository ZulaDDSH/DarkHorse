use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use agent_core::{
    AnthropicProvider, ContextCompactor, CredentialStore, HierarchyStore, JsonlSessionStore,
    LlmProvider, MockProvider, OpenAiProvider, StreamEvent, TokenUsage, ToolRegistry,
};
use agent_harness::{
    ApprovalBroker, HarnessConfig, HarnessRuntime, PolicyEngine, SandboxPolicy, dispatch_request,
};
use agent_protocol::methods::names;
use agent_protocol::{
    ConnectorStatusParams, ConnectorStatusResult, HarnessEvent, HierarchySnapshotParams,
    HierarchySnapshotResult, JsonRpcNotification, JsonRpcRequest, JsonRpcResponse, McpAddResult,
    McpListParams, McpListResult, McpRemoveResult, McpToggleResult, RequestId, RpcMessage,
    ThreadCreateResult, ThreadForkResult, ThreadListParams, ThreadListResult, ThreadRewindResult,
    ThreadSetModelResult,
};
use agent_tools::register_builtin_tools;
use chrono::Utc;
use futures_util::{SinkExt, StreamExt};
use serde_json::json;
use tokio::sync::{RwLock, broadcast, mpsc, oneshot, watch};
use tokio_tungstenite::tungstenite::Message as WsMessage;
use tracing::{debug, info, warn};

use crate::error::DesktopError;
use crate::state::{
    DesktopConfig, HarnessConnectionState, HealthResponse, RuntimeMetrics, StudioSnapshot,
    StudioStore,
};

pub const HARNESS_DISCONNECTED_CODE: i32 = -32001;

pub const UPSTREAM_TIMEOUT_CODE: i32 = -32002;

const BROADCAST_CAPACITY: usize = 256;
const UPSTREAM_QUEUE_CAPACITY: usize = 128;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const INITIAL_RECONNECT_DELAY: Duration = Duration::from_secs(1);
const MAX_RECONNECT_DELAY: Duration = Duration::from_secs(5);

type PendingMap = HashMap<String, oneshot::Sender<JsonRpcResponse>>;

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

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DesktopPatch {
    AppendDelta {
        thread_id: String,
        turn_id: String,
        item_id: String,
        delta: String,
    },
    ToolChunk {
        thread_id: String,
        item_id: String,
        tail: String,
    },
}

#[derive(Debug, Clone)]
pub struct DesktopApp {
    config: Arc<DesktopConfig>,
    store: Arc<RwLock<StudioStore>>,
    metrics: Arc<RuntimeMetrics>,
    broadcast_tx: broadcast::Sender<String>,
    patch_tx: broadcast::Sender<DesktopPatch>,
    upstream_tx: Arc<RwLock<Option<mpsc::Sender<JsonRpcRequest>>>>,
    pending: Arc<RwLock<PendingMap>>,
}

impl DesktopApp {
    pub fn new(config: DesktopConfig) -> Self {
        let store = StudioStore::new(&config);
        let (broadcast_tx, _) = broadcast::channel(BROADCAST_CAPACITY);
        let (patch_tx, _) = broadcast::channel(BROADCAST_CAPACITY);
        Self {
            config: Arc::new(config),
            store: Arc::new(RwLock::new(store)),
            metrics: Arc::new(RuntimeMetrics::default()),
            broadcast_tx,
            patch_tx,
            upstream_tx: Arc::new(RwLock::new(None)),
            pending: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    pub fn subscribe_patches(&self) -> broadcast::Receiver<DesktopPatch> {
        self.patch_tx.subscribe()
    }

    pub fn config(&self) -> &DesktopConfig {
        &self.config
    }

    pub fn metrics(&self) -> &RuntimeMetrics {
        &self.metrics
    }

    pub fn next_request_id(&self) -> String {
        self.metrics.next_internal_id()
    }

    pub fn subscribe(&self) -> broadcast::Receiver<String> {
        self.broadcast_tx.subscribe()
    }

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
            let (tx, mut rx) = mpsc::channel::<JsonRpcRequest>(UPSTREAM_QUEUE_CAPACITY);
            {
                let mut guard = app.upstream_tx.write().await;
                *guard = Some(tx);
            }
            {
                let mut store = app.store.write().await;
                store.set_harness_status(HarnessConnectionState::Connected, None);
            }
            app.broadcast_status().await;
            let _ = app.refresh_from_harness().await;
            let mut events = runtime2.subscribe();
            let dispatch_app = app.clone();
            let dispatch_runtime = Arc::clone(&runtime2);
            tokio::spawn(async move {
                while let Some(req) = rx.recv().await {
                    let method = req.method.clone();
                    let resp = dispatch_request(&dispatch_runtime, req);
                    dispatch_app.apply_rpc_response(&method, &resp).await;
                    let _ = dispatch_app.handle_rpc_message(resp).await;
                }
            });
            loop {
                match events.recv().await {
                    Ok(event) => {
                        app.apply_harness_event_direct(event).await;
                    }
                    Err(broadcast::error::RecvError::Lagged(n)) => {
                        debug!(skipped = n, "embedded harness events lagged");
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        });
        Ok(embedded)
    }

    async fn handle_rpc_message(&self, resp: JsonRpcResponse) -> Result<(), DesktopError> {
        if let Some(ref id) = resp.id {
            let waiter = { self.pending.write().await.remove(id.as_str()) };
            if let Some(tx) = waiter {
                let _ = tx.send(resp);
            }
        }
        Ok(())
    }

    async fn apply_harness_event_direct(&self, event: HarnessEvent) {
        {
            let mut store = self.store.write().await;
            store.apply_harness_event(&event);
        }
        if let HarnessEvent::TextDelta {
            thread_id,
            turn_id,
            item_id,
            delta,
        } = &event
        {
            let _ = self.patch_tx.send(DesktopPatch::AppendDelta {
                thread_id: thread_id.as_str().to_owned(),
                turn_id: turn_id.as_str().to_owned(),
                item_id: item_id.as_str().to_owned(),
                delta: delta.clone(),
            });
            return;
        }
        self.broadcast_notification("desktop/snapshot", json!(null));
    }

    pub async fn health(&self) -> HealthResponse {
        let store = self.store.read().await;
        HealthResponse {
            status: "ok".to_owned(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            harness_url: store.harness_url.clone(),
            harness_connected: store.harness_status == HarnessConnectionState::Connected,
            harness_status: store.harness_status,
            last_error: store.last_error.clone(),
            workspace: store.workspace.clone(),
            uptime_secs: self.metrics.uptime_secs(),
        }
    }

    pub async fn snapshot(&self) -> StudioSnapshot {
        self.store.read().await.snapshot()
    }

    pub fn broadcast_notification(&self, method: &str, params: serde_json::Value) {
        let notif = JsonRpcNotification::new(method, Some(params));
        if let Ok(serialized) = serde_json::to_string(&notif) {
            let _ = self.broadcast_tx.send(serialized);
        }
    }

    pub async fn broadcast_status(&self) {
        let (status, last_error, harness_url) = {
            let store = self.store.read().await;
            (
                store.harness_status,
                store.last_error.clone(),
                store.harness_url.clone(),
            )
        };
        self.broadcast_notification(
            "desktop/status",
            json!({
                "harness_url": harness_url,
                "harness_connected": status == HarnessConnectionState::Connected,
                "harness_status": status,
                "last_error": last_error,
            }),
        );
    }

    pub async fn forward_request(
        &self,
        request: JsonRpcRequest,
    ) -> Result<JsonRpcResponse, DesktopError> {
        let sender = { self.upstream_tx.read().await.clone() };
        let Some(tx) = sender else {
            let reason = {
                self.store
                    .read()
                    .await
                    .last_error
                    .clone()
                    .unwrap_or_else(|| "no active upstream connection".to_owned())
            };
            return Err(DesktopError::HarnessDisconnected {
                url: self.config.harness_url.clone(),
                reason,
            });
        };

        let method = request.method.clone();
        let req_key = request.id.as_str().to_owned();
        let (resp_tx, resp_rx) = oneshot::channel();

        {
            let mut pending = self.pending.write().await;
            pending.insert(req_key.clone(), resp_tx);
        }

        if tx.send(request).await.is_err() {
            let mut pending = self.pending.write().await;
            pending.remove(&req_key);
            return Err(DesktopError::HarnessDisconnected {
                url: self.config.harness_url.clone(),
                reason: "upstream send channel closed".to_owned(),
            });
        }

        match tokio::time::timeout(REQUEST_TIMEOUT, resp_rx).await {
            Ok(Ok(response)) => {
                self.apply_rpc_response(&method, &response).await;
                Ok(response)
            }
            Ok(Err(_)) => Err(DesktopError::HarnessDisconnected {
                url: self.config.harness_url.clone(),
                reason: "upstream connection closed before response arrived".to_owned(),
            }),
            Err(_) => {
                let mut pending = self.pending.write().await;
                pending.remove(&req_key);
                Err(DesktopError::UpstreamTimeout { method })
            }
        }
    }

    pub async fn forward_typed<P, R>(&self, method: &str, params: &P) -> Result<R, DesktopError>
    where
        P: serde::Serialize + Sync,
        R: serde::de::DeserializeOwned,
    {
        let request =
            JsonRpcRequest::typed(RequestId::new(self.next_request_id()), method, params)?;
        let response = self.forward_request(request).await?;
        if let Some(error) = response.error {
            return Err(DesktopError::Rpc {
                method: method.to_owned(),
                message: error.message,
            });
        }
        let value = response.result.ok_or_else(|| DesktopError::Rpc {
            method: method.to_owned(),
            message: "agent-harness returned an empty result payload".to_owned(),
        })?;
        serde_json::from_value(value).map_err(DesktopError::from)
    }

    pub fn spawn_upstream_bridge(&self, mut shutdown_rx: watch::Receiver<bool>) {
        if self.config.is_embedded() {
            let _ = self.boot_embedded_harness(self.config.workspace.as_deref());
            tokio::spawn(async move {
                let _ = shutdown_rx.changed().await;
                info!("embedded harness bridge stopped (shutdown)");
            });
            return;
        }
        let app = self.clone();
        tokio::spawn(async move {
            let mut delay = INITIAL_RECONNECT_DELAY;
            loop {
                if *shutdown_rx.borrow() {
                    break;
                }

                {
                    let mut store = app.store.write().await;
                    store.set_harness_status(
                        HarnessConnectionState::Connecting,
                        Some(format!("Connecting to {}", app.config.harness_url)),
                    );
                }
                app.broadcast_status().await;
                let _ = app.refresh_from_harness().await;

                match tokio_tungstenite::connect_async(&app.config.harness_url).await {
                    Ok((ws_stream, _)) => {
                        info!(url = %app.config.harness_url, "connected to agent-harness");
                        delay = INITIAL_RECONNECT_DELAY;
                        app.run_connected_session(ws_stream, &mut shutdown_rx).await;
                    }
                    Err(err) => {
                        let msg = format!("unable to reach agent-harness: {err}");
                        debug!(url = %app.config.harness_url, error = %err, "harness connect failed");
                        {
                            let mut store = app.store.write().await;
                            store.set_harness_status(
                                HarnessConnectionState::Disconnected,
                                Some(msg),
                            );
                        }
                        app.broadcast_status().await;
                        let _ = app.refresh_from_harness().await;
                    }
                }

                if *shutdown_rx.borrow() {
                    break;
                }

                tokio::select! {
                    () = tokio::time::sleep(delay) => {
                        delay = (delay * 2).min(MAX_RECONNECT_DELAY);
                    }
                    changed = shutdown_rx.changed() => {
                        if changed.is_err() || *shutdown_rx.borrow() {
                            break;
                        }
                    }
                }
            }
            info!("upstream harness bridge stopped");
        });
    }

    async fn run_connected_session<S>(
        &self,
        ws_stream: tokio_tungstenite::WebSocketStream<S>,
        shutdown_rx: &mut watch::Receiver<bool>,
    ) where
        S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
    {
        let (mut ws_write, mut ws_read) = ws_stream.split();
        let (tx, mut rx) = mpsc::channel::<JsonRpcRequest>(UPSTREAM_QUEUE_CAPACITY);

        {
            let mut guard = self.upstream_tx.write().await;
            *guard = Some(tx);
        }
        {
            let mut store = self.store.write().await;
            store.set_harness_status(HarnessConnectionState::Connected, None);
        }
        self.broadcast_status().await;

        let hydration = self.clone();
        tokio::spawn(async move {
            if let Err(err) = hydration.refresh_from_harness().await {
                warn!(error = %err, "initial harness refresh failed");
            }
        });

        let mut disconnect_reason = "agent-harness closed the connection".to_owned();

        loop {
            tokio::select! {
                outbound = rx.recv() => {
                    let Some(req) = outbound else {
                        break;
                    };
                    match serde_json::to_string(&req) {
                        Ok(payload) => {
                            if let Err(err) = ws_write.send(WsMessage::Text(payload.into())).await {
                                disconnect_reason = format!("failed sending to agent-harness: {err}");
                                break;
                            }
                        }
                        Err(err) => {
                            warn!(error = %err, "failed to serialize outbound JSON-RPC request");
                        }
                    }
                }
                inbound = ws_read.next() => {
                    match inbound {
                        Some(Ok(WsMessage::Text(text))) => {
                            self.handle_upstream_text(&text).await;
                        }
                        Some(Ok(WsMessage::Ping(payload))) => {
                            let _ = ws_write.send(WsMessage::Pong(payload)).await;
                        }
                        Some(Ok(WsMessage::Close(_))) | None => {
                            break;
                        }
                        Some(Ok(_)) => {}
                        Some(Err(err)) => {
                            disconnect_reason = format!("agent-harness read error: {err}");
                            break;
                        }
                    }
                }
                changed = shutdown_rx.changed() => {
                    if changed.is_err() || *shutdown_rx.borrow() {
                        let _ = ws_write.close().await;
                        "desktop client shutting down".clone_into(&mut disconnect_reason);
                        break;
                    }
                }
            }
        }

        {
            let mut guard = self.upstream_tx.write().await;
            *guard = None;
        }
        {
            let mut pending = self.pending.write().await;
            pending.clear();
        }
        {
            let mut store = self.store.write().await;
            store.set_harness_status(
                HarnessConnectionState::Disconnected,
                Some(disconnect_reason),
            );
        }
        self.broadcast_status().await;
    }

    async fn handle_upstream_text(&self, text: &str) {
        let message: RpcMessage = match serde_json::from_str(text) {
            Ok(msg) => msg,
            Err(err) => {
                warn!(error = %err, "ignoring malformed JSON-RPC frame from agent-harness");
                return;
            }
        };

        match message {
            RpcMessage::Response(resp) => {
                if let Some(ref id) = resp.id {
                    let waiter = { self.pending.write().await.remove(id.as_str()) };
                    if let Some(tx) = waiter {
                        let _ = tx.send(resp);
                    }
                }
            }
            RpcMessage::Notification(notif) => {
                if notif.method == names::HARNESS_EVENT
                    && let Some(params) = notif.params.as_ref()
                    && let Ok(event) = serde_json::from_value::<HarnessEvent>(params.clone())
                {
                    let mut store = self.store.write().await;
                    store.apply_harness_event(&event);
                }
                let _ = self.broadcast_tx.send(text.to_owned());
            }
            RpcMessage::Request(_) => {
                let _ = self.broadcast_tx.send(text.to_owned());
            }
            _ => {}
        }
    }

    pub async fn refresh_from_harness(&self) -> Result<(), DesktopError> {
        let threads = self
            .request_typed(names::THREAD_LIST, &ThreadListParams::default())
            .await;
        let connectors = self
            .request_typed(names::CONNECTOR_STATUS, &ConnectorStatusParams::default())
            .await;
        let servers = self
            .request_typed(
                names::MCP_LIST,
                &McpListParams {
                    include_disabled: true,
                },
            )
            .await;
        let hierarchy = self
            .request_typed(
                names::HIERARCHY_SNAPSHOT,
                &HierarchySnapshotParams::default(),
            )
            .await;

        threads.and(connectors).and(servers).and(hierarchy)?;
        self.broadcast_status().await;
        Ok(())
    }

    async fn request_typed<P: serde::Serialize>(
        &self,
        method: &'static str,
        params: &P,
    ) -> Result<(), DesktopError> {
        let request = JsonRpcRequest::typed(
            RequestId::new(self.metrics.next_internal_id()),
            method,
            params,
        )?;
        let response = self.forward_request(request).await?;
        if let Some(error) = response.error {
            return Err(DesktopError::Rpc {
                method: method.to_owned(),
                message: error.message,
            });
        }
        Ok(())
    }

    async fn apply_rpc_response(&self, method: &str, response: &JsonRpcResponse) {
        let Some(result) = response.result.as_ref() else {
            return;
        };

        {
            let mut store = self.store.write().await;
            match method {
                names::THREAD_LIST => {
                    if let Ok(parsed) = serde_json::from_value::<ThreadListResult>(result.clone()) {
                        store.merge_thread_summaries(parsed.threads);
                    }
                }
                names::THREAD_CREATE => {
                    if let Ok(parsed) = serde_json::from_value::<ThreadCreateResult>(result.clone())
                    {
                        store.merge_thread_summaries(vec![parsed.thread]);
                    }
                }
                names::THREAD_FORK => {
                    if let Ok(parsed) = serde_json::from_value::<ThreadForkResult>(result.clone()) {
                        store.upsert_thread_info(&parsed.thread);
                    }
                }
                names::THREAD_SET_MODEL => {
                    if let Ok(parsed) =
                        serde_json::from_value::<ThreadSetModelResult>(result.clone())
                    {
                        store.apply_thread_model_state(
                            &parsed.thread_id,
                            parsed.active_model,
                            parsed.pending_model,
                            Utc::now(),
                        );
                    }
                }
                names::THREAD_REWIND => {
                    if let Ok(parsed) = serde_json::from_value::<ThreadRewindResult>(result.clone())
                    {
                        store.apply_thread_rewound(
                            &parsed.thread_id,
                            parsed.frame_id,
                            parsed.restored_files,
                            parsed.truncated_frames,
                            Utc::now(),
                        );
                    }
                }
                names::CONNECTOR_STATUS => {
                    if let Ok(parsed) =
                        serde_json::from_value::<ConnectorStatusResult>(result.clone())
                    {
                        store.set_connectors(parsed.connectors);
                    }
                }
                names::MCP_LIST => {
                    if let Ok(parsed) = serde_json::from_value::<McpListResult>(result.clone()) {
                        store.set_mcp_servers(parsed.servers);
                    }
                }
                names::MCP_ADD => {
                    if let Ok(parsed) = serde_json::from_value::<McpAddResult>(result.clone()) {
                        store.set_mcp_servers(parsed.servers);
                    }
                }
                names::MCP_REMOVE => {
                    if let Ok(parsed) = serde_json::from_value::<McpRemoveResult>(result.clone()) {
                        store.set_mcp_servers(parsed.servers);
                    }
                }
                names::MCP_TOGGLE => {
                    if let Ok(parsed) = serde_json::from_value::<McpToggleResult>(result.clone()) {
                        store.upsert_mcp_server(parsed.server);
                    }
                }
                names::HIERARCHY_SNAPSHOT => {
                    if let Ok(parsed) =
                        serde_json::from_value::<HierarchySnapshotResult>(result.clone())
                    {
                        store.set_hierarchy(parsed);
                    }
                }
                _ => {}
            }
        }

        self.broadcast_notification("desktop/snapshot", json!(null));
    }
}
