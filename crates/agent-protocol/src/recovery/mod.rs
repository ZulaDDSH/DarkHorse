use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::ids::{ApprovalId, ItemId, ThreadId, TurnId};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum FrameStatus {
    Pending,
    Running,
    Completed,
    Failed,
    Interrupted,
    InterruptedByRestart,
}

impl FrameStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Interrupted => "interrupted",
            Self::InterruptedByRestart => "interrupted_by_restart",
        }
    }

    pub const fn is_interrupted(self) -> bool {
        matches!(self, Self::Interrupted | Self::InterruptedByRestart)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ThreadRecoveryState {
    Clean,
    AutoResuming,
    AwaitingApproval,
    Interrupted,
}

impl ThreadRecoveryState {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Clean => "clean",
            Self::AutoResuming => "auto_resuming",
            Self::AwaitingApproval => "awaiting_approval",
            Self::Interrupted => "interrupted",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InterruptedToolInfo {
    pub item_id: ItemId,
    pub tool_name: String,
    pub status: FrameStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadRecoverySummary {
    pub thread_id: ThreadId,
    pub state: ThreadRecoveryState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interrupted_turn_id: Option<TurnId>,
    #[serde(default)]
    pub auto_resumed: bool,
    #[serde(default)]
    pub rehydrated_approval_ids: Vec<ApprovalId>,
    #[serde(default)]
    pub interrupted_tools: Vec<InterruptedToolInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionRecoverySummary {
    #[serde(default)]
    pub threads: Vec<ThreadRecoverySummary>,
    #[serde(default)]
    pub rehydrated_approvals: usize,
    #[serde(default)]
    pub auto_resumed_turns: usize,
    #[serde(default)]
    pub interrupted_tools: usize,
    pub recovered_at: DateTime<Utc>,
}

impl SessionRecoverySummary {
    pub fn empty() -> Self {
        Self {
            threads: Vec::new(),
            rehydrated_approvals: 0,
            auto_resumed_turns: 0,
            interrupted_tools: 0,
            recovered_at: Utc::now(),
        }
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn frame_status_and_recovery_summary_round_trip() {
        assert_eq!(FrameStatus::Interrupted.as_str(), "interrupted");
        assert_eq!(
            FrameStatus::InterruptedByRestart.as_str(),
            "interrupted_by_restart"
        );
        assert!(FrameStatus::Interrupted.is_interrupted());
        assert!(FrameStatus::InterruptedByRestart.is_interrupted());
        assert!(!FrameStatus::Completed.is_interrupted());

        let summary = SessionRecoverySummary {
            threads: vec![ThreadRecoverySummary {
                thread_id: ThreadId::new_v4(),
                state: ThreadRecoveryState::AutoResuming,
                interrupted_turn_id: Some(TurnId::new_v4()),
                auto_resumed: true,
                rehydrated_approval_ids: vec![ApprovalId::new_v4()],
                interrupted_tools: vec![InterruptedToolInfo {
                    item_id: ItemId::new_v4(),
                    tool_name: "shell".to_owned(),
                    status: FrameStatus::InterruptedByRestart,
                    reason: Some("daemon restarted mid-execution".to_owned()),
                }],
            }],
            rehydrated_approvals: 1,
            auto_resumed_turns: 1,
            interrupted_tools: 1,
            recovered_at: Utc::now(),
        };

        let json = serde_json::to_value(&summary).expect("serialize summary");
        assert_eq!(json["threads"][0]["state"], "auto_resuming");
        assert_eq!(
            json["threads"][0]["interrupted_tools"][0]["status"],
            "interrupted_by_restart"
        );
        let decoded: SessionRecoverySummary =
            serde_json::from_value(json).expect("deserialize summary");
        assert_eq!(decoded, summary);
    }
}
