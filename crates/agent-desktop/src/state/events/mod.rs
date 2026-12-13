mod swarm;
mod thread;
mod turn;

use agent_protocol::HarnessEvent;
use chrono::Utc;

use crate::state::StudioStore;

impl StudioStore {
    #[allow(clippy::too_many_lines)]
    pub fn apply_harness_event(&mut self, event: &HarnessEvent) {
        let now = Utc::now();
        match event {
            HarnessEvent::ThreadCreated {
                thread_id,
                title,
                created_at,
            } => self.on_thread_created(thread_id, title.as_deref(), *created_at),
            HarnessEvent::TurnStarted {
                thread_id,
                turn_id,
                started_at,
            } => self.on_turn_started(thread_id, turn_id, *started_at),
            HarnessEvent::TextDelta {
                thread_id,
                turn_id,
                item_id,
                delta,
            } => self.on_text_delta(thread_id, turn_id, item_id, delta, now),
            HarnessEvent::ToolCallStarted {
                thread_id,
                turn_id,
                item_id,
                tool_name,
                arguments,
            } => self.on_tool_call_started(thread_id, turn_id, item_id, tool_name, arguments, now),
            HarnessEvent::ToolCallCompleted {
                thread_id,
                item_id,
                tool_name,
                output,
                is_error,
                ..
            } => self.on_tool_call_completed(thread_id, item_id, tool_name, output, *is_error, now),
            HarnessEvent::ApprovalRequested {
                thread_id,
                turn_id,
                request,
            } => self.on_approval_requested(thread_id, turn_id, request, now),
            HarnessEvent::ApprovalResolved {
                thread_id,
                approval_id,
                decision,
                ..
            } => self.on_approval_resolved(thread_id, approval_id, decision),
            HarnessEvent::ContextCompacted {
                thread_id,
                before_tokens,
                after_tokens,
                summary,
                ..
            } => self.on_context_compacted(
                thread_id,
                *before_tokens,
                *after_tokens,
                summary.as_deref(),
                now,
            ),
            HarnessEvent::SwarmProgress {
                thread_id,
                sub_agent_id,
                role,
                status,
                message,
                ..
            } => self.on_swarm_progress(
                thread_id,
                sub_agent_id,
                role,
                status,
                message.as_deref(),
                now,
            ),
            HarnessEvent::TurnCompleted {
                thread_id,
                completed_at,
                ..
            } => self.on_turn_completed(thread_id, *completed_at),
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
            } => self.on_turn_failed(thread_id, error, *failed_at),
            HarnessEvent::ThreadUpdated {
                thread_id,
                title,
                active_model,
                pending_model,
                parent_thread_id,
                fork_from_frame_id,
                updated_at,
            } => self.on_thread_updated(
                thread_id,
                title.as_deref(),
                active_model.as_deref(),
                pending_model.as_deref(),
                parent_thread_id.as_ref(),
                fork_from_frame_id.as_deref(),
                *updated_at,
            ),
            HarnessEvent::TurnInterrupted {
                thread_id,
                turn_id,
                status,
                reason,
                interrupted_at,
            } => self.on_turn_interrupted(
                thread_id,
                turn_id,
                *status,
                reason.as_deref(),
                *interrupted_at,
            ),
            HarnessEvent::ToolInterruptedByRestart {
                thread_id,
                turn_id,
                item_id,
                tool_name,
                status,
                reason,
                interrupted_at,
            } => self.on_tool_interrupted_by_restart(
                thread_id,
                turn_id,
                item_id,
                tool_name,
                *status,
                reason.as_deref(),
                *interrupted_at,
            ),
            HarnessEvent::SessionRecovered { summary } => {
                self.recovery_summary = Some(summary.clone());
                for thread_summary in &summary.threads {
                    let thread =
                        self.ensure_thread(&thread_summary.thread_id, summary.recovered_at);
                    thread.recovery_state = Some(thread_summary.state);
                }
                self.push_board_message(
                    "harness",
                    "harness",
                    format!(
                        "Session recovered: {} auto-resumed turns, {} rehydrated approvals, {} interrupted tools",
                        summary.auto_resumed_turns,
                        summary.rehydrated_approvals,
                        summary.interrupted_tools
                    ),
                );
            }
            HarnessEvent::ThreadRewound {
                thread_id,
                frame_id,
                restored_files,
                truncated_frames,
                rewound_at,
            } => self.on_thread_rewound(
                thread_id,
                *frame_id,
                *restored_files,
                *truncated_frames,
                *rewound_at,
            ),
            _ => {}
        }
    }
}
