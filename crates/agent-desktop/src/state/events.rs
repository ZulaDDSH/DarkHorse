use agent_protocol::{HarnessEvent, SubAgentId, ThreadId, ThreadSummary};
use chrono::{DateTime, Utc};

use super::StudioStore;
use super::types::{PendingApproval, TaskStatus, ThreadView};

impl StudioStore {
    #[allow(clippy::too_many_lines)]
    pub fn apply_harness_event(&mut self, event: &HarnessEvent) {
        let now = Utc::now();
        match event {
            HarnessEvent::ThreadCreated {
                thread_id,
                title,
                created_at,
            } => {
                let workspace = self.workspace.clone();
                let summary = ThreadSummary {
                    thread_id: thread_id.clone(),
                    title: title.clone(),
                    workspace_dir: workspace,
                    created_at: *created_at,
                    updated_at: *created_at,
                    turn_count: 0,
                };
                self.threads
                    .entry(thread_id.as_str().to_owned())
                    .or_insert_with(|| ThreadView {
                        summary,
                        status_label: "Moving".to_owned(),
                        active_turn_id: None,
                        items: Vec::new(),
                    });
                if let Some(title) = title {
                    self.goal.title.clone_from(title);
                }
            }
            HarnessEvent::TurnStarted {
                thread_id,
                turn_id,
                started_at,
            } => {
                let thread = self.ensure_thread(thread_id, *started_at);
                thread.active_turn_id = Some(turn_id.clone());
                "Moving".clone_into(&mut thread.status_label);
                thread.summary.updated_at = *started_at;
                thread.summary.turn_count = thread.summary.turn_count.saturating_add(1);
                self.upsert_member("harness", "harness", "working", "Executing turn");
            }
            HarnessEvent::TextDelta {
                thread_id,
                turn_id,
                item_id,
                delta,
            } => self.append_text_delta(thread_id, turn_id, item_id, delta, now),
            HarnessEvent::ToolCallStarted {
                thread_id,
                turn_id,
                item_id,
                tool_name,
                arguments,
            } => self.start_tool_call(thread_id, turn_id, item_id, tool_name, arguments, now),
            HarnessEvent::ToolCallCompleted {
                thread_id,
                item_id,
                tool_name,
                output,
                is_error,
                ..
            } => self.complete_tool_call(thread_id, item_id, tool_name, output, *is_error, now),
            HarnessEvent::ApprovalRequested {
                thread_id,
                turn_id,
                request,
            } => {
                let thread = self.ensure_thread(thread_id, now);
                "Waiting on approval".clone_into(&mut thread.status_label);
                self.pending_approvals.insert(
                    request.id.as_str().to_owned(),
                    PendingApproval {
                        thread_id: thread_id.clone(),
                        turn_id: turn_id.clone(),
                        request: request.clone(),
                    },
                );
                self.push_board_message(
                    "harness",
                    "harness",
                    format!("Approval requested: {}", request.summary),
                );
            }
            HarnessEvent::ApprovalResolved {
                thread_id,
                approval_id,
                decision,
                ..
            } => {
                self.pending_approvals.remove(approval_id.as_str());
                if let Some(thread) = self.threads.get_mut(thread_id.as_str()) {
                    "Moving".clone_into(&mut thread.status_label);
                }
                self.push_board_message(
                    "coordinator",
                    "coordinator",
                    format!("Approval {approval_id} resolved: {decision:?}"),
                );
            }
            HarnessEvent::ContextCompacted {
                thread_id,
                before_tokens,
                after_tokens,
                summary,
                ..
            } => {
                let note = format!(
                    "Context compacted: {before_tokens} -> {after_tokens} tokens{}",
                    summary
                        .as_deref()
                        .map_or_else(String::new, |text| format!(" ({text})"))
                );
                self.push_system_note(thread_id, note, now);
            }
            HarnessEvent::SwarmProgress {
                thread_id,
                sub_agent_id,
                role,
                status,
                message,
                ..
            } => {
                self.apply_swarm_progress(
                    thread_id,
                    sub_agent_id,
                    role,
                    status,
                    message.as_deref(),
                    now,
                );
            }
            HarnessEvent::TurnCompleted {
                thread_id,
                completed_at,
                ..
            } => {
                let thread = self.ensure_thread(thread_id, *completed_at);
                thread.active_turn_id = None;
                "Done".clone_into(&mut thread.status_label);
                thread.summary.updated_at = *completed_at;
                self.upsert_member("harness", "harness", "waiting", "Turn completed");
            }
            HarnessEvent::SessionUpdated {
                project_id,
                session_id,
                status,
                task_dag,
            } => {
                let mut matched = false;
                for project in &mut self.hierarchy.projects {
                    if &project.project.id != project_id {
                        continue;
                    }
                    for view in &mut project.sessions {
                        if &view.session.id == session_id {
                            view.session.status = *status;
                            view.session.task_dag = task_dag.clone();
                            view.session.updated_at = Utc::now();
                            matched = true;
                        }
                    }
                }
                if !matched {
                    self.push_board_message(
                        "coordinator",
                        "coordinator",
                        format!("Session {session_id} -> {}", status.as_str()),
                    );
                }
            }
            HarnessEvent::TurnFailed {
                thread_id,
                error,
                failed_at,
                ..
            } => {
                {
                    let thread = self.ensure_thread(thread_id, *failed_at);
                    thread.active_turn_id = None;
                    "Failed".clone_into(&mut thread.status_label);
                    thread.summary.updated_at = *failed_at;
                }
                self.push_system_note(thread_id, format!("Turn failed: {error}"), *failed_at);
                self.upsert_member("harness", "harness", "waiting", error);
            }
            _ => {}
        }
    }

    fn apply_swarm_progress(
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
