use agent_protocol::{SubAgentId, ThreadId};
use chrono::DateTime;
use chrono::Utc;

use crate::state::StudioStore;
use crate::state::types::TaskStatus;

impl StudioStore {
    pub(crate) fn on_swarm_progress(
        &mut self,
        thread_id: &ThreadId,
        sub_agent_id: &SubAgentId,
        role: &str,
        status: &str,
        message: Option<&str>,
        now: DateTime<Utc>,
    ) {
        self.apply_swarm_progress(thread_id, sub_agent_id, role, status, message, now);
    }

    pub(crate) fn apply_swarm_progress(
        &mut self,
        thread_id: &ThreadId,
        sub_agent_id: &SubAgentId,
        role: &str,
        status: &str,
        message: Option<&str>,
        now: DateTime<Utc>,
    ) {
        let agent_name = sub_agent_id.as_str();
        let action = message.unwrap_or(status);
        let lower = status.to_ascii_lowercase();
        let task_status = if lower.contains("done") || lower.contains("complete") {
            TaskStatus::Done
        } else if lower.contains("fail") || lower.contains("error") {
            TaskStatus::Failed
        } else if lower.contains("wait") || lower.contains("idle") {
            TaskStatus::Waiting
        } else {
            TaskStatus::Running
        };

        self.upsert_swarm_task(thread_id, sub_agent_id, role, action, task_status, now);

        let member_state = match task_status {
            TaskStatus::Running => "working",
            TaskStatus::Waiting => "waiting",
            TaskStatus::Done => "done",
            TaskStatus::Failed => "failed",
        };
        self.upsert_member(agent_name, role, member_state, action);
        if let Some(message) = message {
            self.push_board_message(agent_name, role, message);
        }
    }
}
