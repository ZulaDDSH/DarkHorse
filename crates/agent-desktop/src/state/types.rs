use std::path::PathBuf;

use agent_protocol::{
    ApprovalRequest, ConnectorStatus, HierarchySnapshotResult, ItemId, McpServerConfig, ThreadId,
    ThreadSummary, ToolOutputEnvelope, TurnId,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const MAX_BOARD_MESSAGES: usize = 500;

pub const MAX_ITEMS_PER_THREAD: usize = 500;

pub const MAX_DIFF_ENTRIES: usize = 200;

pub const MAX_CLIENT_WS_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone)]
pub struct DesktopConfig {
    pub host: String,
    pub port: u16,
    pub harness_url: String,
    pub workspace: Option<PathBuf>,
    pub open_browser: bool,
}

impl Default for DesktopConfig {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".to_owned(),
            port: 7879,
            harness_url: "ws://127.0.0.1:7878/ws".to_owned(),
            workspace: None,
            open_browser: false,
        }
    }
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
            title: "DarkHorse Studio".to_owned(),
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
        timestamp: DateTime<Utc>,
    },
    AssistantText {
        item_id: ItemId,
        turn_id: TurnId,
        text: String,
        timestamp: DateTime<Utc>,
    },
    ToolCall {
        item_id: ItemId,
        turn_id: TurnId,
        tool_name: String,
        arguments: Value,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output: Option<ToolOutputEnvelope>,
        is_error: bool,
        completed: bool,
        timestamp: DateTime<Utc>,
    },
    SystemNote {
        item_id: String,
        text: String,
        timestamp: DateTime<Utc>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadView {
    pub summary: ThreadSummary,
    pub status_label: String,
    pub active_turn_id: Option<TurnId>,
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
    pub connected_clients: usize,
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
}
