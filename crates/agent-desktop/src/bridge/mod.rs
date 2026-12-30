mod freebuff_pty;
pub mod provider;
mod reboot_gate;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use self::reboot_gate::{McpRebootQueue, RebootGate};
use agent_control::{AutoQueueConfig, AutoQueueWorker, ControlConfig, MasterController};
use agent_core::{
    BoardStore, ContextCompactor, CredentialStore, HierarchyStore, JsonlSessionStore, LlmProvider,
    MemoryStore, ProfileBudgetStore, ProfileManager, ScheduleStore, ToolRegistry,
};
use agent_harness::{
    ApprovalBroker, HarnessConfig, HarnessRuntime, PolicyEngine, SandboxPolicy,
    dispatch_request_async,
};
use agent_protocol::methods::names;
use agent_protocol::{
    ConnectorStatusParams, ConnectorStatusResult, ExecutionBackendConfig, HarnessEvent,
    HierarchySnapshotParams, HierarchySnapshotResult, JsonRpcError, JsonRpcNotification,
    JsonRpcRequest, JsonRpcResponse, McpAddResult, McpListParams, McpListResult, McpRemoveResult,
    McpServerConfig, McpToggleResult, PolicySetAccessModeResult, RequestId, RpcMessage,
    ThreadCreateResult, ThreadForkResult, ThreadId, ThreadListParams, ThreadListResult,
    ThreadRewindResult, ThreadSetModelResult, TurnId,
};
use agent_swarm::{
    AgentRole, AgentScope, SubAgentTask, SwarmBudget, SwarmCoordinator, SwarmLimits, SwarmPlan,
    WriterLocks, register_deferred_swarm_tools,
};
use agent_tools::{
    DynamicBackend, ExecutionBackend, LocalBackend, McpManager, register_board_tools,
    register_builtin_tools_with_backend,
};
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

pub const SWARM_PROGRESS_METHOD: &str = "swarm/progress";

pub const HARNESS_DISCONNECTED_CODE: i32 = -32001;

pub const UPSTREAM_TIMEOUT_CODE: i32 = -32002;

const BROADCAST_CAPACITY: usize = 256;
const UPSTREAM_QUEUE_CAPACITY: usize = 128;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const INITIAL_RECONNECT_DELAY: Duration = Duration::from_secs(1);
const MAX_RECONNECT_DELAY: Duration = Duration::from_secs(5);
const MCP_SERVER_DISCOVERY_TIMEOUT: Duration = Duration::from_secs(8);
const EMBEDDED_IDLE_POLL: Duration = Duration::from_millis(500);
const EMBEDDED_RECONNECT_WAIT: Duration = Duration::from_secs(300);
const REBOOT_IN_PROGRESS_MESSAGE: &str =
    "The embedded harness is reloading MCP servers; retry in a moment.";

fn runtime_limits_provider(
    runtime: &Arc<HarnessRuntime>,
) -> Arc<dyn Fn() -> SwarmLimits + Send + Sync> {
    let runtime = Arc::clone(runtime);
    Arc::new(move || {
        let config = runtime.swarm_config();
        SwarmLimits {
            max_tokens_per_agent: config.max_tokens_per_agent,
            ..SwarmLimits::default()
        }
    })
}

type PendingMap = HashMap<String, oneshot::Sender<JsonRpcResponse>>;

#[derive(Debug, Clone, serde::Deserialize)]
struct SwarmRunRequest {
    goal: Option<String>,
    objective: Option<String>,
    thread_id: Option<String>,
    session_id: Option<String>,
    workspace: Option<String>,
    model: Option<String>,
    max_explorers: Option<usize>,
    max_agents: Option<usize>,
}

#[derive(Debug)]
pub struct EmbeddedHarness {
    pub runtime: Arc<HarnessRuntime>,
}

pub fn embedded_provider() -> Arc<dyn LlmProvider> {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let store = CredentialStore::default_store()
        .unwrap_or_else(|_| CredentialStore::new(cwd.join(".darkhorse").join("credentials.json")));
    provider::embedded_provider_with_store(store, cwd)
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[non_exhaustive]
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
    harness_event_tx: broadcast::Sender<HarnessEvent>,
    patch_tx: broadcast::Sender<DesktopPatch>,
    upstream_tx: Arc<RwLock<Option<mpsc::Sender<JsonRpcRequest>>>>,
    pending: Arc<RwLock<PendingMap>>,
    embedded_runtime: Arc<RwLock<Option<Arc<HarnessRuntime>>>>,
    embedded_workspace: Arc<RwLock<Option<PathBuf>>>,
    swarm_writer_locks: WriterLocks,
    shell_backend: Arc<DynamicBackend>,
    schedule_cancel: Arc<RwLock<Option<watch::Sender<bool>>>>,
    event_loop_cancel: Arc<RwLock<Option<watch::Sender<bool>>>>,
    auto_queue_cancel: Arc<std::sync::Mutex<Option<watch::Sender<bool>>>>,
    embedded_boot_lock: Arc<tokio::sync::Mutex<()>>,
    reboot_gate: Arc<RebootGate>,
    mcp_reboot_queue: Arc<McpRebootQueue>,
}

impl DesktopApp {
    pub fn new(config: DesktopConfig) -> Self {
        let store = StudioStore::new(&config);
        let (broadcast_tx, _) = broadcast::channel(BROADCAST_CAPACITY);
        let (harness_event_tx, _) = broadcast::channel(BROADCAST_CAPACITY);
        let (patch_tx, _) = broadcast::channel(BROADCAST_CAPACITY);
        Self {
            config: Arc::new(config),
            store: Arc::new(RwLock::new(store)),
            metrics: Arc::new(RuntimeMetrics::default()),
            broadcast_tx,
            harness_event_tx,
            patch_tx,
            upstream_tx: Arc::new(RwLock::new(None)),
            pending: Arc::new(RwLock::new(HashMap::new())),
            embedded_runtime: Arc::new(RwLock::new(None)),
            embedded_workspace: Arc::new(RwLock::new(None)),
            swarm_writer_locks: WriterLocks::default(),
            shell_backend: Arc::new(DynamicBackend::new(Arc::new(LocalBackend))),
            schedule_cancel: Arc::new(RwLock::new(None)),
            event_loop_cancel: Arc::new(RwLock::new(None)),
            auto_queue_cancel: Arc::new(std::sync::Mutex::new(None)),
            embedded_boot_lock: Arc::new(tokio::sync::Mutex::new(())),
            reboot_gate: Arc::new(RebootGate::default()),
            mcp_reboot_queue: Arc::new(McpRebootQueue::default()),
        }
    }

    pub fn subscribe_harness_events(&self) -> broadcast::Receiver<HarnessEvent> {
        self.harness_event_tx.subscribe()
    }

    pub fn stop_auto_queue(&self) {
        if let Ok(mut guard) = self.auto_queue_cancel.lock()
            && let Some(tx) = guard.take()
        {
            let _ = tx.send(true);
        }
    }

    pub fn apply_execution_backend(
        &self,
        backend: &ExecutionBackendConfig,
    ) -> Result<(), DesktopError> {
        self.shell_backend
            .set_config(backend)
            .map_err(|err| DesktopError::Rpc {
                method: "profile/set_execution_backend".to_owned(),
                message: err.to_string(),
            })
    }

    pub async fn has_active_turns(&self) -> bool {
        self.embedded_runtime
            .read()
            .await
            .as_ref()
            .is_some_and(|rt| rt.has_active_turns())
    }

    pub async fn ensure_idle_for_profile_switch(&self) -> Result<(), DesktopError> {
        if self.reboot_gate.is_booting() || self.embedded_busy().await {
            return Err(profile_switch_busy_error());
        }
        Ok(())
    }

    pub async fn rebind_embedded_profile(&self) -> Result<(), DesktopError> {
        let _boot = self.embedded_boot_lock.lock().await;
        self.reboot_gate.set_booting(true);
        let outcome = async {
            if self.embedded_busy().await {
                return Err(profile_switch_busy_error());
            }
            if self.embedded_runtime.read().await.is_none() {
                return Ok(());
            }
            let ws = self.embedded_workspace.read().await.clone();
            self.boot_embedded_unlocked(ws.as_deref()).await
        }
        .await;
        self.reboot_gate.set_booting(false);
        outcome
    }

    pub fn subscribe_patches(&self) -> broadcast::Receiver<DesktopPatch> {
        self.patch_tx.subscribe()
    }

    pub fn config(&self) -> &DesktopConfig {
        &self.config
    }

    pub fn thread_session_path(&self, thread_id: &ThreadId) -> PathBuf {
        let workspace_dir = self
            .config
            .workspace
            .clone()
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
        JsonlSessionStore::new(workspace_dir.join(".darkhorse").join("sessions"))
            .thread_path(thread_id)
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

    /// Boots the in-process harness; enabled MCP servers are discovered before its registry is built.
    pub async fn boot_embedded_harness_async(
        &self,
        workspace: Option<&std::path::Path>,
    ) -> Result<(), DesktopError> {
        let _boot = self.embedded_boot_lock.lock().await;
        self.reboot_gate.set_booting(true);
        let outcome = self.boot_embedded_unlocked(workspace).await;
        self.reboot_gate.set_booting(false);
        outcome
    }

    /// Requires `embedded_boot_lock`; the caller owns the booting flag.
    async fn boot_embedded_unlocked(
        &self,
        workspace: Option<&std::path::Path>,
    ) -> Result<(), DesktopError> {
        let workspace_dir = workspace
            .map(std::path::Path::to_path_buf)
            .or_else(|| self.config.workspace.clone())
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
        let cred_store = embedded_credential_store(&workspace_dir);
        let mcp_servers = mcp_config_path(&cred_store)
            .map_or_else(Vec::new, |path| load_mcp_server_configs(&path));
        let mcp_tools = discover_mcp_tools(&mcp_servers, cred_store.clone()).await;
        let (_embedded, ready_rx) =
            self.boot_embedded_harness_inner(workspace_dir, cred_store, mcp_servers, &mcp_tools)?;
        let _ = ready_rx.await;
        Ok(())
    }

    #[allow(clippy::too_many_lines)]
    fn boot_embedded_harness_inner(
        &self,
        workspace_dir: PathBuf,
        cred_store: CredentialStore,
        mcp_servers: Vec<McpServerConfig>,
        mcp_tools: &ToolRegistry,
    ) -> Result<(EmbeddedHarness, oneshot::Receiver<()>), DesktopError> {
        let profile_mgr = ProfileManager::default_home();
        let profile_paths = profile_mgr
            .resolve_profile(None)
            .map_err(|err| DesktopError::Rpc {
                method: "profile/resolve".to_owned(),
                message: err.to_string(),
            })?;
        let profile_cfg = profile_paths.load_config().unwrap_or_default();
        if let Err(err) = self
            .shell_backend
            .set_config(&profile_cfg.execution_backend)
        {
            warn!(error = %err, "failed to activate profile execution backend; keeping local backend");
        }
        let hierarchy_store =
            HierarchyStore::new(workspace_dir.join(".darkhorse").join("projects"));
        let mut registry = ToolRegistry::new();
        let backend_dyn: Arc<dyn ExecutionBackend> = self.shell_backend.clone();
        register_builtin_tools_with_backend(&mut registry, Some(backend_dyn));
        let board_store = Arc::new(BoardStore::from_hierarchy(&hierarchy_store));
        register_board_tools(&mut registry, Arc::clone(&board_store));
        for name in mcp_tools.names() {
            if let Some(tool) = mcp_tools.get(&name) {
                registry.register(tool);
            }
        }
        let worker_registry = Arc::new(registry.clone());
        let swarm_slot = Arc::new(std::sync::OnceLock::new());
        register_deferred_swarm_tools(&mut registry, Arc::clone(&swarm_slot));
        let shared_registry = Arc::new(registry);
        let policy = Arc::new(
            PolicyEngine::new(SandboxPolicy::workspace_default(workspace_dir.clone())).map_err(
                |err| DesktopError::Rpc {
                    method: "policy/new".to_owned(),
                    message: err.to_string(),
                },
            )?,
        );
        let approvals = Arc::new(ApprovalBroker::default());
        let sessions = JsonlSessionStore::new(profile_paths.sessions_dir());
        let memory = MemoryStore::new(
            profile_paths.memory_dir(),
            Some(profile_paths.memory_dir().join("project")),
        );
        let schedules = Arc::new(ScheduleStore::new(profile_paths.schedules_toml()));
        let budget = Arc::new(ProfileBudgetStore::new(
            profile_paths.budget_db(),
            profile_cfg.daily_max_tokens,
            profile_cfg.daily_max_usd,
        ));
        let shared_workspace = Arc::new(std::sync::RwLock::new(workspace_dir.clone()));
        let provider_arc = provider::embedded_provider_with_shared_workspace(
            cred_store.clone(),
            Arc::clone(&shared_workspace),
        );
        let auto_model = provider::resolve_default_configured_model(&cred_store);
        let runtime = Arc::new(
            HarnessRuntime::new(
                Arc::clone(&provider_arc),
                Arc::clone(&shared_registry),
                Arc::clone(&policy),
                Arc::clone(&approvals),
                sessions,
                ContextCompactor::new(1_000_000, 12),
                HarnessConfig::new(workspace_dir.clone(), auto_model.clone()),
            )
            .with_memory_store(memory)
            .with_schedule_store(schedules)
            .with_profile_budget_store(Arc::clone(&budget))
            .with_board_store(Arc::clone(&board_store))
            .with_hierarchy_store(hierarchy_store.clone())
            .with_mcp_servers(mcp_servers)
            .with_auth_resolver(Arc::new(agent_core::AuthResolver::new(
                cred_store,
                agent_core::AuthOverrides::default(),
            ))),
        );
        let mut events = runtime.subscribe();
        let team_coordinator = SwarmCoordinator::new(
            Arc::clone(&provider_arc),
            Arc::clone(&worker_registry),
            Arc::clone(&policy),
            Arc::clone(&approvals),
            runtime.event_sender().clone(),
            auto_model.clone(),
        )
        .with_budget_store(Arc::clone(runtime.budgets()))
        .with_profile_budget_store(Arc::clone(&budget))
        .with_hook_gate(runtime.hook_gate())
        .with_access_mode_provider({
            let rt_access = Arc::clone(&runtime);
            Arc::new(move || rt_access.access_mode())
        })
        .with_budget_provider({
            let rt_budget = Arc::clone(&runtime);
            Arc::new(move || {
                let cfg = rt_budget.swarm_config();
                SwarmBudget {
                    max_concurrency: cfg.max_concurrency,
                    max_steps_per_agent: cfg.max_steps_per_agent,
                    max_total_tokens: cfg.max_total_tokens,
                    timeout_ms: cfg.timeout_ms,
                }
            })
        })
        .with_limits_provider(runtime_limits_provider(&runtime))
        .with_shared_writer_locks(self.swarm_writer_locks.clone())
        .with_context_window_provider({
            let rt_window = Arc::clone(&runtime);
            Arc::new(move |thread_id: &ThreadId| rt_window.context_window_override(thread_id))
        });
        let _ = swarm_slot.set(team_coordinator);
        if let Err(err) = runtime.recover_incomplete_turns() {
            warn!(error = %err, "embedded harness recovery failed");
        }
        let (sched_cancel, _sched_handle) = runtime.spawn_schedule_loop(30_000);
        let (loop_cancel_tx, mut loop_cancel_rx) = watch::channel(false);
        let (ready_tx, ready_rx) = oneshot::channel::<()>();
        self.stop_auto_queue();
        let (aq_cancel_tx, aq_cancel_rx) = watch::channel(false);
        if let Ok(mut guard) = self.auto_queue_cancel.lock() {
            *guard = Some(aq_cancel_tx);
        }
        let auto_coordinator = SwarmCoordinator::new(
            provider_arc,
            worker_registry,
            policy,
            approvals,
            runtime.event_sender().clone(),
            auto_model.clone(),
        )
        .with_budget_store(Arc::clone(runtime.budgets()))
        .with_profile_budget_store(Arc::clone(&budget))
        .with_hook_gate(runtime.hook_gate())
        .with_access_mode_provider({
            let rt_access = Arc::clone(&runtime);
            Arc::new(move || rt_access.access_mode())
        })
        .with_budget_provider({
            let rt_budget = Arc::clone(&runtime);
            Arc::new(move || {
                let cfg = rt_budget.swarm_config();
                SwarmBudget {
                    max_concurrency: cfg.max_concurrency,
                    max_steps_per_agent: cfg.max_steps_per_agent,
                    max_total_tokens: cfg.max_total_tokens,
                    timeout_ms: cfg.timeout_ms,
                }
            })
        })
        .with_limits_provider(runtime_limits_provider(&runtime))
        .with_shared_writer_locks(self.swarm_writer_locks.clone())
        .with_context_window_provider({
            let rt_window = Arc::clone(&runtime);
            Arc::new(move |thread_id: &ThreadId| rt_window.context_window_override(thread_id))
        });
        let auto_controller = Arc::new(MasterController::new(
            hierarchy_store,
            auto_coordinator,
            runtime.event_sender().clone(),
            workspace_dir.clone(),
            ControlConfig::new(auto_model, &workspace_dir),
        ));
        let auto_worker = AutoQueueWorker::new(
            auto_controller,
            board_store,
            runtime.event_sender().clone(),
            AutoQueueConfig::default(),
        )
        .with_budget_store(Arc::clone(runtime.budgets()));
        tokio::spawn(async move {
            auto_worker.run_loop_all(aq_cancel_rx).await;
        });
        let embedded = EmbeddedHarness {
            runtime: Arc::clone(&runtime),
        };
        let app = self.clone();
        let runtime2 = Arc::clone(&embedded.runtime);
        let ws_saved = workspace_dir;
        tokio::spawn(async move {
            if let Some(prev) = app.schedule_cancel.write().await.replace(sched_cancel) {
                let _ = prev.send(true);
            }
            if let Some(prev) = app.event_loop_cancel.write().await.replace(loop_cancel_tx) {
                let _ = prev.send(true);
            }
            *app.embedded_runtime.write().await = Some(Arc::clone(&runtime2));
            *app.embedded_workspace.write().await = Some(ws_saved);
            let (tx, mut rx) = mpsc::channel::<JsonRpcRequest>(UPSTREAM_QUEUE_CAPACITY);
            {
                let mut guard = app.upstream_tx.write().await;
                *guard = Some(tx);
            }
            {
                let mut store = app.store.write().await;
                store.set_harness_status(HarnessConnectionState::Connected, None);
            }
            let _ = ready_tx.send(());
            let dispatch_app = app.clone();
            let dispatch_runtime = Arc::clone(&runtime2);
            let dispatch_workspace = Arc::clone(&shared_workspace);
            tokio::spawn(async move {
                while let Some(req) = rx.recv().await {
                    let app_clone = dispatch_app.clone();
                    let rt_clone = Arc::clone(&dispatch_runtime);
                    let ws_clone = Arc::clone(&dispatch_workspace);
                    tokio::spawn(async move {
                        let method = req.method.clone();
                        if let Some(params) = req.params.as_ref() {
                            let resolved_ws = if method == names::THREAD_CREATE {
                                params
                                    .get("workspace_dir")
                                    .and_then(serde_json::Value::as_str)
                                    .map(PathBuf::from)
                                    .filter(|p| p.is_dir())
                            } else if method == names::TURN_START || method == names::GOAL_START {
                                params
                                    .get("thread_id")
                                    .and_then(serde_json::Value::as_str)
                                    .map(|tid| {
                                        rt_clone.resolve_thread_workspace(&ThreadId::new(tid))
                                    })
                                    .filter(|p| p.is_dir())
                            } else {
                                None
                            };
                            if let Some(dir) = resolved_ws
                                && let Ok(mut guard) = ws_clone.write()
                            {
                                *guard = dir;
                            }
                        }
                        let resp = if method == names::SWARM_RUN {
                            app_clone.handle_swarm_run(&rt_clone, &req)
                        } else if is_run_start(&method) && app_clone.reboot_gate.is_booting() {
                            JsonRpcResponse::err(
                                Some(req.id.clone()),
                                JsonRpcError::internal_error(REBOOT_IN_PROGRESS_MESSAGE.to_owned()),
                            )
                        } else {
                            dispatch_request_async(&rt_clone, req).await
                        };
                        let reconnect_mcp = is_mcp_mutation(&method) && resp.error.is_none();
                        app_clone.apply_rpc_response(&method, &resp).await;
                        let _ = app_clone.handle_rpc_message(resp).await;
                        if reconnect_mcp {
                            app_clone.schedule_embedded_mcp_reconnect();
                        }
                    });
                }
            });
            app.broadcast_status().await;
            let _ = app.refresh_threads_fast(&runtime2).await;
            let bg_app = app.clone();
            tokio::spawn(async move {
                let _ = bg_app.refresh_connectors_and_mcp().await;
            });
            loop {
                tokio::select! {
                    _ = loop_cancel_rx.changed() => {
                        if *loop_cancel_rx.borrow() {
                            break;
                        }
                    }
                    ev = events.recv() => {
                        match ev {
                            Ok(event @ HarnessEvent::SwarmProgress { .. }) => {
                                app.apply_swarm_progress(&event).await;
                            }
                            Ok(event) => {
                                app.apply_harness_event_direct(event).await;
                            }
                            Err(broadcast::error::RecvError::Lagged(n)) => {
                                warn!(skipped = n, "embedded harness events lagged; progress was dropped");
                            }
                            Err(broadcast::error::RecvError::Closed) => break,
                        }
                    }
                }
            }
        });
        Ok((embedded, ready_rx))
    }

    async fn apply_swarm_progress(&self, event: &HarnessEvent) {
        if let HarnessEvent::SwarmProgress {
            thread_id,
            turn_id,
            sub_agent_id,
            role,
            status,
            message,
        } = event
        {
            self.broadcast_notification(
                SWARM_PROGRESS_METHOD,
                json!({
                    "thread_id": thread_id,
                    "turn_id": turn_id,
                    "sub_agent_id": sub_agent_id,
                    "role": role,
                    "status": status,
                    "message": message,
                }),
            );
        }
        self.apply_harness_event_direct(event.clone()).await;
    }

    fn schedule_embedded_mcp_reconnect(&self) {
        if !self.mcp_reboot_queue.request() {
            return;
        }
        let app = self.clone();
        tokio::spawn(async move {
            app.run_embedded_mcp_reconnect_worker().await;
        });
    }

    async fn run_embedded_mcp_reconnect_worker(&self) {
        loop {
            if !self.mcp_reboot_queue.take() {
                if self.mcp_reboot_queue.release() {
                    continue;
                }
                return;
            }
            self.reconnect_embedded_mcp().await;
        }
    }

    /// Waits for a quiet runtime and retries failed boots; a long turn only delays the reboot.
    async fn reconnect_embedded_mcp(&self) {
        if self.embedded_runtime.read().await.is_none() {
            return;
        }
        let started = Instant::now();
        let mut pending_noted = false;
        loop {
            if !self.embedded_busy().await {
                match self.reboot_embedded_if_idle().await {
                    Ok(true) => return,
                    Ok(false) => {}
                    Err(err) => {
                        if !pending_noted {
                            pending_noted = true;
                            warn!(error = %err, "embedded harness MCP reconnect failed; retrying");
                            self.note_mcp_reboot_pending().await;
                        }
                    }
                }
            }
            if !pending_noted && started.elapsed() >= EMBEDDED_RECONNECT_WAIT {
                pending_noted = true;
                warn!("MCP change saved; embedded harness reboot is waiting for running turns");
                self.note_mcp_reboot_pending().await;
            }
            tokio::time::sleep(EMBEDDED_IDLE_POLL).await;
        }
    }

    async fn embedded_busy(&self) -> bool {
        if self.reboot_gate.swarm_runs_active() {
            return true;
        }
        self.embedded_runtime
            .read()
            .await
            .as_ref()
            .is_some_and(|rt| rt.has_active_turns() || rt.has_active_goals())
    }

    /// Reboots only when nothing is running; `false` means work started first and the caller retries.
    async fn reboot_embedded_if_idle(&self) -> Result<bool, DesktopError> {
        let _boot = self.embedded_boot_lock.lock().await;
        self.reboot_gate.set_booting(true);
        if self.embedded_busy().await {
            self.reboot_gate.set_booting(false);
            return Ok(false);
        }
        self.mcp_reboot_queue.take();
        let ws = self.embedded_workspace.read().await.clone();
        let outcome = self.boot_embedded_unlocked(ws.as_deref()).await;
        self.reboot_gate.set_booting(false);
        outcome.map(|()| true)
    }

    async fn note_mcp_reboot_pending(&self) {
        self.store.write().await.last_error =
            Some("MCP change saved; it loads when the running turns finish.".to_owned());
        self.broadcast_status().await;
    }

    #[allow(clippy::too_many_lines)]
    fn handle_swarm_run(
        &self,
        runtime: &Arc<HarnessRuntime>,
        req: &JsonRpcRequest,
    ) -> JsonRpcResponse {
        let request_id = req.id.clone();
        let params = req.params.clone().unwrap_or_else(|| json!({}));
        let parsed = match serde_json::from_value::<SwarmRunRequest>(params) {
            Ok(value) => value,
            Err(err) => {
                return JsonRpcResponse::err(
                    Some(request_id),
                    JsonRpcError::invalid_params(err.to_string()),
                );
            }
        };
        let goal = parsed
            .goal
            .as_deref()
            .or(parsed.objective.as_deref())
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let Some(goal) = goal else {
            return JsonRpcResponse::err(
                Some(request_id),
                JsonRpcError::invalid_params(
                    "swarm/run requires a non-empty `goal` (or `objective`)".to_owned(),
                ),
            );
        };
        let goal = goal.to_owned();

        let thread_id = parsed
            .thread_id
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .map_or_else(ThreadId::new_v4, |value| ThreadId::new(value.to_owned()));
        let turn_id = TurnId::new_v4();

        let workspace_dir = parsed
            .workspace
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .map_or_else(
                || runtime.resolve_thread_workspace(&thread_id),
                PathBuf::from,
            );
        let resolved_model = parsed
            .model
            .as_deref()
            .map(str::trim)
            .filter(|m| !m.is_empty())
            .map_or_else(|| runtime.resolve_thread_model(&thread_id), str::to_owned);

        let explorers = parsed
            .max_explorers
            .or(parsed.max_agents)
            .unwrap_or(1)
            .clamp(1, 8);
        let mut explorer_tasks = Vec::new();
        for _ in 0..explorers {
            let mut task = SubAgentTask::new(
                AgentRole::Explorer,
                format!("Explore codebase for goal: {goal}"),
                AgentScope::ReadOnlySlice {
                    allowed_paths: vec![workspace_dir.clone()],
                },
            );
            task.model = Some(resolved_model.clone());
            explorer_tasks.push(task);
        }

        let mut base_coordinator = SwarmCoordinator::new(
            Arc::clone(runtime.provider()),
            Arc::clone(runtime.tools()),
            Arc::clone(runtime.policy()),
            Arc::clone(runtime.approvals()),
            runtime.event_sender().clone(),
            resolved_model.clone(),
        )
        .with_budget_store(Arc::clone(runtime.budgets()))
        .with_hook_gate(runtime.hook_gate())
        .with_access_mode_provider({
            let rt_access = Arc::clone(runtime);
            Arc::new(move || rt_access.access_mode())
        })
        .with_limits_provider(runtime_limits_provider(runtime))
        .with_shared_writer_locks(self.swarm_writer_locks.clone())
        .with_context_window_provider({
            let rt_window = Arc::clone(runtime);
            Arc::new(move |thread_id: &ThreadId| rt_window.context_window_override(thread_id))
        });
        if let Some(profile_budget) = runtime.profile_budget() {
            base_coordinator =
                base_coordinator.with_profile_budget_store(Arc::clone(profile_budget));
        }
        let coordinator = base_coordinator
            .with_workspace_root(workspace_dir.clone())
            .unwrap_or(base_coordinator);

        let session_id = parsed
            .session_id
            .clone()
            .unwrap_or_else(|| thread_id.as_str().to_owned());
        let mut implementer_task = SubAgentTask::new(
            AgentRole::Implementer,
            format!("Implement goal: {goal}"),
            AgentScope::WorkspaceScoped {
                root: workspace_dir.clone(),
            },
        );
        implementer_task.model = Some(resolved_model.clone());
        let mut verifier_task = SubAgentTask::new(
            AgentRole::Verifier,
            format!("Verify goal: {goal}"),
            AgentScope::WorkspaceScoped {
                root: workspace_dir,
            },
        );
        verifier_task.model = Some(resolved_model);
        let swarm_cfg = runtime.swarm_config();
        let plan = SwarmPlan {
            objective: goal.clone(),
            explorers: explorer_tasks,
            implementer: Some(implementer_task),
            verifier: Some(verifier_task),
            budget: SwarmBudget {
                max_concurrency: explorers.min(swarm_cfg.max_concurrency).max(1),
                max_steps_per_agent: swarm_cfg.max_steps_per_agent,
                max_total_tokens: swarm_cfg.max_total_tokens,
                timeout_ms: swarm_cfg.timeout_ms,
            },
        };

        let Some(run_ticket) = RebootGate::admit_swarm_run(&self.reboot_gate) else {
            return JsonRpcResponse::err(
                Some(request_id),
                JsonRpcError::internal_error(REBOOT_IN_PROGRESS_MESSAGE.to_owned()),
            );
        };
        let app = self.clone();
        let run_thread = thread_id.clone();
        let run_turn = turn_id.clone();
        let progress_thread = thread_id.clone();
        let progress_turn = turn_id.clone();
        let progress_session = session_id.clone();
        tokio::spawn(async move {
            let _run_ticket = run_ticket;
            // Progress reaches the studio through the runtime event loop; this task only reports completion.
            match coordinator.run_plan(&run_thread, &run_turn, plan).await {
                Ok(report) => {
                    app.broadcast_notification(
                        SWARM_PROGRESS_METHOD,
                        json!({
                            "thread_id": progress_thread,
                            "session_id": progress_session,
                            "turn_id": progress_turn,
                            "status": if report.succeeded { "completed" } else { "failed" },
                            "message": format!("swarm finished: {} explorer(s), total_tokens={}", report.explorer_results.len(), report.total_tokens),
                            "succeeded": report.succeeded,
                            "total_tokens": report.total_tokens,
                        }),
                    );
                }
                Err(err) => {
                    app.broadcast_notification(
                        SWARM_PROGRESS_METHOD,
                        json!({
                            "thread_id": progress_thread,
                            "session_id": progress_session,
                            "turn_id": progress_turn,
                            "status": "failed",
                            "message": err.to_string(),
                        }),
                    );
                    warn!(error = %err, "in-process swarm run failed");
                }
            }
        });

        JsonRpcResponse::ok(
            request_id,
            json!({
                "status": "started",
                "goal": goal,
                "session_id": session_id,
                "thread_id": thread_id,
                "turn_id": turn_id,
            }),
        )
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
        let _ = self.harness_event_tx.send(event.clone());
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

    /// Reports a harness startup failure; the status must end as `Disconnected`.
    pub async fn note_harness_failure(&self, message: String) {
        {
            let mut store = self.store.write().await;
            store.set_harness_status(HarnessConnectionState::Disconnected, Some(message));
        }
        self.broadcast_status().await;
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
        let method = request.method.clone();
        if method == names::TURN_CANCEL
            && let Some(thread_id) = request
                .params
                .as_ref()
                .and_then(|p| p.get("thread_id"))
                .and_then(serde_json::Value::as_str)
        {
            {
                let mut store = self.store.write().await;
                store.clear_active_turn(thread_id, "Idle");
            }
            self.broadcast_notification("desktop/snapshot", json!(null));
        } else if method == names::GOAL_STOP
            && let Some(thread_id) = request
                .params
                .as_ref()
                .and_then(|p| p.get("thread_id"))
                .and_then(serde_json::Value::as_str)
        {
            {
                let mut store = self.store.write().await;
                store.stop_active_goal(thread_id, "Stopped by user");
            }
            self.broadcast_notification("desktop/snapshot", json!(null));
        }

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
                url: self.config.display_harness_url(),
                reason,
            });
        };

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
                url: self.config.display_harness_url(),
                reason: "upstream send channel closed".to_owned(),
            });
        }

        let timeout_duration =
            if method == names::PROMPT_ENHANCE || method == names::CONNECTOR_UPDATE_CLI {
                Duration::from_secs(90)
            } else {
                REQUEST_TIMEOUT
            };
        match tokio::time::timeout(timeout_duration, resp_rx).await {
            Ok(Ok(response)) => {
                self.apply_rpc_response(&method, &response).await;
                Ok(response)
            }
            Ok(Err(_)) => Err(DesktopError::HarnessDisconnected {
                url: self.config.display_harness_url(),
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
            let app = self.clone();
            tokio::spawn(async move {
                let workspace = app.config.workspace.clone();
                if let Err(err) = app.boot_embedded_harness_async(workspace.as_deref()).await {
                    let message = format!("embedded harness failed to start: {err}");
                    app.note_harness_failure(message).await;
                }
            });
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
                        Some(format!(
                            "Connecting to {}",
                            app.config.display_harness_url()
                        )),
                    );
                }
                app.broadcast_status().await;
                let _ = app.refresh_from_harness().await;

                match tokio_tungstenite::connect_async(&app.config.harness_url).await {
                    Ok((ws_stream, _)) => {
                        info!(url = %app.config.display_harness_url(), "connected to agent-harness");
                        delay = INITIAL_RECONNECT_DELAY;
                        app.run_connected_session(ws_stream, &mut shutdown_rx).await;
                    }
                    Err(err) => {
                        let msg = format!("unable to reach agent-harness: {err}");
                        debug!(url = %app.config.display_harness_url(), error = %err, "harness connect failed");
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
                    let _ = self.harness_event_tx.send(event.clone());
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

    pub async fn refresh_threads_fast(&self, runtime: &HarnessRuntime) -> Result<(), DesktopError> {
        let threads = self
            .request_typed(names::THREAD_LIST, &ThreadListParams::default())
            .await;
        let hierarchy = self
            .request_typed(
                names::HIERARCHY_SNAPSHOT,
                &HierarchySnapshotParams::default(),
            )
            .await;
        self.hydrate_threads_from_runtime(runtime).await;
        self.broadcast_status().await;
        threads.and(hierarchy)
    }

    pub async fn refresh_connectors_and_mcp(&self) -> Result<(), DesktopError> {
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
        self.broadcast_status().await;
        connectors.and(servers)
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

    async fn hydrate_threads_from_runtime(&self, runtime: &HarnessRuntime) {
        let thread_ids: Vec<ThreadId> = {
            let store = self.store.read().await;
            store
                .threads
                .keys()
                .map(|id| ThreadId::new(id.clone()))
                .collect()
        };
        if thread_ids.is_empty() {
            return;
        }
        let mut hydrated_any = false;
        for tid in thread_ids {
            if let Ok((_summary, records)) = runtime.resume_thread_with_frames(&tid)
                && !records.is_empty()
            {
                let mut store = self.store.write().await;
                store.hydrate_thread_records_with_frames(&tid, &records);
                hydrated_any = true;
            }
        }
        if hydrated_any {
            self.broadcast_status().await;
        }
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

    #[allow(clippy::too_many_lines)]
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
                    match serde_json::from_value::<ConnectorStatusResult>(result.clone()) {
                        Ok(parsed) => {
                            store.set_connectors(parsed.connectors);
                        }
                        Err(err) => {
                            warn!(error = %err, method = %method, "failed to parse connector status response");
                        }
                    }
                }
                names::CONNECTOR_CONFIGURE => {
                    match serde_json::from_value::<agent_protocol::ConnectorConfigureResult>(
                        result.clone(),
                    ) {
                        Ok(parsed) => {
                            if let Some(existing) = store.connectors.iter_mut().find(|c| {
                                provider_matches_bridge(&c.provider, &parsed.status.provider)
                            }) {
                                *existing = parsed.status;
                            } else {
                                store.connectors.push(parsed.status);
                            }
                        }
                        Err(err) => {
                            warn!(error = %err, method = %method, "failed to parse connector configure response");
                        }
                    }
                }
                names::CONNECTOR_LOGOUT => {
                    match serde_json::from_value::<agent_protocol::ConnectorLogoutResult>(
                        result.clone(),
                    ) {
                        Ok(parsed) => {
                            if let Some(existing) = store.connectors.iter_mut().find(|c| {
                                provider_matches_bridge(&c.provider, &parsed.status.provider)
                            }) {
                                *existing = parsed.status;
                            } else {
                                store.connectors.push(parsed.status);
                            }
                        }
                        Err(err) => {
                            warn!(error = %err, method = %method, "failed to parse connector logout response");
                        }
                    }
                }
                names::CONNECTOR_SWITCH_ACCOUNT => {
                    match serde_json::from_value::<agent_protocol::ConnectorSwitchAccountResult>(
                        result.clone(),
                    ) {
                        Ok(parsed) => {
                            if let Some(existing) = store.connectors.iter_mut().find(|c| {
                                provider_matches_bridge(&c.provider, &parsed.status.provider)
                            }) {
                                *existing = parsed.status;
                            } else {
                                store.connectors.push(parsed.status);
                            }
                        }
                        Err(err) => {
                            warn!(error = %err, method = %method, "failed to parse connector switch_account response");
                        }
                    }
                }
                names::CONNECTOR_OAUTH_START => {
                    let _ = store;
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
                names::POLICY_SET_ACCESS_MODE => {
                    if let Ok(parsed) =
                        serde_json::from_value::<PolicySetAccessModeResult>(result.clone())
                    {
                        store.set_access_mode(parsed.mode);
                    }
                }
                _ => {}
            }
        }

        self.broadcast_notification("desktop/snapshot", json!(null));
    }
}

fn profile_switch_busy_error() -> DesktopError {
    DesktopError::Rpc {
        method: "profile/use".to_owned(),
        message: "cannot switch profile while turns, goals, or swarm runs are active or the harness is reloading; wait for them to finish first".to_owned(),
    }
}

fn is_mcp_mutation(method: &str) -> bool {
    method == names::MCP_ADD || method == names::MCP_REMOVE || method == names::MCP_TOGGLE
}

/// Turn and goal starts run detached on the runtime, so they are refused while a reboot swaps it.
fn is_run_start(method: &str) -> bool {
    method == names::TURN_START || method == names::GOAL_START
}

fn embedded_credential_store(workspace_dir: &std::path::Path) -> CredentialStore {
    match CredentialStore::default_store() {
        Ok(global_store) => {
            let legacy_path = workspace_dir.join(".darkhorse").join("credentials.json");
            if !global_store.path().exists() && legacy_path.is_file() {
                if let Some(parent) = global_store.path().parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let _ = std::fs::copy(&legacy_path, global_store.path());
            }
            global_store
        }
        Err(_) => CredentialStore::new(workspace_dir.join(".darkhorse").join("credentials.json")),
    }
}

/// Mirrors the harness persistence path so both read the same `mcp_servers.json`.
fn mcp_config_path(store: &CredentialStore) -> Option<PathBuf> {
    store
        .path()
        .parent()
        .map(|dir| dir.join("mcp_servers.json"))
}

fn load_mcp_server_configs(path: &std::path::Path) -> Vec<McpServerConfig> {
    let Ok(raw) = std::fs::read_to_string(path) else {
        if path.exists() {
            warn!(path = %path.display(), "failed to read MCP config");
        }
        return Vec::new();
    };
    if raw.trim().is_empty() {
        return Vec::new();
    }
    serde_json::from_str::<Vec<McpServerConfig>>(&raw).unwrap_or_else(|err| {
        warn!(error = %err, path = %path.display(), "failed to parse MCP config");
        Vec::new()
    })
}

/// Connects enabled MCP servers concurrently, each under its own timeout; a failing server is skipped.
async fn discover_mcp_tools(servers: &[McpServerConfig], store: CredentialStore) -> ToolRegistry {
    discover_mcp_tools_with_timeout(servers, store, MCP_SERVER_DISCOVERY_TIMEOUT).await
}

async fn discover_mcp_tools_with_timeout(
    servers: &[McpServerConfig],
    store: CredentialStore,
    timeout: Duration,
) -> ToolRegistry {
    let discoveries = servers
        .iter()
        .filter(|server| server.enabled)
        .map(|server| {
            Box::pin(discover_one_mcp_server(
                server.clone(),
                store.clone(),
                timeout,
            ))
        });
    let mut registry = ToolRegistry::new();
    for found in futures_util::future::join_all(discoveries).await {
        for name in found.names() {
            if let Some(tool) = found.get(&name) {
                registry.register(tool);
            }
        }
    }
    registry
}

async fn discover_one_mcp_server(
    server: McpServerConfig,
    store: CredentialStore,
    timeout: Duration,
) -> ToolRegistry {
    let name = server.name.clone();
    let mut manager = McpManager::new().with_credential_store(store);
    manager.add_server(server);
    let mut registry = ToolRegistry::new();
    let outcome = tokio::time::timeout(timeout, manager.register_all_enabled(&mut registry)).await;
    match outcome {
        Ok(Ok(_)) => {}
        Ok(Err(err)) => warn!(server = %name, error = %err, "MCP server discovery failed; skipped"),
        Err(_) => warn!(server = %name, "MCP server discovery timed out; skipped"),
    }
    registry
}

fn provider_matches_bridge(
    a: &agent_protocol::ProviderKind,
    b: &agent_protocol::ProviderKind,
) -> bool {
    let key = |provider: &agent_protocol::ProviderKind| match provider {
        agent_protocol::ProviderKind::Custom(name) => {
            format!("custom:{}", name.trim().to_ascii_lowercase())
        }
        agent_protocol::ProviderKind::Anthropic => "anthropic".to_owned(),
        agent_protocol::ProviderKind::OpenAi => "openai".to_owned(),
        agent_protocol::ProviderKind::OpenAiCompatible => "openai_compatible".to_owned(),
        _ => "unknown".to_owned(),
    };
    if key(a) == key(b) {
        return true;
    }
    let github = |provider: &agent_protocol::ProviderKind| matches!(provider, agent_protocol::ProviderKind::Custom(n) if n.trim().eq_ignore_ascii_case("github") || n.trim().eq_ignore_ascii_case("github-mcp"));
    github(a) && github(b)
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use std::collections::BTreeMap;
    use std::time::{Duration, Instant};

    use agent_core::CredentialStore;
    use agent_protocol::methods::names;
    use agent_protocol::{McpServerConfig, McpTransport};

    use super::{
        discover_mcp_tools, discover_mcp_tools_with_timeout, is_mcp_mutation, is_run_start,
        load_mcp_server_configs, mcp_config_path,
    };

    fn stdio_server(name: &str, enabled: bool) -> McpServerConfig {
        McpServerConfig {
            name: name.to_owned(),
            enabled,
            transport: McpTransport::Stdio {
                command: "darkhorse-test-missing-mcp-server".to_owned(),
                args: Vec::new(),
                env: BTreeMap::new(),
            },
        }
    }

    #[test]
    fn saved_mcp_servers_load_back_from_the_credential_directory() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = CredentialStore::new(dir.path().join("credentials.json"));
        let path = mcp_config_path(&store).expect("config path");
        assert_eq!(path, dir.path().join("mcp_servers.json"));

        let servers = vec![stdio_server("linear", true), stdio_server("gh", false)];
        let serialized = serde_json::to_string_pretty(&servers).expect("serialize");
        std::fs::write(&path, serialized).expect("write config");

        assert_eq!(load_mcp_server_configs(&path), servers);
    }

    #[test]
    fn missing_or_corrupt_mcp_config_loads_no_servers() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("mcp_servers.json");
        assert_eq!(load_mcp_server_configs(&path).len(), 0);

        std::fs::write(&path, "{not json").expect("write config");
        assert_eq!(load_mcp_server_configs(&path).len(), 0);
    }

    #[tokio::test]
    async fn discovery_without_servers_registers_nothing() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = CredentialStore::new(dir.path().join("credentials.json"));
        let registry = discover_mcp_tools(&[], store).await;
        assert_eq!(registry.len(), 0);
    }

    #[tokio::test]
    async fn discovery_skips_broken_servers_and_keeps_going() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = CredentialStore::new(dir.path().join("credentials.json"));
        let servers = vec![
            stdio_server("first", true),
            stdio_server("second", true),
            stdio_server("off", false),
        ];
        let registry = discover_mcp_tools(&servers, store).await;
        assert_eq!(registry.len(), 0);
    }

    async fn stalled_http_endpoint() -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind stalled listener");
        let addr = listener.local_addr().expect("listener address");
        tokio::spawn(async move {
            let mut held = Vec::new();
            while let Ok((stream, _)) = listener.accept().await {
                held.push(stream);
            }
        });
        format!("http://{addr}/mcp")
    }

    #[tokio::test]
    async fn hung_http_servers_time_out_in_parallel() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = CredentialStore::new(dir.path().join("credentials.json"));
        let servers = vec![
            McpServerConfig {
                name: "first".to_owned(),
                enabled: true,
                transport: McpTransport::StreamableHttp {
                    url: stalled_http_endpoint().await,
                    headers: BTreeMap::new(),
                },
            },
            McpServerConfig {
                name: "second".to_owned(),
                enabled: true,
                transport: McpTransport::StreamableHttp {
                    url: stalled_http_endpoint().await,
                    headers: BTreeMap::new(),
                },
            },
        ];
        let started = Instant::now();
        let registry =
            discover_mcp_tools_with_timeout(&servers, store, Duration::from_millis(500)).await;
        assert_eq!(registry.len(), 0);
        assert!(
            started.elapsed() < Duration::from_millis(900),
            "servers were not timed out concurrently: {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn only_mcp_roster_changes_reconnect_the_embedded_harness() {
        assert!(is_mcp_mutation(names::MCP_ADD));
        assert!(is_mcp_mutation(names::MCP_REMOVE));
        assert!(is_mcp_mutation(names::MCP_TOGGLE));
        assert!(!is_mcp_mutation(names::MCP_LIST));
    }

    #[test]
    fn only_turn_and_goal_starts_wait_out_a_reboot() {
        assert!(is_run_start(names::TURN_START));
        assert!(is_run_start(names::GOAL_START));
        assert!(!is_run_start(names::TURN_CANCEL));
    }
}
