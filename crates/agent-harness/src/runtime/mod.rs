mod checkpoint;
mod connectors;
mod fork_model;
mod memory;
mod plugins;
mod recovery;
mod streaming;
mod tool_dispatch;
mod turn;
mod workspace_git;

pub use fork_model::ThreadModelState;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use agent_core::{
    AuthResolver, CheckpointStore, ContextCompactor, JsonlSessionStore, LlmProvider, MemoryStore,
    PluginStore, SessionRecord, ToolRegistry,
};
use agent_protocol::{
    ApprovalDecision, ApprovalId, ConnectorStatus, HarnessEvent, McpServerConfig,
    ThreadCreateParams, ThreadId, ThreadListParams, ThreadSummary, TurnId,
};
use chrono::Utc;
use tokio::sync::{broadcast, watch};

use crate::approval::ApprovalBroker;
use crate::error::HarnessError;
use crate::hierarchy::HierarchyService;
use crate::policy::PolicyEngine;

#[derive(Debug, Clone)]
pub struct HarnessConfig {
    pub default_model: String,
    pub max_tool_steps: usize,
    pub max_output_bytes: usize,
    pub max_output_lines: usize,
    pub workspace_dir: PathBuf,
}

impl HarnessConfig {
    pub fn new(workspace_dir: PathBuf, default_model: impl Into<String>) -> Self {
        Self {
            default_model: default_model.into(),
            max_tool_steps: 16,
            max_output_bytes: 32 * 1024,
            max_output_lines: 400,
            workspace_dir,
        }
    }
}

pub struct HarnessRuntime {
    provider: Arc<dyn LlmProvider>,
    tools: Arc<ToolRegistry>,
    policy: Arc<PolicyEngine>,
    approvals: Arc<ApprovalBroker>,
    sessions: JsonlSessionStore,
    checkpoints: CheckpointStore,
    startup_recovered: AtomicBool,
    compactor: ContextCompactor,
    memory: MemoryStore,
    auth_resolver: Option<Arc<AuthResolver>>,
    mcp_servers: Mutex<Vec<McpServerConfig>>,
    active_turns: Mutex<HashMap<TurnId, (ThreadId, watch::Sender<bool>)>>,
    thread_models: Mutex<HashMap<ThreadId, ThreadModelState>>,
    hierarchy: Option<Arc<HierarchyService>>,
    plugins: PluginStore,
    event_tx: broadcast::Sender<HarnessEvent>,
    config: HarnessConfig,
}

impl std::fmt::Debug for HarnessRuntime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HarnessRuntime")
            .field("config", &self.config)
            .field("tools", &self.tools)
            .finish_non_exhaustive()
    }
}

impl HarnessRuntime {
    pub fn new(
        provider: Arc<dyn LlmProvider>,
        tools: Arc<ToolRegistry>,
        policy: Arc<PolicyEngine>,
        approvals: Arc<ApprovalBroker>,
        sessions: JsonlSessionStore,
        compactor: ContextCompactor,
        config: HarnessConfig,
    ) -> Self {
        let (event_tx, _) = broadcast::channel(512);
        let checkpoints = CheckpointStore::from_sessions_dir(sessions.root_dir());
        let memory = MemoryStore::for_workspace(&config.workspace_dir);
        Self {
            provider,
            tools,
            policy,
            approvals,
            sessions,
            checkpoints,
            startup_recovered: AtomicBool::new(false),
            compactor,
            memory,
            auth_resolver: None,
            mcp_servers: Mutex::new(Vec::new()),
            active_turns: Mutex::new(HashMap::new()),
            thread_models: Mutex::new(HashMap::new()),
            hierarchy: None,
            plugins: PluginStore::default_home(),
            event_tx,
            config,
        }
    }

    pub fn with_memory_store(mut self, memory: MemoryStore) -> Self {
        self.memory = memory;
        self
    }

    pub fn memory(&self) -> &MemoryStore {
        &self.memory
    }

    pub fn with_hierarchy_store(mut self, store: agent_core::HierarchyStore) -> Self {
        self.hierarchy = Some(Arc::new(HierarchyService::new(store)));
        self
    }

    pub fn hierarchy(&self) -> Option<&Arc<HierarchyService>> {
        self.hierarchy.as_ref()
    }

    pub fn with_auth_resolver(mut self, resolver: Arc<AuthResolver>) -> Self {
        self.auth_resolver = Some(resolver);
        self
    }

    pub fn with_mcp_servers(mut self, servers: Vec<McpServerConfig>) -> Self {
        self.mcp_servers = Mutex::new(servers);
        self
    }

    pub fn subscribe(&self) -> broadcast::Receiver<HarnessEvent> {
        self.event_tx.subscribe()
    }

    pub fn event_sender(&self) -> &broadcast::Sender<HarnessEvent> {
        &self.event_tx
    }

    pub fn policy(&self) -> &Arc<PolicyEngine> {
        &self.policy
    }

    pub fn approvals(&self) -> &Arc<ApprovalBroker> {
        &self.approvals
    }

    pub fn tools(&self) -> &Arc<ToolRegistry> {
        &self.tools
    }

    pub fn provider(&self) -> &Arc<dyn LlmProvider> {
        &self.provider
    }

    pub fn config(&self) -> &HarnessConfig {
        &self.config
    }

    pub fn checkpoints(&self) -> &CheckpointStore {
        &self.checkpoints
    }

    pub fn create_thread(&self, params: ThreadCreateParams) -> Result<ThreadSummary, HarnessError> {
        let now = Utc::now();
        let thread_id = ThreadId::new_v4();
        let summary = ThreadSummary {
            thread_id: thread_id.clone(),
            title: params.title.clone(),
            workspace_dir: params
                .workspace_dir
                .or_else(|| Some(self.config.workspace_dir.to_string_lossy().into_owned())),
            created_at: now,
            updated_at: now,
            turn_count: 0,
        };
        self.sessions.create_thread(summary.clone())?;

        let event = HarnessEvent::ThreadCreated {
            thread_id,
            title: params.title,
            created_at: now,
        };
        let _ = self.event_tx.send(event);
        Ok(summary)
    }

    pub fn list_threads(
        &self,
        params: &ThreadListParams,
    ) -> Result<Vec<ThreadSummary>, HarnessError> {
        let mut threads = self.sessions.list_threads()?;
        if let Some(limit) = params.limit {
            threads.truncate(limit);
        }
        Ok(threads)
    }

    pub fn resume_thread(
        &self,
        thread_id: &ThreadId,
    ) -> Result<(ThreadSummary, Vec<SessionRecord>), HarnessError> {
        Ok(self.sessions.resume_thread(thread_id)?)
    }

    pub fn cancel_turn(&self, turn_id: &TurnId) -> bool {
        let sender = self
            .active_turns
            .lock()
            .ok()
            .and_then(|guard| guard.get(turn_id).map(|(_, tx)| tx.clone()));
        match sender {
            Some(tx) => tx.send(true).is_ok(),
            None => false,
        }
    }

    pub fn resolve_approval(&self, approval_id: &ApprovalId, decision: ApprovalDecision) -> bool {
        self.approvals.resolve(approval_id, decision)
    }

    pub fn connector_statuses(&self) -> Vec<ConnectorStatus> {
        self.auth_resolver
            .as_ref()
            .map_or_else(Vec::new, |resolver| resolver.connector_statuses())
    }

    pub fn list_mcp_servers(&self, include_disabled: bool) -> Vec<McpServerConfig> {
        self.mcp_servers
            .lock()
            .map(|guard| {
                guard
                    .iter()
                    .filter(|srv| include_disabled || srv.enabled)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn toggle_mcp_server(
        &self,
        name: &str,
        enabled: bool,
    ) -> Result<McpServerConfig, HarnessError> {
        let (toggled, all) = {
            let mut guard = self
                .mcp_servers
                .lock()
                .map_err(|_| HarnessError::InvalidState("mcp_servers lock poisoned".to_owned()))?;
            let srv = guard.iter_mut().find(|s| s.name == name).ok_or_else(|| {
                HarnessError::InvalidState(format!("unknown MCP server `{name}`"))
            })?;
            srv.enabled = enabled;
            (srv.clone(), guard.clone())
        };
        self.persist_mcp_servers(&all)?;
        Ok(toggled)
    }
}
