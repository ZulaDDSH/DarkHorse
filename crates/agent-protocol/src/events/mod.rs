use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::approval::{ApprovalDecision, ApprovalRequest};
use crate::hierarchy::{SessionStatus, TaskDag};
use crate::ids::{ApprovalId, ItemId, ProjectId, SessionId, SubAgentId, ThreadId, TurnId};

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
}
