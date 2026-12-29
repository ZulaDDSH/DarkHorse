mod batch;
mod board;
mod budget;
mod checkpoint;
mod coalescer;
mod connectors;
mod context;
mod fork_model;
mod goal;
mod memory;
mod plugins;
mod recovery;
mod scheduler;
mod skills;

pub use coalescer::{DEFAULT_COALESCE_INTERVAL, DEFAULT_COALESCE_MAX_BYTES, DeltaCoalescer};
pub use fork_model::ThreadModelState;
pub use memory::SttConfig;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use agent_core::{
    AuthResolver, BoardStore, ChatMessage, CheckpointStore, CompletionRequest, ContextCompactor,
    JsonlSessionStore, LlmProvider, MemoryStore, PluginStore, ProfileBudgetStore,
    ProviderBudgetStore, ScheduleStore, SessionRecord, SkillLoader, StreamEvent, ToolCallRequest,
    ToolContext, ToolRegistry, load_hooks_toml, parse_hooks_toml_str, truncate_head_tail,
};
use agent_protocol::{
    AccessMode, ApprovalDecision, ApprovalId, ApprovalKind, ConnectorStatus, HarnessEvent,
    HookEvent, ItemId, McpServerConfig, ThreadCreateParams, ThreadId, ThreadListParams,
    ThreadSummary, ToolOutputEnvelope, TurnId,
};
use chrono::Utc;
use futures_util::StreamExt as _;
use serde_json::{Value, json};
use tokio::sync::{broadcast, watch};

use crate::approval::ApprovalBroker;
use crate::error::HarnessError;
use crate::hierarchy::HierarchyService;
use crate::policy::{PolicyDecision, PolicyEngine};

#[derive(Debug, Clone)]
pub struct HarnessConfig {
    pub default_model: String,
    pub max_tool_steps: usize,
    pub max_output_bytes: usize,
    pub max_output_lines: usize,
    pub workspace_dir: PathBuf,
    pub distill_on_compaction: bool,
    pub stt: Option<SttConfig>,
    /// Overrides the context window the provider reports.
    pub context_window: Option<u64>,
}

impl HarnessConfig {
    pub fn new(workspace_dir: PathBuf, default_model: impl Into<String>) -> Self {
        Self {
            default_model: default_model.into(),
            max_tool_steps: 128,
            max_output_bytes: 32 * 1024,
            max_output_lines: 400,
            workspace_dir,
            distill_on_compaction: false,
            stt: None,
            context_window: None,
        }
    }

    pub const fn with_distill_on_compaction(mut self, enabled: bool) -> Self {
        self.distill_on_compaction = enabled;
        self
    }

    pub fn with_stt_config(mut self, stt: SttConfig) -> Self {
        self.stt = Some(stt);
        self
    }
}

pub const SPAWN_SUBAGENT_TOOL_NAME: &str = "spawn_subagent";
pub const SPAWN_TEAM_TOOL_NAME: &str = "spawn_team";

pub struct HarnessRuntime {
    provider: Arc<dyn LlmProvider>,
    tools: Arc<ToolRegistry>,
    policy: Arc<PolicyEngine>,
    access_mode: Mutex<AccessMode>,
    approvals: Arc<ApprovalBroker>,
    sessions: JsonlSessionStore,
    checkpoints: CheckpointStore,
    startup_recovered: AtomicBool,
    compactor: ContextCompactor,
    memory: MemoryStore,
    auth_resolver: Option<Arc<AuthResolver>>,
    mcp_servers: Mutex<Vec<McpServerConfig>>,
    active_turns: Mutex<HashMap<TurnId, (ThreadId, watch::Sender<bool>)>>,
    active_goals: Mutex<HashMap<ThreadId, (String, watch::Sender<bool>)>>,
    thread_models: Mutex<HashMap<ThreadId, ThreadModelState>>,
    thread_team_modes: Mutex<HashMap<ThreadId, bool>>,
    thread_context_windows: Mutex<HashMap<ThreadId, u64>>,
    thread_available_models: Mutex<HashMap<ThreadId, Vec<String>>>,
    swarm_config: Mutex<agent_protocol::SwarmSetConfigResult>,
    completed_items: Mutex<HashMap<ThreadId, HashSet<String>>>,
    thread_workspaces: Mutex<HashMap<ThreadId, PathBuf>>,
    approved_project_hooks: Mutex<HashMap<PathBuf, String>>,
    hierarchy: Option<Arc<HierarchyService>>,
    schedules: Arc<ScheduleStore>,
    budget: Option<Arc<ProfileBudgetStore>>,
    board: Arc<BoardStore>,
    board_explicit: bool,
    budgets: Arc<ProviderBudgetStore>,
    plugins: PluginStore,
    global_dir: Option<PathBuf>,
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
        let schedules = Arc::new(ScheduleStore::new(
            config
                .workspace_dir
                .join(".darkhorse")
                .join("schedules.toml"),
        ));
        let board = Arc::new(BoardStore::for_workspace(&config.workspace_dir));
        let budgets = Arc::new(ProviderBudgetStore::default_home());
        let initial_access_mode = if policy.policy().read_only {
            AccessMode::ReadOnly
        } else {
            AccessMode::WorkspaceWrite
        };
        Self {
            provider,
            tools,
            policy,
            access_mode: Mutex::new(initial_access_mode),
            approvals,
            sessions,
            checkpoints,
            startup_recovered: AtomicBool::new(false),
            compactor,
            memory,
            auth_resolver: None,
            mcp_servers: Mutex::new(Vec::new()),
            active_turns: Mutex::new(HashMap::new()),
            active_goals: Mutex::new(HashMap::new()),
            thread_models: Mutex::new(HashMap::new()),
            thread_team_modes: Mutex::new(HashMap::new()),
            thread_context_windows: Mutex::new(HashMap::new()),
            thread_available_models: Mutex::new(HashMap::new()),
            swarm_config: Mutex::new(agent_protocol::SwarmSetConfigResult {
                max_concurrency: 4,
                max_steps_per_agent: 32,
                max_total_tokens: 400_000,
                timeout_ms: 600_000,
                auto_submodels: true,
            }),
            completed_items: Mutex::new(HashMap::new()),
            thread_workspaces: Mutex::new(HashMap::new()),
            approved_project_hooks: Mutex::new(HashMap::new()),
            hierarchy: None,
            schedules,
            budget: None,
            board,
            board_explicit: false,
            budgets,
            plugins: PluginStore::default_home(),
            global_dir: None,
            event_tx,
            config,
        }
    }

    pub fn with_memory_store(mut self, memory: MemoryStore) -> Self {
        self.memory = memory;
        self
    }

    pub fn with_schedule_store(mut self, schedules: Arc<ScheduleStore>) -> Self {
        self.schedules = schedules;
        self
    }

    pub fn with_profile_budget_store(mut self, budget: Arc<ProfileBudgetStore>) -> Self {
        self.budget = Some(budget);
        self
    }

    pub fn has_active_turns(&self) -> bool {
        self.active_turns
            .lock()
            .is_ok_and(|guard| !guard.is_empty())
    }

    pub fn is_thread_team_mode(&self, thread_id: &ThreadId) -> bool {
        self.thread_team_modes
            .lock()
            .ok()
            .and_then(|guard| guard.get(thread_id).copied())
            .unwrap_or(false)
    }

    pub fn set_thread_team_mode(
        &self,
        thread_id: &ThreadId,
        enabled: bool,
    ) -> agent_protocol::ThreadSetTeamModeResult {
        if let Ok(mut guard) = self.thread_team_modes.lock() {
            guard.insert(thread_id.clone(), enabled);
        }
        let _ = self.event_tx.send(HarnessEvent::ThreadUpdated {
            thread_id: thread_id.clone(),
            title: None,
            active_model: None,
            pending_model: None,
            parent_thread_id: None,
            fork_from_frame_id: None,
            team_mode: Some(enabled),
            updated_at: Utc::now(),
        });
        agent_protocol::ThreadSetTeamModeResult {
            thread_id: thread_id.clone(),
            team_mode: enabled,
        }
    }

    pub fn set_thread_available_models(&self, thread_id: &ThreadId, models: Vec<String>) {
        if let Ok(mut guard) = self.thread_available_models.lock() {
            let cleaned: Vec<String> = models
                .into_iter()
                .map(|m| m.trim().to_owned())
                .filter(|m| !m.is_empty())
                .take(32)
                .collect();
            guard.insert(thread_id.clone(), cleaned);
        }
    }

    pub fn swarm_config(&self) -> agent_protocol::SwarmSetConfigResult {
        self.swarm_config.lock().map_or(
            agent_protocol::SwarmSetConfigResult {
                max_concurrency: 4,
                max_steps_per_agent: 32,
                max_total_tokens: 400_000,
                timeout_ms: 600_000,
                auto_submodels: true,
            },
            |guard| guard.clone(),
        )
    }

    pub fn set_swarm_config(
        &self,
        params: &agent_protocol::SwarmSetConfigParams,
    ) -> agent_protocol::SwarmSetConfigResult {
        if let Ok(mut guard) = self.swarm_config.lock() {
            if let Some(v) = params.max_concurrency {
                guard.max_concurrency = v.clamp(1, 8);
            }
            if let Some(v) = params.max_steps_per_agent {
                guard.max_steps_per_agent = v.clamp(4, 128);
            }
            if let Some(v) = params.max_total_tokens {
                guard.max_total_tokens = v.clamp(50_000, 2_000_000);
            }
            if let Some(v) = params.timeout_ms {
                guard.timeout_ms = v.clamp(60_000, 1_800_000);
            }
            if let Some(v) = params.auto_submodels {
                guard.auto_submodels = v;
            }
            return guard.clone();
        }
        self.swarm_config()
    }

    pub fn resolve_thread_model(&self, thread_id: &ThreadId) -> String {
        self.thread_models
            .lock()
            .ok()
            .and_then(|guard| {
                guard
                    .get(thread_id)
                    .and_then(|st| st.active_model.clone())
                    .filter(|m| !m.trim().is_empty())
            })
            .unwrap_or_else(|| self.config.default_model.clone())
    }

    pub fn schedules(&self) -> &Arc<ScheduleStore> {
        &self.schedules
    }

    pub fn with_global_dir(mut self, global_dir: PathBuf) -> Self {
        self.plugins = PluginStore::new(global_dir.clone());
        self.global_dir = Some(global_dir);
        self
    }
    pub fn memory(&self) -> &MemoryStore {
        &self.memory
    }

    pub fn with_hierarchy_store(mut self, store: agent_core::HierarchyStore) -> Self {
        if !self.board_explicit {
            self.board = Arc::new(BoardStore::from_hierarchy(&store));
        }
        self.hierarchy = Some(Arc::new(HierarchyService::new(store)));
        self
    }

    pub fn with_board_store(mut self, board: Arc<BoardStore>) -> Self {
        self.board = board;
        self.board_explicit = true;
        self
    }

    pub fn board(&self) -> &Arc<BoardStore> {
        &self.board
    }

    pub fn with_budget_store(mut self, budgets: Arc<ProviderBudgetStore>) -> Self {
        self.budgets = budgets;
        self
    }

    pub fn budgets(&self) -> &Arc<ProviderBudgetStore> {
        &self.budgets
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

    pub fn access_mode(&self) -> AccessMode {
        self.access_mode
            .lock()
            .map_or(AccessMode::WorkspaceWrite, |guard| *guard)
    }

    pub fn set_access_mode(&self, mode: AccessMode) -> AccessMode {
        if let Ok(mut guard) = self.access_mode.lock() {
            *guard = mode;
        }
        if mode == AccessMode::FullAccess {
            let _ = self.approvals.approve_all_pending();
        }
        mode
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

    pub fn resolve_thread_workspace(&self, thread_id: &ThreadId) -> PathBuf {
        if let Ok(guard) = self.thread_workspaces.lock()
            && let Some(path) = guard.get(thread_id)
        {
            return path.clone();
        }

        let resolved = self.resolve_thread_workspace_uncached(thread_id);
        if let Ok(mut guard) = self.thread_workspaces.lock() {
            guard.insert(thread_id.clone(), resolved.clone());
        }
        resolved
    }

    fn resolve_thread_workspace_uncached(&self, thread_id: &ThreadId) -> PathBuf {
        if let Ok((summary, _)) = self.sessions.resume_thread(thread_id)
            && let Some(ws) = summary.workspace_dir.as_deref()
        {
            let trimmed = ws.trim();
            if !trimmed.is_empty() {
                let path = PathBuf::from(trimmed);
                if path.is_dir() {
                    return path;
                }
            }
        }
        if let Some(hierarchy) = self.hierarchy()
            && let Ok(info) = hierarchy.thread_info(thread_id)
            && let Ok(project) = hierarchy.store().load_project(&info.project_id)
        {
            let trimmed = project.workspace_root.trim();
            if !trimmed.is_empty() {
                let path = PathBuf::from(trimmed);
                if path.is_dir() {
                    return path;
                }
            }
        }
        self.config.workspace_dir.clone()
    }

    fn policy_for_workspace(&self, workspace_dir: &std::path::Path) -> Option<PolicyEngine> {
        if workspace_dir == self.config.workspace_dir {
            return None;
        }
        let mut policy = self.policy.policy().clone();
        policy.workspace_root = workspace_dir.to_path_buf();
        PolicyEngine::new(policy).ok()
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

        let clean_model = params
            .model
            .as_deref()
            .map(str::trim)
            .filter(|m| !m.is_empty())
            .map(str::to_owned);
        if let Some(ref model_name) = clean_model
            && let Ok(mut guard) = self.thread_models.lock()
        {
            guard.entry(thread_id.clone()).or_default().active_model = Some(model_name.clone());
        }

        if let Some(hierarchy) = self.hierarchy()
            && let Ok(snap) = hierarchy.snapshot(None)
        {
            let target_ids = if let Some(ref wanted_sid) = params.session_id {
                snap.projects.iter().find_map(|pv| {
                    pv.sessions
                        .iter()
                        .find(|sv| &sv.session.id == wanted_sid)
                        .map(|sv| (pv.project.id.clone(), sv.session.id.clone()))
                })
            } else {
                let norm = |p: &str| {
                    p.trim()
                        .replace('\\', "/")
                        .trim_end_matches('/')
                        .to_ascii_lowercase()
                };
                summary.workspace_dir.as_deref().and_then(|ws| {
                    let wanted_ws = norm(ws);
                    snap.projects.iter().find_map(|pv| {
                        if norm(&pv.project.workspace_root) == wanted_ws {
                            pv.sessions
                                .first()
                                .map(|sv| (pv.project.id.clone(), sv.session.id.clone()))
                        } else {
                            None
                        }
                    })
                })
            };
            if let Some((project_id, session_id)) = target_ids {
                let mut info = agent_protocol::ThreadInfo::new(
                    project_id,
                    session_id,
                    agent_protocol::ThreadRole::Master,
                    params.title.as_deref().unwrap_or("Untitled"),
                );
                info.id = thread_id.clone();
                info.active_model = clean_model;
                let _ = hierarchy.store().create_thread(&info);
            }
        }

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
        Ok(self.list_threads_page(params)?.0)
    }

    pub fn list_threads_page(
        &self,
        params: &ThreadListParams,
    ) -> Result<(Vec<ThreadSummary>, Option<String>), HarnessError> {
        let threads = self.sessions.list_threads()?;
        let offset = params
            .cursor
            .as_deref()
            .and_then(|raw| raw.trim().parse::<usize>().ok())
            .unwrap_or(0);
        let limit = params.limit.unwrap_or(threads.len()).max(1);
        let total = threads.len();
        let page: Vec<ThreadSummary> = threads.into_iter().skip(offset).take(limit).collect();
        let next_offset = offset.saturating_add(page.len());
        let next_cursor = if next_offset < total {
            Some(next_offset.to_string())
        } else {
            None
        };
        Ok((page, next_cursor))
    }

    pub fn resume_thread(
        &self,
        thread_id: &ThreadId,
    ) -> Result<(ThreadSummary, Vec<SessionRecord>), HarnessError> {
        Ok(self.sessions.resume_thread(thread_id)?)
    }

    pub fn compact_thread(
        &self,
        params: agent_protocol::ThreadCompactParams,
    ) -> Result<agent_protocol::ThreadCompactResult, HarnessError> {
        if self.is_thread_running(&params.thread_id) {
            return Err(HarnessError::InvalidState(
                "cannot compact thread while a turn is running".to_owned(),
            ));
        }
        let records = self.sessions.load(&params.thread_id)?;
        let messages: Vec<ChatMessage> = records
            .into_iter()
            .filter_map(|rec| match rec {
                SessionRecord::Message(msg) => Some(msg),
                _ => None,
            })
            .collect();
        let preserve = if messages.len() > 4 { 4 } else { 1 };
        let compactor = ContextCompactor::new(0, preserve);
        let result = compactor.compact(params.instructions.as_deref(), &messages);
        if result.compacted {
            let header = self
                .sessions
                .resume_thread(&params.thread_id)
                .map(|(h, _)| h)?;
            self.sessions
                .rewrite_messages(&params.thread_id, &header, &result.messages)?;
            let event = HarnessEvent::ContextCompacted {
                thread_id: params.thread_id.clone(),
                turn_id: TurnId::new_v4(),
                before_tokens: result.before_tokens,
                after_tokens: result.after_tokens,
                summary: result.summary.clone(),
            };
            let _ = self.event_tx.send(event.clone());
            let _ = self
                .sessions
                .append(&params.thread_id, &SessionRecord::Event(event));
        }
        Ok(agent_protocol::ThreadCompactResult {
            thread_id: params.thread_id,
            compacted: result.compacted,
            before_tokens: result.before_tokens,
            after_tokens: result.after_tokens,
            summary: result.summary,
        })
    }

    pub fn import_thread_messages(
        &self,
        params: agent_protocol::ThreadImportMessagesParams,
    ) -> Result<agent_protocol::ThreadImportMessagesResult, HarnessError> {
        let _ = self.sessions.load(&params.thread_id)?;
        let mut imported_count = 0usize;
        let turn_id = TurnId::new_v4();
        for msg in params.messages.into_iter().take(400) {
            let text = msg.content.trim();
            if text.is_empty() {
                continue;
            }
            let role = msg.role.trim().to_ascii_lowercase();
            let item_id = ItemId::new_v4();
            let now = Utc::now();
            if role == "user" {
                let chat_msg = ChatMessage::user(text.to_owned());
                self.sessions
                    .append(&params.thread_id, &SessionRecord::Message(chat_msg))?;
                let _ = self.event_tx.send(HarnessEvent::UserMessage {
                    thread_id: params.thread_id.clone(),
                    turn_id: turn_id.clone(),
                    item_id,
                    text: text.to_owned(),
                    timestamp: now,
                });
                imported_count += 1;
            } else if role == "assistant" || role == "model" {
                let chat_msg = ChatMessage::assistant(text.to_owned());
                self.sessions
                    .append(&params.thread_id, &SessionRecord::Message(chat_msg))?;
                let _ = self.event_tx.send(HarnessEvent::TextDelta {
                    thread_id: params.thread_id.clone(),
                    turn_id: turn_id.clone(),
                    item_id,
                    delta: text.to_owned(),
                });
                imported_count += 1;
            }
        }
        if imported_count > 0 {
            let _ = self.event_tx.send(HarnessEvent::TurnCompleted {
                thread_id: params.thread_id.clone(),
                turn_id,
                completed_at: Utc::now(),
            });
        }
        Ok(agent_protocol::ThreadImportMessagesResult {
            thread_id: params.thread_id,
            imported_count,
        })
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

    #[allow(clippy::too_many_lines)]
    pub async fn execute_tool_with_policy(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        item_id: &ItemId,
        tool_name: &str,
        arguments: Value,
    ) -> Result<ToolOutputEnvelope, HarnessError> {
        self.execute_tool_with_access_mode(
            thread_id,
            turn_id,
            item_id,
            tool_name,
            arguments,
            self.access_mode(),
        )
        .await
    }

    #[allow(clippy::too_many_lines)]
    async fn execute_tool_with_access_mode(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        item_id: &ItemId,
        tool_name: &str,
        arguments: Value,
        access_mode: AccessMode,
    ) -> Result<ToolOutputEnvelope, HarnessError> {
        if self.journal_has_completed_tool_for_item(thread_id, item_id) {
            return Err(HarnessError::InvalidState(format!(
                "tool `{tool_name}` item `{item_id}` already completed; refusing to re-execute on resume"
            )));
        }

        if tool_name == batch::BATCH_TOOL_NAME {
            return self
                .execute_batch_tool(thread_id, turn_id, item_id, arguments, access_mode)
                .await;
        }

        self.execute_single_tool_with_access_mode(
            thread_id,
            turn_id,
            item_id,
            tool_name,
            arguments,
            access_mode,
        )
        .await
    }

    #[allow(clippy::too_many_lines)]
    async fn execute_single_tool_with_access_mode(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        item_id: &ItemId,
        tool_name: &str,
        arguments: Value,
        access_mode: AccessMode,
    ) -> Result<ToolOutputEnvelope, HarnessError> {
        if self.journal_has_completed_tool_for_item(thread_id, item_id) {
            return Err(HarnessError::InvalidState(format!(
                "tool `{tool_name}` item `{item_id}` already completed; refusing to re-execute on resume"
            )));
        }

        if matches!(tool_name, SPAWN_SUBAGENT_TOOL_NAME | SPAWN_TEAM_TOOL_NAME)
            && !self.is_thread_team_mode(thread_id)
        {
            // Not advertised outside team mode, so the model must not be able to call it either.
            return Err(agent_core::CoreError::ToolNotFound(tool_name.to_owned()).into());
        }

        let tool = self
            .tools
            .get(tool_name)
            .ok_or_else(|| agent_core::CoreError::ToolNotFound(tool_name.to_owned()))?;

        let mut cancel_rx = self
            .active_turns
            .lock()
            .ok()
            .and_then(|guard| guard.get(turn_id).map(|(_, tx)| tx.subscribe()));

        let thread_workspace = self.resolve_thread_workspace(thread_id);
        let thread_policy = self.policy_for_workspace(&thread_workspace);
        let policy_ref = thread_policy.as_ref().unwrap_or(&self.policy);
        let path_defaults_to_root = tool.input_schema().pointer("/properties/path").is_some();
        let decision = Self::evaluate_tool_policy_with(
            policy_ref,
            tool.approval_kind(),
            tool_name,
            &arguments,
            access_mode,
            path_defaults_to_root,
        );

        match decision {
            PolicyDecision::Allow => {}
            PolicyDecision::Deny { reason } => {
                return Err(HarnessError::PolicyDenied {
                    action: tool_name.to_owned(),
                    reason,
                });
            }
            PolicyDecision::RequireApproval {
                kind,
                summary,
                details,
            } => {
                if let Some((request, rx)) =
                    self.approvals.create_pending(kind, summary, details)?
                {
                    let requested_event = HarnessEvent::ApprovalRequested {
                        thread_id: thread_id.clone(),
                        turn_id: turn_id.clone(),
                        request: request.clone(),
                    };
                    let _ = self.event_tx.send(requested_event.clone());
                    let _ = self
                        .sessions
                        .append(thread_id, &SessionRecord::Event(requested_event));

                    let approval_decision = tokio::select! {
                        biased;
                        () = wait_for_optional_cancel(&mut cancel_rx) => {
                            self.abandon_pending_approval(thread_id, turn_id, &request);
                            return Err(HarnessError::TurnCancelled {
                                turn_id: turn_id.clone(),
                            });
                        }
                        res = self.approvals.await_pending(
                            thread_id,
                            turn_id,
                            request.clone(),
                            rx,
                            &self.event_tx,
                        ) => res?,
                    };

                    let resolved_event = HarnessEvent::ApprovalResolved {
                        thread_id: thread_id.clone(),
                        turn_id: turn_id.clone(),
                        approval_id: request.id.clone(),
                        decision: approval_decision.clone(),
                    };
                    let _ = self
                        .sessions
                        .append(thread_id, &SessionRecord::Event(resolved_event));

                    if let ApprovalDecision::Deny { reason } = approval_decision {
                        return Err(HarnessError::ApprovalDenied {
                            approval_id: request.id,
                            reason,
                        });
                    }
                }
            }
        }

        let mut effective_hooks = load_hooks_toml(&self.skills_global_dir().join("hooks.toml"))?;
        effective_hooks.retain(|h| h.enabled);
        effective_hooks.sort_by(|a, b| a.name.cmp(&b.name));

        let project_hooks_path = thread_workspace.join(".darkhorse").join("hooks.toml");
        if project_hooks_path.is_file() {
            let raw_bytes = std::fs::read(&project_hooks_path).map_err(|err| {
                HarnessError::InvalidState(format!(
                    "failed to read project hooks config `{}`: {err}",
                    project_hooks_path.display()
                ))
            })?;
            let raw_str = String::from_utf8(raw_bytes.clone()).map_err(|err| {
                HarnessError::InvalidState(format!(
                    "project hooks config `{}` is not valid UTF-8: {err}",
                    project_hooks_path.display()
                ))
            })?;
            let mut project_hooks = parse_hooks_toml_str(&project_hooks_path, &raw_str)?;
            project_hooks.retain(|h| h.enabled);
            project_hooks.sort_by(|a, b| a.name.cmp(&b.name));

            if !project_hooks.is_empty() {
                let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
                for &b in &raw_bytes {
                    hash ^= u64::from(b);
                    hash = hash.wrapping_mul(0x0100_0000_01b3);
                }
                let digest = format!("{hash:016x}");
                let approval_key = std::fs::canonicalize(&project_hooks_path)
                    .unwrap_or_else(|_| project_hooks_path.clone());
                let already_approved = self
                    .approved_project_hooks
                    .lock()
                    .ok()
                    .and_then(|g| g.get(&approval_key).cloned())
                    .is_some_and(|prev| prev == digest);
                if !already_approved {
                    if cancel_rx.as_ref().is_some_and(|rx| *rx.borrow()) {
                        return Err(HarnessError::TurnCancelled {
                            turn_id: turn_id.clone(),
                        });
                    }
                    let summary = format!(
                        "Approve project lifecycle hooks in {} (hash {digest})",
                        approval_key.display()
                    );
                    let details = serde_json::json!({
                        "command": format!("hooks:{}:{digest}", approval_key.display()),
                        "hooks_file": approval_key.display().to_string(),
                        "digest": digest,
                    });
                    if let Some((request, rx)) = self.approvals.create_pending(
                        agent_protocol::ApprovalKind::ShellCommand,
                        summary,
                        details,
                    )? {
                        let approval_event = HarnessEvent::ApprovalRequested {
                            thread_id: thread_id.clone(),
                            turn_id: turn_id.clone(),
                            request: request.clone(),
                        };
                        let _ = self.event_tx.send(approval_event.clone());
                        let _ = self
                            .sessions
                            .append(thread_id, &SessionRecord::Event(approval_event));
                        let approval_decision = tokio::select! {
                            biased;
                            () = wait_for_optional_cancel(&mut cancel_rx) => {
                                self.abandon_pending_approval(thread_id, turn_id, &request);
                                return Err(HarnessError::TurnCancelled {
                                    turn_id: turn_id.clone(),
                                });
                            }
                            res = self.approvals.await_pending(
                                thread_id,
                                turn_id,
                                request.clone(),
                                rx,
                                &self.event_tx,
                            ) => res?,
                        };
                        let resolved_event = HarnessEvent::ApprovalResolved {
                            thread_id: thread_id.clone(),
                            turn_id: turn_id.clone(),
                            approval_id: request.id.clone(),
                            decision: approval_decision.clone(),
                        };
                        let _ = self
                            .sessions
                            .append(thread_id, &SessionRecord::Event(resolved_event));
                        if let ApprovalDecision::Deny { reason } = approval_decision {
                            return Err(HarnessError::ApprovalDenied {
                                approval_id: request.id,
                                reason,
                            });
                        }
                    }
                    if let Ok(mut g) = self.approved_project_hooks.lock() {
                        g.insert(approval_key, digest);
                    }
                }
                effective_hooks.extend(project_hooks);
            }
        }

        if !effective_hooks.is_empty() {
            if cancel_rx.as_ref().is_some_and(|rx| *rx.borrow()) {
                return Err(HarnessError::TurnCancelled {
                    turn_id: turn_id.clone(),
                });
            }
            let pre_outcome = tokio::select! {
                biased;
                () = wait_for_optional_cancel(&mut cancel_rx) => {
                    return Err(HarnessError::TurnCancelled {
                        turn_id: turn_id.clone(),
                    });
                }
                res = crate::hooks::run_lifecycle_hooks(
                    &effective_hooks,
                    HookEvent::PreToolUse,
                    tool_name,
                    &arguments,
                    &thread_workspace,
                    None,
                ) => res?,
            };
            for record in pre_outcome.records {
                let hook_evt = HarnessEvent::HookExecuted {
                    thread_id: thread_id.clone(),
                    turn_id: turn_id.clone(),
                    item_id: item_id.clone(),
                    record,
                    timestamp: Utc::now(),
                };
                let _ = self.event_tx.send(hook_evt.clone());
                let _ = self
                    .sessions
                    .append(thread_id, &SessionRecord::Event(hook_evt));
            }
            if let Some(err) = pre_outcome.terminal_error {
                return Err(err);
            }
            if let Some(reason) = pre_outcome.denied_reason {
                return Err(HarnessError::PolicyDenied {
                    action: tool_name.to_owned(),
                    reason,
                });
            }
        }

        if cancel_rx.as_ref().is_some_and(|rx| *rx.borrow()) {
            return Err(HarnessError::TurnCancelled {
                turn_id: turn_id.clone(),
            });
        }

        let started_event = HarnessEvent::ToolCallStarted {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            item_id: item_id.clone(),
            tool_name: tool_name.to_owned(),
            arguments: arguments.clone(),
        };
        let _ = self.event_tx.send(started_event.clone());
        let _ = self
            .sessions
            .append(thread_id, &SessionRecord::Event(started_event));

        let mut ctx =
            ToolContext::new(thread_workspace.clone(), thread_id.clone(), turn_id.clone());
        ctx.model = Some(self.resolve_thread_model(thread_id));
        if matches!(tool_name, SPAWN_SUBAGENT_TOOL_NAME | SPAWN_TEAM_TOOL_NAME) {
            ctx.timeout = std::time::Duration::from_secs(600);
        }

        let execution = tokio::select! {
            biased;
            () = wait_for_optional_cancel(&mut cancel_rx) => None,
            res = tool.execute(arguments.clone(), &ctx) => Some(res),
        };
        let Some(execution) = execution else {
            let cancelled_env = self.bound_tool_output(ToolOutputEnvelope::from_output(
                Some(1),
                0,
                String::new(),
                format!("tool `{tool_name}` was cancelled with its turn"),
            ));
            let completed_event = HarnessEvent::ToolCallCompleted {
                thread_id: thread_id.clone(),
                turn_id: turn_id.clone(),
                item_id: item_id.clone(),
                tool_name: tool_name.to_owned(),
                output: cancelled_env,
                is_error: true,
            };
            let _ = self.event_tx.send(completed_event.clone());
            let _ = self
                .sessions
                .append(thread_id, &SessionRecord::Event(completed_event));
            self.mark_tool_item_completed(thread_id, item_id);
            return Err(HarnessError::TurnCancelled {
                turn_id: turn_id.clone(),
            });
        };

        let (envelope, is_error) = match execution {
            Ok(raw) => {
                self.emit_board_update_from_tool_output(tool_name, &raw.stdout);
                (self.bound_tool_output(raw), false)
            }
            Err(err) => {
                let err_env =
                    ToolOutputEnvelope::from_output(Some(1), 0, String::new(), err.to_string());
                (self.bound_tool_output(err_env), true)
            }
        };

        let completed_event = HarnessEvent::ToolCallCompleted {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            item_id: item_id.clone(),
            tool_name: tool_name.to_owned(),
            output: envelope.clone(),
            is_error,
        };
        let _ = self.event_tx.send(completed_event.clone());
        let _ = self
            .sessions
            .append(thread_id, &SessionRecord::Event(completed_event));
        self.mark_tool_item_completed(thread_id, item_id);

        if !is_error && !effective_hooks.is_empty() {
            let result_summary = Some(envelope.stdout.chars().take(500).collect::<String>());
            let post_outcome = crate::hooks::run_lifecycle_hooks(
                &effective_hooks,
                HookEvent::PostToolUse,
                tool_name,
                &arguments,
                &thread_workspace,
                result_summary,
            )
            .await?;
            for record in post_outcome.records {
                let hook_evt = HarnessEvent::HookExecuted {
                    thread_id: thread_id.clone(),
                    turn_id: turn_id.clone(),
                    item_id: item_id.clone(),
                    record,
                    timestamp: Utc::now(),
                };
                let _ = self.event_tx.send(hook_evt.clone());
                let _ = self
                    .sessions
                    .append(thread_id, &SessionRecord::Event(hook_evt));
            }
            if let Some(err) = post_outcome.terminal_error {
                return Err(err);
            }
        }

        Ok(envelope)
    }

    fn abandon_pending_approval(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        request: &agent_protocol::ApprovalRequest,
    ) {
        self.approvals.cancel_pending(&request.id);
        let resolved_event = HarnessEvent::ApprovalResolved {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            approval_id: request.id.clone(),
            decision: ApprovalDecision::Deny {
                reason: Some("turn cancelled".to_owned()),
            },
        };
        let _ = self.event_tx.send(resolved_event.clone());
        let _ = self
            .sessions
            .append(thread_id, &SessionRecord::Event(resolved_event));
    }

    pub async fn run_turn(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        input: String,
        model_override: Option<String>,
    ) -> Result<String, HarnessError> {
        self.run_turn_with_input(
            thread_id,
            turn_id,
            Some(input),
            model_override,
            None,
            None,
            None,
        )
        .await
    }

    pub async fn run_turn_with_options(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        input: String,
        model_override: Option<String>,
        compact_at_tokens: Option<u64>,
    ) -> Result<String, HarnessError> {
        self.run_turn_with_input(
            thread_id,
            turn_id,
            Some(input),
            model_override,
            compact_at_tokens,
            None,
            None,
        )
        .await
    }

    pub async fn run_turn_with_access_mode(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        input: String,
        model_override: Option<String>,
        compact_at_tokens: Option<u64>,
        access_mode: Option<AccessMode>,
    ) -> Result<String, HarnessError> {
        self.run_turn_with_input(
            thread_id,
            turn_id,
            Some(input),
            model_override,
            compact_at_tokens,
            access_mode,
            None,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn run_turn_with_reasoning(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        input: String,
        model_override: Option<String>,
        compact_at_tokens: Option<u64>,
        access_mode: Option<AccessMode>,
        reasoning_effort: Option<String>,
    ) -> Result<String, HarnessError> {
        self.run_turn_with_input(
            thread_id,
            turn_id,
            Some(input),
            model_override,
            compact_at_tokens,
            access_mode,
            reasoning_effort,
        )
        .await
    }

    pub async fn resume_turn_from_journal(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
    ) -> Result<String, HarnessError> {
        self.run_turn_with_input(thread_id, turn_id, None, None, None, None, None)
            .await
    }

    pub(crate) fn forget_completed_items(&self, thread_id: &ThreadId) {
        if let Ok(mut guard) = self.completed_items.lock() {
            guard.remove(thread_id);
        }
    }

    fn mark_tool_item_completed(&self, thread_id: &ThreadId, item_id: &ItemId) {
        if let Ok(mut guard) = self.completed_items.lock() {
            guard
                .entry(thread_id.clone())
                .or_default()
                .insert(item_id.as_str().to_owned());
        }
    }

    pub(crate) fn journal_has_completed_tool_for_item(
        &self,
        thread_id: &ThreadId,
        item_id: &ItemId,
    ) -> bool {
        if let Ok(guard) = self.completed_items.lock()
            && guard
                .get(thread_id)
                .is_some_and(|done| done.contains(item_id.as_str()))
        {
            return true;
        }

        let Ok(records) = self.sessions.load(thread_id) else {
            return false;
        };
        let found = records.iter().any(|record| {
            matches!(
                record,
                SessionRecord::Event(HarnessEvent::ToolCallCompleted {
                    item_id: done_id,
                    ..
                }) if done_id == item_id
            )
        });
        if found {
            self.mark_tool_item_completed(thread_id, item_id);
        }
        found
    }

    pub(crate) fn journal_has_completed_or_mutating_inflight_tool_for_turn(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
    ) -> bool {
        let Ok(records) = self.sessions.load(thread_id) else {
            return false;
        };
        let mut completed_item_ids: std::collections::HashSet<String> =
            std::collections::HashSet::new();
        let mut in_flight: Vec<(agent_protocol::ItemId, String)> = Vec::new();
        for record in &records {
            let SessionRecord::Event(event) = record else {
                continue;
            };
            match event {
                HarnessEvent::ToolCallCompleted {
                    item_id,
                    turn_id: t,
                    ..
                } if t == turn_id => {
                    completed_item_ids.insert(item_id.as_str().to_owned());
                }
                HarnessEvent::ToolCallStarted {
                    item_id,
                    tool_name,
                    turn_id: t,
                    ..
                } if t == turn_id => {
                    in_flight.push((item_id.clone(), tool_name.clone()));
                }
                HarnessEvent::ToolInterruptedByRestart { item_id, .. } => {
                    in_flight.retain(|(id, _)| id != item_id);
                }
                _ => {}
            }
        }
        if !completed_item_ids.is_empty() {
            return true;
        }
        in_flight.iter().any(|(_, tool_name)| {
            let lower = tool_name.to_ascii_lowercase();
            let mutating_name = lower.contains("write")
                || lower.contains("shell")
                || lower.contains("exec")
                || lower.contains("edit")
                || lower.contains("delete")
                || lower.contains("move")
                || lower.contains("patch");
            if mutating_name {
                return true;
            }
            self.tools.get(tool_name).is_some_and(|tool| {
                matches!(
                    tool.approval_kind(),
                    Some(
                        agent_protocol::ApprovalKind::FileWrite
                            | agent_protocol::ApprovalKind::ShellCommand
                    )
                )
            })
        })
    }

    #[allow(clippy::too_many_arguments)]
    async fn run_turn_with_input(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        input: Option<String>,
        model_override: Option<String>,
        compact_at_tokens: Option<u64>,
        access_mode_override: Option<AccessMode>,
        reasoning_effort: Option<String>,
    ) -> Result<String, HarnessError> {
        let (cancel_tx, cancel_rx) = watch::channel(false);
        {
            let mut guard = self
                .active_turns
                .lock()
                .map_err(|_| HarnessError::InvalidState("active_turns lock poisoned".to_owned()))?;
            if guard.values().any(|(tid, _)| tid == thread_id) {
                return Err(HarnessError::InvalidState(format!(
                    "a turn is already running on thread `{thread_id}`; cancel it or wait for it to finish"
                )));
            }
            guard.insert(turn_id.clone(), (thread_id.clone(), cancel_tx));
        }

        let result = self
            .run_turn_inner(
                thread_id,
                turn_id,
                input,
                model_override,
                compact_at_tokens,
                access_mode_override,
                reasoning_effort,
                cancel_rx,
            )
            .await;

        if let Ok(mut guard) = self.active_turns.lock() {
            guard.remove(turn_id);
        }

        match &result {
            Ok(_) => {
                let completed = HarnessEvent::TurnCompleted {
                    thread_id: thread_id.clone(),
                    turn_id: turn_id.clone(),
                    completed_at: Utc::now(),
                };
                let _ = self.event_tx.send(completed.clone());
                let _ = self
                    .sessions
                    .append(thread_id, &SessionRecord::Event(completed));
            }
            Err(err) => {
                let failed = HarnessEvent::TurnFailed {
                    thread_id: thread_id.clone(),
                    turn_id: turn_id.clone(),
                    error: err.to_string(),
                    failed_at: Utc::now(),
                };
                let _ = self.event_tx.send(failed.clone());
                let _ = self
                    .sessions
                    .append(thread_id, &SessionRecord::Event(failed));
            }
        }

        result
    }

    #[allow(clippy::too_many_lines, clippy::too_many_arguments)]
    async fn run_turn_inner(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        input: Option<String>,
        model_override: Option<String>,
        compact_at_tokens: Option<u64>,
        access_mode_override: Option<AccessMode>,
        reasoning_effort: Option<String>,
        mut cancel_rx: watch::Receiver<bool>,
    ) -> Result<String, HarnessError> {
        let model = self.promote_and_resolve_turn_model(thread_id, model_override)?;

        self.record_checkpoint_at_current_frame(thread_id);

        let started = HarnessEvent::TurnStarted {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            started_at: Utc::now(),
        };
        let _ = self.event_tx.send(started.clone());
        self.sessions
            .append(thread_id, &SessionRecord::Event(started))?;

        let records = self.sessions.load(thread_id)?;
        let mut messages: Vec<ChatMessage> = records
            .into_iter()
            .filter_map(|rec| match rec {
                SessionRecord::Message(msg) => Some(msg),
                _ => None,
            })
            .collect();

        self.settle_unanswered_tool_calls(
            thread_id,
            turn_id,
            input.is_none(),
            access_mode_override,
            &cancel_rx,
            &mut messages,
        )
        .await?;

        if let Some(user_input) = input {
            let user_event = HarnessEvent::UserMessage {
                thread_id: thread_id.clone(),
                turn_id: turn_id.clone(),
                item_id: ItemId::new_v4(),
                text: user_input.clone(),
                timestamp: Utc::now(),
            };
            let _ = self.event_tx.send(user_event);
            let user_msg = ChatMessage::user(user_input);
            self.sessions
                .append(thread_id, &SessionRecord::Message(user_msg.clone()))?;
            messages.push(user_msg);
            self.record_checkpoint_at_current_frame(thread_id);
        }

        let thread_workspace = self.resolve_thread_workspace(thread_id);
        let rules = SkillLoader::load_workspace_rules(&thread_workspace)?;
        let pinned_memory = self.pinned_memory_prefix_for_thread(thread_id);
        let plugin_prefix = self.render_enabled_skill_pack_prefix()?;
        let mut sections: Vec<String> = Vec::new();
        if let Some(pinned) = pinned_memory {
            sections.push(pinned);
        }
        if !rules.is_empty() {
            sections.push(rules.combined());
        }
        if let Some(prefix) = plugin_prefix {
            sections.push(prefix);
        }
        if let Some(catalog) = self.render_compact_skill_catalog_prefix(&thread_workspace) {
            sections.push(catalog);
        }
        let team_mode_active = self.is_thread_team_mode(thread_id);
        let mut tool_specs = self.tools.list_specs();
        if !team_mode_active {
            tool_specs.retain(|spec| {
                spec.name != SPAWN_SUBAGENT_TOOL_NAME && spec.name != SPAWN_TEAM_TOOL_NAME
            });
        }
        if !tool_specs.is_empty() {
            sections.push(format!("Working directory: {}", thread_workspace.display()));
            sections.push(batch::BATCH_TOOL_SYSTEM_GUIDANCE.to_owned());
            if team_mode_active
                && tool_specs.iter().any(|spec| {
                    spec.name == SPAWN_SUBAGENT_TOOL_NAME || spec.name == SPAWN_TEAM_TOOL_NAME
                })
            {
                let swarm_cfg = self.swarm_config();
                let available_list = self
                    .thread_available_models
                    .lock()
                    .ok()
                    .and_then(|guard| guard.get(thread_id).cloned())
                    .unwrap_or_default();
                let model_hint = if !swarm_cfg.auto_submodels {
                    format!(
                        "Current lead model: `{model}`. Omit `model` on subagents so they inherit your model unless the user explicitly asks for another model."
                    )
                } else if available_list.is_empty() {
                    format!(
                        "Current lead model: `{model}`. Omit `model` on subagents to inherit it, or specify another connected model ID."
                    )
                } else {
                    format!(
                        "Current lead model: `{model}`. Connected sub-models you may assign to subagents: {}.",
                        available_list.join(", ")
                    )
                };
                sections.push(format!(
                    "TEAM MODE ACTIVE (Lead Agent — max {} concurrent subagents):\n\
                     - You are the Team Lead with real subagent tools (`{SPAWN_SUBAGENT_TOOL_NAME}` and `{SPAWN_TEAM_TOOL_NAME}`).\n\
                     - For non-trivial exploration, multi-file changes, or verification, delegate work to focused subagents (`explorer`, `implementer`, `verifier`) — use `{SPAWN_TEAM_TOOL_NAME}` to fan out independent tasks in parallel.\n\
                     - Sub-model selection: {} {model_hint}\n\
                     - Subagents cannot spawn nested subagents. Synthesize all worker outputs and report clearly back in chat.",
                    swarm_cfg.max_concurrency,
                    if swarm_cfg.auto_submodels {
                        "unless the user explicitly specifies a model for workers, pick a smart connected sub-model for each worker (e.g., Opus delegating read-only exploration/verification to Sonnet or Haiku, or DeepSeek delegating specialized steps to other connected models)."
                    } else {
                        "inherit your own model for subagents unless the user explicitly specifies otherwise."
                    }
                ));
            }
            if !tool_specs
                .iter()
                .any(|spec| spec.name == batch::BATCH_TOOL_NAME)
            {
                tool_specs.push(batch::batch_tool_spec());
            }
            tool_specs.sort_by(|a, b| a.name.cmp(&b.name));
        }
        let system_prompt = if sections.is_empty() {
            None
        } else {
            Some(sections.join("\n\n---\n\n"))
        };

        let window_override = self.context_window_override(thread_id);
        let tool_tokens = context::tool_spec_tokens(&tool_specs);
        let mut previous_input = None;

        for _step in 0..self.config.max_tool_steps {
            if *cancel_rx.borrow() {
                return Err(HarnessError::TurnCancelled {
                    turn_id: turn_id.clone(),
                });
            }
            if let Some(budget) = &self.budget {
                budget.check_budget()?;
            }

            // Asked every step: Ollama only reports the window once the model is loaded.
            let mut window = match window_override {
                Some(window) => Some(window),
                None => self.provider.context_window(&model).await,
            };
            let compaction = context::compact_for_request(
                &model,
                window,
                compact_at_tokens,
                self.compactor.preserve_recent_messages(),
                system_prompt.as_deref(),
                tool_tokens,
                &messages,
            )?;
            if compaction.compacted {
                previous_input = None;
                messages = compaction.messages;
                if let Some(summary) = compaction.summary.as_deref() {
                    self.distill_compaction_to_memory(thread_id, summary);
                }
                let event = HarnessEvent::ContextCompacted {
                    thread_id: thread_id.clone(),
                    turn_id: turn_id.clone(),
                    before_tokens: compaction.before_tokens,
                    after_tokens: compaction.after_tokens,
                    summary: compaction.summary,
                };
                let _ = self.event_tx.send(event.clone());
                self.sessions
                    .append(thread_id, &SessionRecord::Event(event))?;
            }

            let mut budget_reservation = Some(self.begin_provider_quota_call(&model)?);

            let effective_access_mode =
                effective_turn_access_mode(access_mode_override, self.access_mode());
            let req = CompletionRequest {
                model: model.clone(),
                system: system_prompt.clone(),
                messages: messages.clone(),
                tools: tool_specs.clone(),
                max_tokens: None,
                temperature: None,
                reasoning_effort: reasoning_effort.clone(),
                session_id: Some(thread_id.to_string()),
                access_mode: Some(effective_access_mode),
            };

            let mut stream = tokio::select! {
                biased;
                () = wait_for_cancel(&mut cancel_rx) => {
                    if let Some(res) = budget_reservation.take() {
                        self.release_provider_quota_call(res);
                    }
                    return Err(HarnessError::TurnCancelled {
                        turn_id: turn_id.clone(),
                    });
                }
                res = self.provider.stream_completion(req) => match res {
                    Ok(stream) => stream,
                    Err(err) => {
                        if let Some(res) = budget_reservation.take() {
                            self.release_provider_quota_call(res);
                        }
                        return Err(err.into());
                    }
                },
            };
            let text_item_id = ItemId::new_v4();
            let mut assistant_text = String::new();
            let mut tool_calls: Vec<ToolCallRequest> = Vec::new();
            let mut coalescer = DeltaCoalescer::default();
            let mut stop_reason: Option<String> = None;
            let mut step_usage = None;
            let mut stream_error = None;

            loop {
                let next_item = tokio::select! {
                    biased;
                    () = wait_for_cancel(&mut cancel_rx) => {
                        if let Some(pending) = coalescer.flush() {
                            let _ = self.event_tx.send(HarnessEvent::TextDelta {
                                thread_id: thread_id.clone(),
                                turn_id: turn_id.clone(),
                                item_id: text_item_id.clone(),
                                delta: pending,
                            });
                        }
                        if let Some(res) = budget_reservation.take() {
                            self.release_provider_quota_call(res);
                        }
                        return Err(HarnessError::TurnCancelled {
                            turn_id: turn_id.clone(),
                        });
                    }
                    item = stream.next() => item,
                };
                let Some(item) = next_item else {
                    break;
                };
                let item = match item {
                    Ok(ev) => ev,
                    Err(err) => {
                        stream_error = Some(err);
                        break;
                    }
                };
                match item {
                    StreamEvent::TextDelta(delta) => {
                        assistant_text.push_str(&delta);
                        if let Some(batch) = coalescer.push(&delta) {
                            let _ = self.event_tx.send(HarnessEvent::TextDelta {
                                thread_id: thread_id.clone(),
                                turn_id: turn_id.clone(),
                                item_id: text_item_id.clone(),
                                delta: batch,
                            });
                        }
                    }
                    StreamEvent::ToolCall(call) => {
                        if let Some(pending) = coalescer.flush() {
                            let _ = self.event_tx.send(HarnessEvent::TextDelta {
                                thread_id: thread_id.clone(),
                                turn_id: turn_id.clone(),
                                item_id: text_item_id.clone(),
                                delta: pending,
                            });
                        }
                        tool_calls.push(call);
                    }
                    StreamEvent::Usage(usage) => {
                        if let Some(budget) = &self.budget {
                            let total_tokens =
                                usage.input_tokens.saturating_add(usage.output_tokens);
                            let _ = budget
                                .record_usage(total_tokens, usage.cost_micro_usd.unwrap_or(0));
                        }
                        self.record_provider_usage(
                            &model,
                            budget_reservation.take(),
                            usage.input_tokens,
                            usage.output_tokens,
                            usage.cost_micro_usd,
                        );
                        if window.is_none() {
                            window = self.provider.context_window(&model).await;
                        }
                        step_usage = Some((usage.input_tokens, usage.output_tokens));
                        let context_overflowed = context::context_overflowed(
                            window,
                            usage.input_tokens,
                            usage.output_tokens,
                            previous_input,
                        );
                        let _ = self.event_tx.send(HarnessEvent::UsageUpdated {
                            thread_id: thread_id.clone(),
                            turn_id: turn_id.clone(),
                            model: model.clone(),
                            input_tokens: usage.input_tokens,
                            output_tokens: usage.output_tokens,
                            cache_read_input_tokens: usage.cache_read_input_tokens,
                            cache_creation_input_tokens: usage.cache_creation_input_tokens,
                            cost_micro_usd: usage.cost_micro_usd,
                            context_window: window,
                            context_overflowed,
                        });
                    }
                    // `[DONE]` repeats no reason, so it must not erase an earlier one.
                    StreamEvent::Finished {
                        stop_reason: reason,
                    } => stop_reason = reason.or(stop_reason),
                    _ => {}
                }
            }
            if let Some(res) = budget_reservation.take() {
                self.release_provider_quota_call(res);
            }
            if let Some(pending) = coalescer.flush() {
                let _ = self.event_tx.send(HarnessEvent::TextDelta {
                    thread_id: thread_id.clone(),
                    turn_id: turn_id.clone(),
                    item_id: text_item_id.clone(),
                    delta: pending,
                });
            }

            if let Some(err) = stream_error {
                self.journal_partial_reply(thread_id, &assistant_text);
                return Err(err.into());
            }
            // A cut-off reply's tool calls are neither run nor journaled.
            if let Some(reason) = stop_reason.filter(|reason| agent_core::is_truncated_stop(reason))
            {
                self.journal_partial_reply(thread_id, &assistant_text);
                return Err(context::truncation_error(reason, step_usage, window));
            }
            if tool_calls.is_empty() && assistant_text.trim().is_empty() {
                return Err(HarnessError::EmptyResponse);
            }
            if let Some((input, _)) = step_usage
                && input > 0
            {
                previous_input = Some(input);
            }

            let mut assistant_msg = ChatMessage::assistant(assistant_text.clone());
            assistant_msg.tool_calls.clone_from(&tool_calls);
            self.sessions
                .append(thread_id, &SessionRecord::Message(assistant_msg.clone()))?;
            messages.push(assistant_msg);

            if tool_calls.is_empty() {
                return Ok(assistant_text);
            }

            self.run_tool_calls(
                thread_id,
                turn_id,
                &tool_calls,
                access_mode_override,
                &cancel_rx,
                &mut messages,
            )
            .await?;
        }

        Err(HarnessError::MaxStepsExceeded {
            max_steps: self.config.max_tool_steps,
        })
    }

    async fn run_tool_calls(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        tool_calls: &[ToolCallRequest],
        access_mode_override: Option<AccessMode>,
        cancel_rx: &watch::Receiver<bool>,
        messages: &mut Vec<ChatMessage>,
    ) -> Result<(), HarnessError> {
        for (index, call) in tool_calls.iter().enumerate() {
            let envelope = match self
                .run_one_tool_call(thread_id, turn_id, call, access_mode_override, cancel_rx)
                .await
            {
                Ok(envelope) => envelope,
                Err(err) => {
                    // Every tool_use must be answered in the journal or the next request is rejected.
                    let unrun = self.answer_unrun_tool_calls(
                        thread_id,
                        &tool_calls[index..],
                        &err.to_string(),
                    );
                    messages.extend(unrun);
                    return Err(err);
                }
            };
            let content = serde_json::to_string(&envelope)?;
            let tool_msg = ChatMessage::tool_result(call.id.clone(), call.name.clone(), content);
            self.sessions
                .append(thread_id, &SessionRecord::Message(tool_msg.clone()))?;
            messages.push(tool_msg);
        }
        Ok(())
    }

    async fn run_one_tool_call(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        call: &ToolCallRequest,
        access_mode_override: Option<AccessMode>,
        cancel_rx: &watch::Receiver<bool>,
    ) -> Result<ToolOutputEnvelope, HarnessError> {
        if *cancel_rx.borrow() {
            return Err(HarnessError::TurnCancelled {
                turn_id: turn_id.clone(),
            });
        }
        let item_id = ItemId::new(call.id.clone());
        let effective_access_mode =
            effective_turn_access_mode(access_mode_override, self.access_mode());
        let executed = self
            .execute_tool_with_access_mode(
                thread_id,
                turn_id,
                &item_id,
                &call.name,
                call.arguments.clone(),
                effective_access_mode,
            )
            .await;

        match executed {
            Ok(envelope) => Ok(envelope),
            Err(err) if Self::is_recoverable_tool_error(&err) => {
                // A denied or blocked tool must not end the turn. The model receives an error result and can pick another path; previously one Deny...
                let denied = self.bound_tool_output(ToolOutputEnvelope::from_output(
                    Some(1),
                    0,
                    String::new(),
                    format!("tool `{}` was not run: {err}", call.name),
                ));
                let completed = HarnessEvent::ToolCallCompleted {
                    thread_id: thread_id.clone(),
                    turn_id: turn_id.clone(),
                    item_id: item_id.clone(),
                    tool_name: call.name.clone(),
                    output: denied.clone(),
                    is_error: true,
                };
                let _ = self.event_tx.send(completed.clone());
                let _ = self
                    .sessions
                    .append(thread_id, &SessionRecord::Event(completed));
                self.mark_tool_item_completed(thread_id, &item_id);
                Ok(denied)
            }
            Err(err) => Err(err),
        }
    }

    fn answer_unrun_tool_calls(
        &self,
        thread_id: &ThreadId,
        calls: &[ToolCallRequest],
        reason: &str,
    ) -> Vec<ChatMessage> {
        calls
            .iter()
            .map(|call| {
                let envelope = ToolOutputEnvelope::from_output(
                    Some(1),
                    0,
                    String::new(),
                    format!("tool `{}` did not complete: {reason}", call.name),
                );
                let content = serde_json::to_string(&envelope)
                    .unwrap_or_else(|_| format!("tool `{}` did not complete: {reason}", call.name));
                let msg = ChatMessage::tool_result(call.id.clone(), call.name.clone(), content);
                let _ = self
                    .sessions
                    .append(thread_id, &SessionRecord::Message(msg.clone()));
                msg
            })
            .collect()
    }

    /// Answers tool calls a previous turn left without results: a resumed turn runs them, a new turn closes them.
    async fn settle_unanswered_tool_calls(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        resuming: bool,
        access_mode_override: Option<AccessMode>,
        cancel_rx: &watch::Receiver<bool>,
        messages: &mut Vec<ChatMessage>,
    ) -> Result<(), HarnessError> {
        let unanswered = unanswered_tool_calls(messages);
        if unanswered.is_empty() {
            return Ok(());
        }
        if !resuming {
            let closed = self.answer_unrun_tool_calls(
                thread_id,
                &unanswered,
                "the turn ended before this call ran",
            );
            messages.extend(closed);
            return Ok(());
        }
        for call in &unanswered {
            if self.journal_has_completed_tool_for_item(thread_id, &ItemId::new(call.id.clone())) {
                let closed = self.answer_unrun_tool_calls(
                    thread_id,
                    std::slice::from_ref(call),
                    "the turn was interrupted after this call ran; its result was not recorded",
                );
                messages.extend(closed);
                continue;
            }
            self.run_tool_calls(
                thread_id,
                turn_id,
                std::slice::from_ref(call),
                access_mode_override,
                cancel_rx,
                messages,
            )
            .await?;
        }
        Ok(())
    }

    #[cfg_attr(not(test), allow(dead_code))]
    fn evaluate_tool_policy(
        &self,
        approval_kind: Option<ApprovalKind>,
        tool_name: &str,
        arguments: &Value,
        access_mode: AccessMode,
    ) -> PolicyDecision {
        Self::evaluate_tool_policy_with(
            &self.policy,
            approval_kind,
            tool_name,
            arguments,
            access_mode,
            false,
        )
    }

    /// `path_defaults_to_root`: the tool takes an optional `path` and reads the workspace root without one.
    #[allow(clippy::too_many_lines)]
    fn evaluate_tool_policy_with(
        policy: &PolicyEngine,
        approval_kind: Option<ApprovalKind>,
        tool_name: &str,
        arguments: &Value,
        access_mode: AccessMode,
        path_defaults_to_root: bool,
    ) -> PolicyDecision {
        match tool_name {
            SPAWN_SUBAGENT_TOOL_NAME | SPAWN_TEAM_TOOL_NAME
                if access_mode == AccessMode::ReadOnly =>
            {
                return PolicyDecision::Deny {
                    reason: format!("access mode is read-only; `{tool_name}` is disabled"),
                };
            }
            "memory_search" | "memory_read" | "memory_commitments" => {
                return policy.evaluate_memory_read();
            }
            "memory_save" | "memory_delete" | "memory_pin" => {
                if access_mode == AccessMode::ReadOnly {
                    return PolicyDecision::Deny {
                        reason: format!("access mode is read-only; `{tool_name}` is disabled"),
                    };
                }
                if access_mode == AccessMode::FullAccess {
                    return PolicyDecision::Allow;
                }
                let scope = arguments.get("scope").and_then(Value::as_str).map_or(
                    agent_protocol::MemoryScope::Project,
                    |s| match s {
                        "global" => agent_protocol::MemoryScope::Global,
                        _ => agent_protocol::MemoryScope::Project,
                    },
                );
                return policy.evaluate_memory_write(tool_name, scope, arguments);
            }
            "task_claim" | "task_set_plan" | "task_create_subtask" | "task_submit_for_review" => {
                if access_mode == AccessMode::ReadOnly || policy.policy().read_only {
                    return PolicyDecision::Deny {
                        reason: format!("access mode is read-only; `{tool_name}` is disabled"),
                    };
                }
                return PolicyDecision::Allow;
            }
            _ => {}
        }
        match approval_kind {
            Some(ApprovalKind::FileWrite) => {
                if access_mode == AccessMode::ReadOnly {
                    return PolicyDecision::Deny {
                        reason: "access mode is read-only; file writes are disabled".to_owned(),
                    };
                }
                let path = arguments
                    .get("path")
                    .and_then(Value::as_str)
                    .map(PathBuf::from);
                match path {
                    Some(p) => {
                        let base = policy.evaluate_file_write(&p);
                        if access_mode == AccessMode::FullAccess
                            && matches!(base, PolicyDecision::RequireApproval { .. })
                        {
                            PolicyDecision::Allow
                        } else {
                            base
                        }
                    }
                    None => PolicyDecision::Deny {
                        reason: format!("tool `{tool_name}` missing required `path` argument"),
                    },
                }
            }
            Some(ApprovalKind::ShellCommand) => {
                if access_mode == AccessMode::ReadOnly {
                    return PolicyDecision::Deny {
                        reason: "access mode is read-only; shell commands are disabled".to_owned(),
                    };
                }
                let cmd = arguments
                    .get("command")
                    .or_else(|| arguments.get("cmd"))
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let base = policy.evaluate_shell_with_env(cmd, arguments.get("env"));
                if access_mode == AccessMode::FullAccess
                    && matches!(base, PolicyDecision::RequireApproval { .. })
                {
                    PolicyDecision::Allow
                } else {
                    base
                }
            }
            Some(ApprovalKind::NetworkAccess) => {
                if access_mode == AccessMode::ReadOnly {
                    return PolicyDecision::Deny {
                        reason: "access mode is read-only; network access is disabled".to_owned(),
                    };
                }
                if access_mode == AccessMode::FullAccess {
                    return PolicyDecision::Allow;
                }
                let url = arguments
                    .get("url")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                policy.evaluate_network(url)
            }
            Some(ApprovalKind::McpTool) => {
                if access_mode == AccessMode::ReadOnly {
                    return PolicyDecision::Deny {
                        reason: format!(
                            "access mode is read-only; MCP tool `{tool_name}` is disabled"
                        ),
                    };
                }
                if access_mode == AccessMode::FullAccess {
                    return PolicyDecision::Allow;
                }
                let server = arguments
                    .get("server")
                    .and_then(Value::as_str)
                    .unwrap_or("mcp");
                policy.evaluate_mcp_tool(server, tool_name, arguments)
            }
            None => {
                if let Some(path_str) = arguments.get("path").and_then(Value::as_str) {
                    if access_mode == AccessMode::FullAccess {
                        PolicyDecision::Allow
                    } else {
                        policy.evaluate_file_read(&PathBuf::from(path_str))
                    }
                } else if path_defaults_to_root && access_mode != AccessMode::FullAccess {
                    policy.evaluate_file_read(policy.canonical_root())
                } else {
                    PolicyDecision::Allow
                }
            }
            _ => {
                if access_mode == AccessMode::ReadOnly {
                    PolicyDecision::Deny {
                        reason: format!("access mode is read-only; `{tool_name}` is disabled"),
                    }
                } else if access_mode == AccessMode::FullAccess {
                    PolicyDecision::Allow
                } else {
                    PolicyDecision::RequireApproval {
                        kind: ApprovalKind::McpTool,
                        summary: format!("Invoke tool `{tool_name}`"),
                        details: json!({ "tool": tool_name, "arguments": arguments }),
                    }
                }
            }
        }
    }

    fn is_recoverable_tool_error(err: &HarnessError) -> bool {
        matches!(
            err,
            HarnessError::PolicyDenied { .. }
                | HarnessError::ApprovalDenied { .. }
                | HarnessError::ApprovalTimedOut { .. }
                | HarnessError::ApprovalChannelClosed { .. }
                | HarnessError::Core(agent_core::CoreError::ToolNotFound(_))
        )
    }

    fn bound_tool_output(&self, mut env: ToolOutputEnvelope) -> ToolOutputEnvelope {
        let out_t = truncate_head_tail(
            &env.stdout,
            self.config.max_output_bytes,
            self.config.max_output_lines,
        );
        let err_t = truncate_head_tail(
            &env.stderr,
            self.config.max_output_bytes,
            self.config.max_output_lines,
        );
        env.truncated = env.truncated || out_t.truncated || err_t.truncated;
        env.total_bytes = out_t.total_bytes.saturating_add(err_t.total_bytes);
        env.total_lines = out_t.total_lines.saturating_add(err_t.total_lines);
        env.stdout = out_t.content;
        env.stderr = err_t.content;
        env
    }
}

fn unanswered_tool_calls(messages: &[ChatMessage]) -> Vec<ToolCallRequest> {
    let Some(last_assistant) = messages
        .iter()
        .rposition(|msg| msg.role == agent_core::MessageRole::Assistant)
    else {
        return Vec::new();
    };
    let trailing = &messages[last_assistant + 1..];
    if trailing
        .iter()
        .any(|msg| msg.role != agent_core::MessageRole::Tool)
    {
        return Vec::new();
    }
    let answered: HashSet<&str> = trailing
        .iter()
        .filter_map(|msg| msg.tool_call_id.as_deref())
        .collect();
    messages[last_assistant]
        .tool_calls
        .iter()
        .filter(|call| !answered.contains(call.id.as_str()))
        .cloned()
        .collect()
}

pub(crate) fn access_mode_rank(mode: AccessMode) -> u8 {
    match mode {
        AccessMode::WorkspaceWrite => 1,
        AccessMode::FullAccess => 2,
        _ => 0,
    }
}

/// A turn-level override can only narrow the live mode; a live upgrade applies only without one.
pub(crate) fn effective_turn_access_mode(
    override_mode: Option<AccessMode>,
    live_mode: AccessMode,
) -> AccessMode {
    match override_mode {
        Some(mode) if access_mode_rank(mode) < access_mode_rank(live_mode) => mode,
        _ => live_mode,
    }
}

async fn wait_for_optional_cancel(cancel_rx: &mut Option<watch::Receiver<bool>>) {
    if let Some(rx) = cancel_rx.as_mut() {
        wait_for_cancel(rx).await;
    } else {
        std::future::pending::<()>().await;
    }
}

async fn wait_for_cancel(cancel_rx: &mut watch::Receiver<bool>) {
    if *cancel_rx.borrow() {
        return;
    }
    while cancel_rx.changed().await.is_ok() {
        if *cancel_rx.borrow() {
            return;
        }
    }
    std::future::pending::<()>().await;
}

#[cfg(test)]
mod access_mode_tests {
    use std::sync::Arc;

    use agent_core::{ContextCompactor, JsonlSessionStore, MockProvider, ToolRegistry};
    use agent_protocol::{AccessMode, ApprovalKind};
    use serde_json::json;

    use super::{HarnessConfig, HarnessRuntime};
    use crate::approval::ApprovalBroker;
    use crate::policy::{PolicyDecision, PolicyEngine, SandboxPolicy};

    fn test_runtime(root: &std::path::Path) -> Result<HarnessRuntime, Box<dyn std::error::Error>> {
        let policy = PolicyEngine::new(SandboxPolicy::workspace_default(root.to_path_buf()))?;
        Ok(HarnessRuntime::new(
            Arc::new(MockProvider::new(Vec::new())),
            Arc::new(ToolRegistry::new()),
            Arc::new(policy),
            Arc::new(ApprovalBroker::default()),
            JsonlSessionStore::new(root.join("sessions")),
            ContextCompactor::new(32_000, 8),
            HarnessConfig::new(root.to_path_buf(), "test-model"),
        ))
    }

    #[test]
    fn access_modes_enforce_read_only_workspace_write_and_full_access()
    -> Result<(), Box<dyn std::error::Error>> {
        let tmp = tempfile::tempdir()?;
        let rt = test_runtime(tmp.path())?;
        assert_eq!(rt.access_mode(), AccessMode::WorkspaceWrite);

        let write_args = json!({ "path": "hello.txt" });
        let shell_args = json!({ "command": "echo hi" });
        let danger_shell = json!({ "command": "rm -rf /" });

        assert!(matches!(
            rt.evaluate_tool_policy(
                Some(ApprovalKind::FileWrite),
                "write_file",
                &write_args,
                AccessMode::ReadOnly,
            ),
            PolicyDecision::Deny { .. }
        ));
        assert!(matches!(
            rt.evaluate_tool_policy(
                Some(ApprovalKind::ShellCommand),
                "shell",
                &shell_args,
                AccessMode::ReadOnly,
            ),
            PolicyDecision::Deny { .. }
        ));
        assert!(matches!(
            rt.evaluate_tool_policy(
                Some(ApprovalKind::FileWrite),
                "write_file",
                &write_args,
                AccessMode::WorkspaceWrite,
            ),
            PolicyDecision::RequireApproval { .. }
        ));
        assert_eq!(
            rt.evaluate_tool_policy(
                Some(ApprovalKind::FileWrite),
                "write_file",
                &write_args,
                AccessMode::FullAccess,
            ),
            PolicyDecision::Allow
        );
        assert_eq!(
            rt.evaluate_tool_policy(
                Some(ApprovalKind::ShellCommand),
                "shell",
                &shell_args,
                AccessMode::FullAccess,
            ),
            PolicyDecision::Allow
        );
        assert!(matches!(
            rt.evaluate_tool_policy(
                Some(ApprovalKind::ShellCommand),
                "shell",
                &danger_shell,
                AccessMode::FullAccess,
            ),
            PolicyDecision::Deny { .. }
        ));

        rt.set_access_mode(AccessMode::FullAccess);
        assert_eq!(rt.access_mode(), AccessMode::FullAccess);
        Ok(())
    }

    #[test]
    fn turn_override_only_narrows_the_live_access_mode() {
        use super::effective_turn_access_mode as eff;
        assert_eq!(
            eff(Some(AccessMode::WorkspaceWrite), AccessMode::FullAccess),
            AccessMode::WorkspaceWrite
        );
        assert_eq!(
            eff(Some(AccessMode::ReadOnly), AccessMode::FullAccess),
            AccessMode::ReadOnly
        );
        assert_eq!(
            eff(Some(AccessMode::FullAccess), AccessMode::WorkspaceWrite),
            AccessMode::WorkspaceWrite
        );
        assert_eq!(
            eff(Some(AccessMode::WorkspaceWrite), AccessMode::ReadOnly),
            AccessMode::ReadOnly
        );
        assert_eq!(eff(None, AccessMode::FullAccess), AccessMode::FullAccess);
        assert_eq!(eff(None, AccessMode::ReadOnly), AccessMode::ReadOnly);
    }

    #[test]
    fn spawn_tools_are_denied_in_read_only_and_no_path_reads_respect_read_slices()
    -> Result<(), Box<dyn std::error::Error>> {
        let tmp = tempfile::tempdir()?;
        let slice = tmp.path().join("slice");
        std::fs::create_dir_all(&slice)?;
        let mut sliced = SandboxPolicy::workspace_default(tmp.path().to_path_buf());
        sliced.allowed_read_paths = Some(vec![slice]);
        let policy = PolicyEngine::new(sliced)?;
        let eval = |name: &str, args: serde_json::Value, mode, defaults_to_root| {
            HarnessRuntime::evaluate_tool_policy_with(
                &policy,
                None,
                name,
                &args,
                mode,
                defaults_to_root,
            )
        };

        assert!(matches!(
            eval(
                super::SPAWN_SUBAGENT_TOOL_NAME,
                json!({}),
                AccessMode::ReadOnly,
                false
            ),
            PolicyDecision::Deny { .. }
        ));
        assert!(matches!(
            eval(
                super::SPAWN_TEAM_TOOL_NAME,
                json!({}),
                AccessMode::ReadOnly,
                false
            ),
            PolicyDecision::Deny { .. }
        ));
        assert!(matches!(
            eval("grep_search", json!({}), AccessMode::ReadOnly, true),
            PolicyDecision::Deny { .. }
        ));
        assert_eq!(
            eval(
                "grep_search",
                json!({"path": "slice"}),
                AccessMode::ReadOnly,
                true
            ),
            PolicyDecision::Allow
        );
        assert_eq!(
            eval(
                "skill_read",
                json!({"name": "x"}),
                AccessMode::ReadOnly,
                false
            ),
            PolicyDecision::Allow
        );
        Ok(())
    }

    struct SpawnStub;

    #[async_trait::async_trait]
    impl agent_core::Tool for SpawnStub {
        fn name(&self) -> &'static str {
            super::SPAWN_SUBAGENT_TOOL_NAME
        }
        fn description(&self) -> &'static str {
            "spawns"
        }
        fn input_schema(&self) -> serde_json::Value {
            json!({"type": "object"})
        }
        fn approval_kind(&self) -> Option<ApprovalKind> {
            None
        }
        async fn execute(
            &self,
            _input: serde_json::Value,
            _ctx: &agent_core::ToolContext,
        ) -> Result<agent_protocol::ToolOutputEnvelope, agent_core::CoreError> {
            Ok(agent_protocol::ToolOutputEnvelope::from_output(
                Some(0),
                0,
                "spawned".to_owned(),
                String::new(),
            ))
        }
    }

    #[tokio::test]
    async fn spawn_tools_only_run_in_team_mode() -> Result<(), Box<dyn std::error::Error>> {
        use agent_protocol::{ItemId, ThreadCreateParams, TurnId};

        let tmp = tempfile::tempdir()?;
        let mut tools = ToolRegistry::new();
        tools.register(Arc::new(SpawnStub));
        let rt = HarnessRuntime::new(
            Arc::new(MockProvider::new(Vec::new())),
            Arc::new(tools),
            Arc::new(PolicyEngine::new(SandboxPolicy::workspace_default(
                tmp.path().to_path_buf(),
            ))?),
            Arc::new(ApprovalBroker::default()),
            JsonlSessionStore::new(tmp.path().join("sessions")),
            ContextCompactor::new(32_000, 8),
            HarnessConfig::new(tmp.path().to_path_buf(), "test-model"),
        );
        let thread = rt.create_thread(ThreadCreateParams::default())?;
        let hidden = rt
            .execute_tool_with_policy(
                &thread.thread_id,
                &TurnId::new_v4(),
                &ItemId::new_v4(),
                super::SPAWN_SUBAGENT_TOOL_NAME,
                json!({}),
            )
            .await;
        assert!(matches!(
            hidden,
            Err(crate::error::HarnessError::Core(
                agent_core::CoreError::ToolNotFound(_)
            ))
        ));

        rt.set_thread_team_mode(&thread.thread_id, true);
        let shown = rt
            .execute_tool_with_policy(
                &thread.thread_id,
                &TurnId::new_v4(),
                &ItemId::new_v4(),
                super::SPAWN_SUBAGENT_TOOL_NAME,
                json!({}),
            )
            .await?;
        assert_eq!(shown.stdout, "spawned");
        Ok(())
    }

    struct FileWriteStub;

    #[async_trait::async_trait]
    impl agent_core::Tool for FileWriteStub {
        fn name(&self) -> &'static str {
            "write_file"
        }
        fn description(&self) -> &'static str {
            "writes a file"
        }
        fn input_schema(&self) -> serde_json::Value {
            json!({"type": "object", "properties": {"path": {"type": "string"}}})
        }
        fn approval_kind(&self) -> Option<ApprovalKind> {
            Some(ApprovalKind::FileWrite)
        }
        async fn execute(
            &self,
            input: serde_json::Value,
            ctx: &agent_core::ToolContext,
        ) -> Result<agent_protocol::ToolOutputEnvelope, agent_core::CoreError> {
            let rel = input
                .get("path")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("out.txt");
            std::fs::write(ctx.workspace_dir.join(rel), "x")?;
            Ok(agent_protocol::ToolOutputEnvelope::from_output(
                Some(0),
                0,
                "ok".to_owned(),
                String::new(),
            ))
        }
    }

    #[tokio::test]
    async fn turn_level_workspace_write_is_enforced_under_global_full_access()
    -> Result<(), Box<dyn std::error::Error>> {
        use agent_core::{SessionRecord, StreamEvent, ToolCallRequest};
        use agent_protocol::{HarnessEvent, ThreadCreateParams, TurnId};

        let tmp = tempfile::tempdir()?;
        let provider = Arc::new(MockProvider::new(vec![
            vec![Ok(StreamEvent::ToolCall(ToolCallRequest {
                id: "call_w".to_owned(),
                name: "write_file".to_owned(),
                arguments: json!({"path": "out.txt"}),
            }))],
            vec![Ok(StreamEvent::TextDelta("done".to_owned()))],
        ]));
        let mut tools = ToolRegistry::new();
        tools.register(Arc::new(FileWriteStub));
        let policy = PolicyEngine::new(SandboxPolicy::workspace_default(tmp.path().to_path_buf()))?;
        let rt = HarnessRuntime::new(
            provider.clone(),
            Arc::new(tools),
            Arc::new(policy),
            Arc::new(ApprovalBroker::new(std::time::Duration::from_millis(50))),
            JsonlSessionStore::new(tmp.path().join("sessions")),
            ContextCompactor::new(32_000, 8),
            HarnessConfig::new(tmp.path().to_path_buf(), "test-model"),
        );
        rt.set_access_mode(AccessMode::FullAccess);
        let thread = rt.create_thread(ThreadCreateParams::default())?;

        let reply = rt
            .run_turn_with_access_mode(
                &thread.thread_id,
                &TurnId::new_v4(),
                "write it".to_owned(),
                None,
                None,
                Some(AccessMode::WorkspaceWrite),
            )
            .await?;
        assert_eq!(reply, "done");
        assert!(
            !tmp.path().join("out.txt").exists(),
            "the write must wait for approval instead of running as full access"
        );
        let (_, records) = rt.resume_thread(&thread.thread_id)?;
        assert!(records.iter().any(|rec| matches!(
            rec,
            SessionRecord::Event(HarnessEvent::ApprovalRequested { .. })
        )));
        let requests = provider.recorded_requests().await;
        assert!(
            requests
                .iter()
                .all(|req| req.access_mode == Some(AccessMode::WorkspaceWrite))
        );
        Ok(())
    }
}
