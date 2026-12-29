use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::approval::{ApprovalDecision, ApprovalRequest};
use crate::board::BoardCard;
use crate::budget::BudgetEnforcementMode;
use crate::hierarchy::{SessionStatus, TaskDag};
use crate::hooks::HookExecutionRecord;
use crate::ids::{ApprovalId, ItemId, ProjectId, SessionId, SubAgentId, ThreadId, TurnId};
use crate::recovery::{FrameStatus, SessionRecoverySummary};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolOutputEnvelope {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    pub duration_ms: u64,
    pub truncated: bool,
    pub total_bytes: usize,
    pub total_lines: usize,
    pub stdout: String,
    pub stderr: String,
}

impl ToolOutputEnvelope {
    pub fn from_output(
        exit_code: Option<i32>,
        duration_ms: u64,
        stdout: String,
        stderr: String,
    ) -> Self {
        let total_bytes = stdout.len().saturating_add(stderr.len());
        let total_lines = stdout
            .lines()
            .count()
            .saturating_add(stderr.lines().count());
        Self {
            exit_code,
            duration_ms,
            truncated: false,
            total_bytes,
            total_lines,
            stdout,
            stderr,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[non_exhaustive]
pub enum HarnessEvent {
    ThreadCreated {
        thread_id: ThreadId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        created_at: DateTime<Utc>,
    },

    TurnStarted {
        thread_id: ThreadId,
        turn_id: TurnId,
        started_at: DateTime<Utc>,
    },

    UserMessage {
        thread_id: ThreadId,
        turn_id: TurnId,
        item_id: ItemId,
        text: String,
        timestamp: DateTime<Utc>,
    },

    UsageUpdated {
        thread_id: ThreadId,
        turn_id: TurnId,
        model: String,
        input_tokens: u64,
        output_tokens: u64,
        #[serde(default)]
        cache_read_input_tokens: u64,
        #[serde(default)]
        cache_creation_input_tokens: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cost_micro_usd: Option<u64>,
        /// Window the server reports or the user set.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        context_window: Option<u64>,
        #[serde(default)]
        context_overflowed: bool,
    },

    TextDelta {
        thread_id: ThreadId,
        turn_id: TurnId,
        item_id: ItemId,
        delta: String,
    },

    ToolCallStarted {
        thread_id: ThreadId,
        turn_id: TurnId,
        item_id: ItemId,
        tool_name: String,
        arguments: Value,
    },

    ToolCallCompleted {
        thread_id: ThreadId,
        turn_id: TurnId,
        item_id: ItemId,
        tool_name: String,
        output: ToolOutputEnvelope,
        is_error: bool,
    },

    ApprovalRequested {
        thread_id: ThreadId,
        turn_id: TurnId,
        request: ApprovalRequest,
    },

    ApprovalResolved {
        thread_id: ThreadId,
        turn_id: TurnId,
        approval_id: ApprovalId,
        decision: ApprovalDecision,
    },

    ContextCompacted {
        thread_id: ThreadId,
        turn_id: TurnId,
        before_tokens: u64,
        after_tokens: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        summary: Option<String>,
    },

    SwarmProgress {
        thread_id: ThreadId,
        turn_id: TurnId,
        sub_agent_id: SubAgentId,
        role: String,
        status: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message: Option<String>,
    },

    TurnCompleted {
        thread_id: ThreadId,
        turn_id: TurnId,
        completed_at: DateTime<Utc>,
    },

    TurnFailed {
        thread_id: ThreadId,
        turn_id: TurnId,
        error: String,
        failed_at: DateTime<Utc>,
    },

    SessionUpdated {
        project_id: ProjectId,
        session_id: SessionId,
        status: SessionStatus,
        task_dag: TaskDag,
    },

    ThreadUpdated {
        thread_id: ThreadId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        active_model: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pending_model: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent_thread_id: Option<ThreadId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fork_from_frame_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        team_mode: Option<bool>,
        updated_at: DateTime<Utc>,
    },

    TurnInterrupted {
        thread_id: ThreadId,
        turn_id: TurnId,
        status: FrameStatus,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
        interrupted_at: DateTime<Utc>,
    },

    ToolInterruptedByRestart {
        thread_id: ThreadId,
        turn_id: TurnId,
        item_id: ItemId,
        tool_name: String,
        status: FrameStatus,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
        interrupted_at: DateTime<Utc>,
    },

    SessionRecovered {
        summary: SessionRecoverySummary,
    },

    ThreadRewound {
        thread_id: ThreadId,
        frame_id: u64,
        restored_files: usize,
        truncated_frames: usize,
        rewound_at: DateTime<Utc>,
    },

    GoalStarted {
        thread_id: ThreadId,
        goal_id: String,
        goal: String,
        max_iterations: u32,
        started_at: DateTime<Utc>,
    },

    GoalReviewing {
        thread_id: ThreadId,
        goal_id: String,
        iteration: u32,
        max_iterations: u32,
        message: String,
    },

    GoalFollowUpSent {
        thread_id: ThreadId,
        goal_id: String,
        iteration: u32,
        max_iterations: u32,
        prompt: String,
    },

    GoalCompleted {
        thread_id: ThreadId,
        goal_id: String,
        iterations: u32,
        summary: String,
        completed_at: DateTime<Utc>,
    },

    GoalStopped {
        thread_id: ThreadId,
        goal_id: String,
        iterations: u32,
        reason: String,
        stopped_at: DateTime<Utc>,
    },

    HookExecuted {
        thread_id: ThreadId,
        turn_id: TurnId,
        item_id: ItemId,
        record: HookExecutionRecord,
        timestamp: DateTime<Utc>,
    },

    BoardUpdated {
        project_id: ProjectId,
        card: Box<BoardCard>,
        updated_at: DateTime<Utc>,
    },

    BudgetWarning {
        provider: String,
        date_utc: String,
        used_tokens: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_tokens: Option<u64>,
        used_micro_usd: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_micro_usd: Option<u64>,
        pct_used: u8,
        mode: BudgetEnforcementMode,
        paused: bool,
        timestamp: DateTime<Utc>,
    },
}
