use std::collections::{BTreeMap, VecDeque};

use agent_protocol::{
    AccessMode, ConnectorStatus, HierarchySnapshotResult, McpServerConfig, SessionRecoverySummary,
};

use super::types::{
    BoardMessage, DesktopConfig, DiffEntry, GoalSummary, HarnessConnectionState, ModelUsageEntry,
    PendingApproval, StudioSnapshot, SwarmTaskItem, TeamMember, ThreadView,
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
    pub(crate) access_mode: AccessMode,
    pub(crate) model_usage: BTreeMap<String, ModelUsageEntry>,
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
            harness_url: config.display_harness_url(),
            harness_status: if embedded {
                HarnessConnectionState::Connecting
            } else {
                HarnessConnectionState::Disconnected
            },
            last_error: if embedded {
                Some("Starting the in-process agent-harness".to_owned())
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
            access_mode: AccessMode::WorkspaceWrite,
            model_usage: BTreeMap::new(),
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

    pub fn set_access_mode(&mut self, mode: AccessMode) {
        self.access_mode = mode;
    }

    pub fn snapshot(&self) -> StudioSnapshot {
        let mut threads: Vec<ThreadView> = self.threads.values().cloned().collect();
        threads.sort_by_key(|view| std::cmp::Reverse(view.summary.updated_at));
        for thread in &mut threads {
            if thread.items.len() > super::types::MAX_ITEMS_PER_THREAD {
                let excess = thread.items.len() - super::types::MAX_ITEMS_PER_THREAD;
                thread.items.drain(0..excess);
            }
        }

        let mut tasks: Vec<SwarmTaskItem> = self.tasks.values().cloned().collect();
        tasks.sort_by_key(|task| std::cmp::Reverse(task.updated_at));

        let mut model_usage: Vec<ModelUsageEntry> = self.model_usage.values().cloned().collect();
        model_usage.sort_by_key(|entry| {
            std::cmp::Reverse(entry.input_tokens.saturating_add(entry.output_tokens))
        });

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
            access_mode: self.access_mode,
            model_usage,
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

#[cfg(test)]
mod tests {
    use agent_protocol::{AccessMode, ThreadId};
    use chrono::Utc;

    use super::*;
    use crate::state::types::redact_url_token;

    #[test]
    fn harness_token_is_redacted_from_snapshot_url() {
        let config = DesktopConfig::new_remote("ws://127.0.0.1:7878/ws?token=s3cr3t", None);
        let store = StudioStore::new(&config);
        let shown = store.snapshot().harness_url;
        assert!(!shown.contains("s3cr3t"));
        assert_eq!(shown, "ws://127.0.0.1:7878/ws?token=[redacted]");
        assert_eq!(config.harness_url, "ws://127.0.0.1:7878/ws?token=s3cr3t");
    }

    #[test]
    fn redact_url_token_only_touches_token_param() {
        assert_eq!(
            redact_url_token("ws://h:1/ws?a=1&Token=xyz&b=2#frag"),
            "ws://h:1/ws?a=1&Token=[redacted]&b=2#frag"
        );
        assert_eq!(redact_url_token("ws://h:1/ws"), "ws://h:1/ws");
        assert_eq!(
            redact_url_token("ws://h:1/ws?mytoken=1"),
            "ws://h:1/ws?mytoken=1"
        );
        assert_eq!(redact_url_token("embedded://local"), "embedded://local");
    }

    #[test]
    fn tracks_model_usage_and_access_mode_in_snapshot() {
        let mut store = StudioStore::new(&DesktopConfig::default());
        assert_eq!(store.snapshot().access_mode, AccessMode::WorkspaceWrite);

        store.set_access_mode(AccessMode::FullAccess);
        assert_eq!(store.snapshot().access_mode, AccessMode::FullAccess);

        let tid = ThreadId::new("thread-usage-test");
        let now = Utc::now();
        store.record_usage(&tid, "gpt-5.4", 1_000, 250, 200, 0, Some(5_000), now);
        store.record_usage(&tid, "gpt-5.4", 500, 100, 100, 0, Some(2_500), now);
        store.record_usage(
            &tid,
            "claude-sonnet-4-6",
            800,
            300,
            400,
            0,
            Some(4_000),
            now,
        );

        let snap = store.snapshot();
        assert_eq!(snap.model_usage.len(), 2);
        assert_eq!(snap.model_usage[0].model, "gpt-5.4");
        assert_eq!(snap.model_usage[0].input_tokens, 1_500);
        assert_eq!(snap.model_usage[0].output_tokens, 350);
        assert_eq!(snap.model_usage[0].cached_input_tokens, 300);
        assert_eq!(snap.model_usage[0].requests, 2);
        assert_eq!(snap.model_usage[0].cost_micro_usd, 7_500);

        assert_eq!(snap.model_usage[1].model, "claude-sonnet-4-6");
        assert_eq!(snap.model_usage[1].requests, 1);
    }
}
