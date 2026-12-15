use agent_protocol::{ItemId, SubAgentId, ThreadId, ToolOutputEnvelope};
use chrono::{DateTime, Utc};

use super::StudioStore;
use super::bounded::push_bounded_deque;
use super::types::{DiffEntry, MAX_DIFF_ENTRIES, SwarmTaskItem, TaskStatus, TeamMember};

impl StudioStore {
    pub(crate) fn start_tool_task(
        &mut self,
        thread_id: &ThreadId,
        item_id: &ItemId,
        tool_name: &str,
        now: DateTime<Utc>,
    ) {
        let task_id = tool_task_id(item_id);
        self.tasks.insert(
            task_id.clone(),
            SwarmTaskItem {
                id: task_id,
                thread_id: thread_id.as_str().to_owned(),
                title: format!("Tool: {tool_name}"),
                current_action: format!("Running {tool_name}"),
                agent: "harness".to_owned(),
                role: "harness".to_owned(),
                status: TaskStatus::Running,
                updated_at: now,
            },
        );
    }

    pub(crate) fn finish_tool_task(
        &mut self,
        thread_id: &ThreadId,
        item_id: &ItemId,
        tool_name: &str,
        output: &ToolOutputEnvelope,
        is_error: bool,
        now: DateTime<Utc>,
    ) {
        let task_id = tool_task_id(item_id);
        if let Some(task) = self.tasks.get_mut(&task_id) {
            task.status = if is_error {
                TaskStatus::Failed
            } else {
                TaskStatus::Done
            };
            task.current_action = format!("{tool_name} finished ({} ms)", output.duration_ms);
            task.updated_at = now;
            return;
        }

        self.tasks.insert(
            task_id.clone(),
            SwarmTaskItem {
                id: task_id,
                thread_id: thread_id.as_str().to_owned(),
                title: format!("Tool: {tool_name}"),
                current_action: format!("{tool_name} finished ({} ms)", output.duration_ms),
                agent: "harness".to_owned(),
                role: "harness".to_owned(),
                status: if is_error {
                    TaskStatus::Failed
                } else {
                    TaskStatus::Done
                },
                updated_at: now,
            },
        );
    }

    pub(crate) fn record_diff(
        &mut self,
        item_id: &ItemId,
        tool_name: &str,
        output: &ToolOutputEnvelope,
        is_error: bool,
        now: DateTime<Utc>,
    ) {
        let looks_like_diff =
            tool_name.contains("diff") || tool_name.contains("patch") || tool_name.contains("edit");
        if !looks_like_diff || output.stdout.is_empty() {
            return;
        }

        push_bounded_deque(
            &mut self.diffs,
            DiffEntry {
                id: item_id.as_str().to_owned(),
                path: tool_name.to_owned(),
                status: if is_error {
                    "error".to_owned()
                } else {
                    "modified".to_owned()
                },
                unified_diff: output.stdout.clone(),
                updated_at: now,
            },
            MAX_DIFF_ENTRIES,
        );
    }

    pub(crate) fn upsert_swarm_task(
        &mut self,
        thread_id: &ThreadId,
        sub_agent_id: &SubAgentId,
        role: &str,
        action: &str,
        status: TaskStatus,
        now: DateTime<Utc>,
    ) {
        let agent_name = sub_agent_id.as_str();
        let task_id = format!("swarm-{}-{agent_name}", thread_id.as_str());
        self.tasks.insert(
            task_id.clone(),
            SwarmTaskItem {
                id: task_id,
                thread_id: thread_id.as_str().to_owned(),
                title: format!("{role}: {agent_name}"),
                current_action: action.to_owned(),
                agent: agent_name.to_owned(),
                role: role.to_owned(),
                status,
                updated_at: now,
            },
        );
    }

    pub(crate) fn upsert_member(
        &mut self,
        name: &str,
        role: &str,
        state: &str,
        current_action: &str,
    ) {
        self.upsert_member_for_thread(name, role, state, current_action, None);
    }

    pub(crate) fn upsert_member_for_thread(
        &mut self,
        name: &str,
        role: &str,
        state: &str,
        current_action: &str,
        thread_id: Option<&str>,
    ) {
        self.members
            .entry(name.to_owned())
            .and_modify(|member| {
                role.clone_into(&mut member.role);
                state.clone_into(&mut member.state);
                current_action.clone_into(&mut member.current_action);
                if let Some(tid) = thread_id {
                    member.thread_id = Some(tid.to_owned());
                }
                member.steps_used = member.steps_used.saturating_add(1);
            })
            .or_insert_with(|| TeamMember {
                id: name.to_owned(),
                name: name.to_owned(),
                role: role.to_owned(),
                thread_id: thread_id.map(str::to_owned),
                model: "harness-default".to_owned(),
                state: state.to_owned(),
                current_action: current_action.to_owned(),
                steps_used: 1,
                steps_budget: 50,
                tokens_used: 0,
                tokens_budget: 200_000,
            });
    }
}

fn tool_task_id(item_id: &ItemId) -> String {
    format!("tool-{}", item_id.as_str())
}
