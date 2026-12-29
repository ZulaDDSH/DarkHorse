use std::path::PathBuf;

use agent_protocol::{
    AccessMode, ApprovalRequest, ConnectorStatus, FrameStatus, HierarchySnapshotResult, ItemId,
    McpServerConfig, SessionRecoverySummary, ThreadId, ThreadRecoveryState, ThreadSummary,
    ToolOutputEnvelope, TurnId,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const MAX_BOARD_MESSAGES: usize = 200;

pub const MAX_ITEMS_PER_THREAD: usize = 150;

pub const MAX_DIFF_ENTRIES: usize = 100;

pub const EMBEDDED_HARNESS_URL: &str = "embedded://local";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DesktopConfig {
    pub harness_url: String,
    pub workspace: Option<PathBuf>,
    pub spawn_harness: bool,
    #[serde(default)]
    pub remote_harness_url: Option<String>,
}

impl Default for DesktopConfig {
    fn default() -> Self {
        Self {
            harness_url: EMBEDDED_HARNESS_URL.to_owned(),
            workspace: None,
            spawn_harness: false,
            remote_harness_url: None,
        }
    }
}

impl DesktopConfig {
    pub fn new_remote(harness_url: impl Into<String>, workspace: Option<PathBuf>) -> Self {
        let harness_url = harness_url.into();
        Self {
            harness_url: harness_url.clone(),
            workspace,
            spawn_harness: false,
            remote_harness_url: Some(harness_url),
        }
    }

    pub fn is_embedded(&self) -> bool {
        self.remote_harness_url.is_none() && self.harness_url.starts_with("embedded://")
    }

    /// Harness URL safe for logs, status text and error messages.
    pub fn display_harness_url(&self) -> String {
        redact_url_token(&self.harness_url)
    }
}

/// Replaces the value of any `token` query parameter so the harness auth token is
/// not written to logs or shown in the UI.
pub(crate) fn redact_url_token(url: &str) -> String {
    let Some((base, rest)) = url.split_once('?') else {
        return url.to_owned();
    };
    let (query, fragment) = match rest.split_once('#') {
        Some((q, f)) => (q, Some(f)),
        None => (rest, None),
    };
    let redacted: Vec<String> = query
        .split('&')
        .map(|pair| {
            let key = pair.split_once('=').map_or(pair, |(k, _)| k);
            if key.eq_ignore_ascii_case("token") {
                format!("{key}=[redacted]")
            } else {
                pair.to_owned()
            }
        })
        .collect();
    let mut out = format!("{base}?{}", redacted.join("&"));
    if let Some(frag) = fragment {
        out.push('#');
        out.push_str(frag);
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum HarnessConnectionState {
    Connecting,
    Connected,
    Disconnected,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GoalSummary {
    pub title: String,
    pub subtitle: String,
}

impl Default for GoalSummary {
    fn default() -> Self {
        Self {
            title: "DarkHorse".to_owned(),
            subtitle: "Connect to agent-harness to stream live threads, swarm tasks, diffs, and approvals.".to_owned(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum TaskStatus {
    Running,
    Waiting,
    Done,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SwarmTaskItem {
    pub id: String,
    pub thread_id: String,
    pub title: String,
    pub current_action: String,
    pub agent: String,
    pub role: String,
    pub status: TaskStatus,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardMessage {
    pub seq: u64,
    pub timestamp: DateTime<Utc>,
    pub agent: String,
    pub role: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamMember {
    pub id: String,
    pub name: String,
    pub role: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    pub model: String,
    pub state: String,
    pub current_action: String,
    pub steps_used: u64,
    pub steps_budget: u64,
    pub tokens_used: u64,
    pub tokens_budget: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[non_exhaustive]
pub enum ThreadItem {
    UserMessage {
        item_id: String,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        frame_id: Option<u64>,
        timestamp: DateTime<Utc>,
    },
    AssistantText {
        item_id: ItemId,
        turn_id: TurnId,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        status: Option<FrameStatus>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        frame_id: Option<u64>,
        timestamp: DateTime<Utc>,
    },
    ToolCall {
        item_id: ItemId,
        turn_id: TurnId,
        tool_name: String,
        arguments: Value,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output: Option<ToolOutputEnvelope>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        status: Option<FrameStatus>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        frame_id: Option<u64>,
        is_error: bool,
        completed: bool,
        timestamp: DateTime<Utc>,
    },
    SystemNote {
        item_id: String,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        frame_id: Option<u64>,
        timestamp: DateTime<Utc>,
    },
}

impl ThreadItem {
    #[must_use]
    pub const fn frame_id(&self) -> Option<u64> {
        match self {
            Self::UserMessage { frame_id, .. }
            | Self::AssistantText { frame_id, .. }
            | Self::ToolCall { frame_id, .. }
            | Self::SystemNote { frame_id, .. } => *frame_id,
        }
    }

    pub fn set_frame_id(&mut self, frame_id: Option<u64>) {
        match self {
            Self::UserMessage { frame_id: slot, .. }
            | Self::AssistantText { frame_id: slot, .. }
            | Self::ToolCall { frame_id: slot, .. }
            | Self::SystemNote { frame_id: slot, .. } => *slot = frame_id,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadTelemetry {
    pub context_tokens: u64,
    pub max_context_tokens: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cached_input_tokens: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_micro_usd: Option<u64>,
    pub tool_calls: u64,
    pub total_tool_duration_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u64>,
    #[serde(default)]
    pub context_overflowed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveGoalState {
    pub goal_id: String,
    pub goal: String,
    pub status: String,
    pub iteration: u32,
    pub max_iterations: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_summary: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadView {
    pub summary: ThreadSummary,
    pub status_label: String,
    pub active_turn_id: Option<TurnId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_thread_id: Option<ThreadId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fork_from_frame_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_state: Option<ThreadRecoveryState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_goal: Option<ActiveGoalState>,
    #[serde(default)]
    pub team_mode: bool,
    #[serde(default)]
    pub telemetry: ThreadTelemetry,
    pub items: Vec<ThreadItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffEntry {
    pub id: String,
    pub path: String,
    pub status: String,
    pub unified_diff: String,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingApproval {
    pub thread_id: ThreadId,
    pub turn_id: TurnId,
    pub request: ApprovalRequest,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealthResponse {
    pub status: String,
    pub version: String,
    pub harness_url: String,
    pub harness_connected: bool,
    pub harness_status: HarnessConnectionState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<String>,
    pub uptime_secs: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelUsageEntry {
    pub model: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cached_input_tokens: u64,
    pub requests: u64,
    pub cost_micro_usd: u64,
    pub last_used_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StudioSnapshot {
    pub harness_url: String,
    pub harness_connected: bool,
    pub harness_status: HarnessConnectionState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<String>,
    pub goal: GoalSummary,
    pub threads: Vec<ThreadView>,
    pub tasks: Vec<SwarmTaskItem>,
    pub board_messages: Vec<BoardMessage>,
    pub members: Vec<TeamMember>,
    pub pending_approvals: Vec<PendingApproval>,
    pub connectors: Vec<ConnectorStatus>,
    pub mcp_servers: Vec<McpServerConfig>,
    pub diffs: Vec<DiffEntry>,
    pub plan_markdown: String,
    #[serde(default)]
    pub hierarchy: HierarchySnapshotResult,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_summary: Option<SessionRecoverySummary>,
    #[serde(default)]
    pub access_mode: AccessMode,
    #[serde(default)]
    pub model_usage: Vec<ModelUsageEntry>,
}
