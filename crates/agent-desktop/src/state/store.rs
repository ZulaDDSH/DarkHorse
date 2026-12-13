use std::collections::{BTreeMap, VecDeque};

use agent_protocol::{
    ConnectorStatus, HierarchySnapshotResult, McpServerConfig, SessionRecoverySummary,
};

use super::types::{
    BoardMessage, DesktopConfig, DiffEntry, GoalSummary, HarnessConnectionState, PendingApproval,
    StudioSnapshot, SwarmTaskItem, TeamMember, ThreadView,
};

#[derive(Debug)]
pub struct StudioStore {
    pub(crate) harness_url: String,
    pub(crate) harness_status: HarnessConnectionState,
    pub(crate) last_error: Option<String>,
    pub(crate) workspace: Option<String>,
    pub(crate) goal: GoalSummary,
    pub(crate) threads: BTreeMap<String, ThreadView>,
    pub(crate) tasks: BTreeMap<String, SwarmTaskItem>,
    pub(crate) board_messages: VecDeque<BoardMessage>,
    pub(crate) members: BTreeMap<String, TeamMember>,
    pub(crate) pending_approvals: BTreeMap<String, PendingApproval>,
    pub(crate) connectors: Vec<ConnectorStatus>,
    pub(crate) mcp_servers: Vec<McpServerConfig>,
    pub(crate) diffs: VecDeque<DiffEntry>,
    pub(crate) plan_markdown: String,
    pub(crate) hierarchy: HierarchySnapshotResult,
    pub(crate) recovery_summary: Option<SessionRecoverySummary>,
    pub(crate) next_board_seq: u64,
}

impl StudioStore {
    pub fn new(config: &DesktopConfig) -> Self {
        let workspace = config
            .workspace
            .as_ref()
            .map(|path| path.to_string_lossy().into_owned());

        let embedded = config.is_embedded();
        Self {
            harness_url: config.harness_url.clone(),
            harness_status: if embedded {
                HarnessConnectionState::Connected
            } else {
                HarnessConnectionState::Disconnected
            },
            last_error: if embedded {
                None
            } else {
                Some("Not connected to agent-harness yet".to_owned())
            },
            workspace,
            goal: GoalSummary::default(),
            threads: BTreeMap::new(),
            tasks: BTreeMap::new(),
            board_messages: VecDeque::new(),
            members: BTreeMap::new(),
            pending_approvals: BTreeMap::new(),
            connectors: default_connectors(),
            mcp_servers: Vec::new(),
            diffs: VecDeque::new(),
            plan_markdown: String::new(),
            hierarchy: HierarchySnapshotResult::default(),
            recovery_summary: None,
            next_board_seq: 1,
        }
    }

    pub fn harness_url(&self) -> &str {
        &self.harness_url
    }

    pub fn harness_status(&self) -> HarnessConnectionState {
        self.harness_status
    }

    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    pub fn snapshot(&self) -> StudioSnapshot {
        let mut threads: Vec<ThreadView> = self.threads.values().cloned().collect();
        threads.sort_by_key(|view| std::cmp::Reverse(view.summary.updated_at));

        let mut tasks: Vec<SwarmTaskItem> = self.tasks.values().cloned().collect();
        tasks.sort_by_key(|task| std::cmp::Reverse(task.updated_at));

        StudioSnapshot {
            harness_url: self.harness_url.clone(),
            harness_connected: self.harness_status == HarnessConnectionState::Connected,
            harness_status: self.harness_status,
            last_error: self.last_error.clone(),
            workspace: self.workspace.clone(),
            goal: self.goal.clone(),
            threads,
            tasks,
            board_messages: self.board_messages.iter().cloned().collect(),
            members: self.members.values().cloned().collect(),
            pending_approvals: self.pending_approvals.values().cloned().collect(),
            connectors: self.connectors.clone(),
            mcp_servers: self.mcp_servers.clone(),
            diffs: self.diffs.iter().cloned().collect(),
            plan_markdown: self.plan_markdown.clone(),
            hierarchy: self.hierarchy.clone(),
            recovery_summary: self.recovery_summary.clone(),
        }
    }
}

fn default_connectors() -> Vec<ConnectorStatus> {
    use agent_protocol::{AuthMode, ProviderKind};

    let pending = || Some("Waiting for agent-harness connector/status".to_owned());
    vec![
        ConnectorStatus {
            provider: ProviderKind::Anthropic,
            auth_mode: AuthMode::OAuth,
            connected: false,
            account_label: None,
            model: None,
            error: pending(),
            accounts: Vec::new(),
            active_account_id: None,
            usage: None,
            available_models: Vec::new(),
            cli_package: None,
        },
        ConnectorStatus {
            provider: ProviderKind::OpenAi,
            auth_mode: AuthMode::ApiKey,
            connected: false,
            account_label: None,
            model: None,
            error: pending(),
            accounts: Vec::new(),
            active_account_id: None,
            usage: None,
            available_models: Vec::new(),
            cli_package: None,
        },
        ConnectorStatus {
            provider: ProviderKind::OpenAiCompatible,
            auth_mode: AuthMode::ApiKey,
            connected: false,
            account_label: None,
            model: None,
            error: pending(),
            accounts: Vec::new(),
            active_account_id: None,
            usage: None,
            available_models: Vec::new(),
            cli_package: None,
        },
        ConnectorStatus {
            provider: ProviderKind::Custom("freebuff".to_owned()),
            auth_mode: AuthMode::Cli,
            connected: false,
            account_label: None,
            model: None,
            error: pending(),
            accounts: Vec::new(),
            active_account_id: None,
            usage: None,
            available_models: Vec::new(),
            cli_package: None,
        },
        ConnectorStatus {
            provider: ProviderKind::Custom("opencode".to_owned()),
            auth_mode: AuthMode::Cli,
            connected: false,
            account_label: None,
            model: None,
            error: pending(),
            accounts: Vec::new(),
            active_account_id: None,
            usage: None,
            available_models: Vec::new(),
            cli_package: None,
        },
        ConnectorStatus {
            provider: ProviderKind::Custom("github-mcp".to_owned()),
            auth_mode: AuthMode::Cli,
            connected: false,
            account_label: None,
            model: None,
            error: pending(),
            accounts: Vec::new(),
            active_account_id: None,
            usage: None,
            available_models: Vec::new(),
            cli_package: None,
        },
    ]
}
