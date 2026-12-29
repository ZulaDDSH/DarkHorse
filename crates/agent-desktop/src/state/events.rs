use agent_protocol::{HarnessEvent, SubAgentId, ThreadId, ThreadSummary};
use chrono::{DateTime, Utc};

use super::StudioStore;
use super::types::{ActiveGoalState, PendingApproval, TaskStatus, ThreadTelemetry, ThreadView};

impl StudioStore {
    pub fn clear_active_turn(&mut self, thread_id: &str, status_label: &str) {
        if let Some(thread) = self.threads.get_mut(thread_id) {
            thread.active_turn_id = None;
            status_label.clone_into(&mut thread.status_label);
            thread.summary.updated_at = Utc::now();
        }
    }

    pub fn stop_active_goal(&mut self, thread_id: &str, reason: &str) {
        if let Some(thread) = self.threads.get_mut(thread_id) {
            thread.active_turn_id = None;
            if let Some(ref mut g) = thread.active_goal
                && (g.status == "running" || g.status == "reviewing")
            {
                "stopped".clone_into(&mut g.status);
                g.last_summary = Some(reason.to_owned());
            }
            "Goal Stopped".clone_into(&mut thread.status_label);
            thread.summary.updated_at = Utc::now();
        }
    }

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
                        status_label: "Running".to_owned(),
                        active_turn_id: None,
                        parent_thread_id: None,
                        fork_from_frame_id: None,
                        active_model: None,
                        pending_model: None,
                        recovery_state: None,
                        active_goal: None,
                        team_mode: false,
                        telemetry: ThreadTelemetry::default(),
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
                thread.telemetry.context_overflowed = false;
                "Running".clone_into(&mut thread.status_label);
                thread.summary.updated_at = *started_at;
                thread.summary.turn_count = thread.summary.turn_count.saturating_add(1);
                self.upsert_member("harness", "harness", "working", "Executing turn");
            }
            HarnessEvent::UserMessage {
                thread_id,
                item_id,
                text,
                timestamp,
                ..
            } => self.push_user_message(thread_id, item_id, text, *timestamp),
            HarnessEvent::UsageUpdated {
                thread_id,
                model,
                input_tokens,
                output_tokens,
                cache_read_input_tokens,
                cache_creation_input_tokens,
                cost_micro_usd,
                context_window,
                context_overflowed,
                ..
            } => {
                self.record_usage(
                    thread_id,
                    model,
                    *input_tokens,
                    *output_tokens,
                    *cache_read_input_tokens,
                    *cache_creation_input_tokens,
                    *cost_micro_usd,
                    now,
                );
                self.record_context_window(thread_id, *context_window, *context_overflowed, now);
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
                    "Running".clone_into(&mut thread.status_label);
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
                {
                    let thread = self.ensure_thread(thread_id, now);
                    thread.telemetry.context_tokens = *after_tokens;
                }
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
                self.assign_missing_frame_ids(thread_id);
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
                self.assign_missing_frame_ids(thread_id);
                {
                    let thread = self.ensure_thread(thread_id, *failed_at);
                    thread.active_turn_id = None;
                    "Failed".clone_into(&mut thread.status_label);
                    thread.summary.updated_at = *failed_at;
                }
                self.push_system_note(thread_id, format!("Turn failed: {error}"), *failed_at);
                self.upsert_member("harness", "harness", "waiting", error);
            }
            HarnessEvent::ThreadUpdated {
                thread_id,
                title,
                active_model,
                pending_model,
                parent_thread_id,
                fork_from_frame_id,
                team_mode,
                updated_at,
            } => {
                let thread = self.ensure_thread(thread_id, *updated_at);
                thread.summary.updated_at = *updated_at;
                if title.is_some() {
                    thread.summary.title.clone_from(title);
                }
                if active_model.is_some() {
                    thread.active_model.clone_from(active_model);
                }
                thread.pending_model.clone_from(pending_model);
                if parent_thread_id.is_some() {
                    thread.parent_thread_id.clone_from(parent_thread_id);
                }
                if fork_from_frame_id.is_some() {
                    thread.fork_from_frame_id.clone_from(fork_from_frame_id);
                }
                if let Some(enabled) = team_mode {
                    thread.team_mode = *enabled;
                }
            }
            HarnessEvent::TurnInterrupted {
                thread_id,
                turn_id,
                status,
                reason,
                interrupted_at,
            } => {
                self.mark_turn_interrupted(
                    thread_id,
                    turn_id,
                    *status,
                    reason.as_deref(),
                    *interrupted_at,
                );
                self.upsert_member("harness", "harness", "waiting", "Turn interrupted");
            }
            HarnessEvent::ToolInterruptedByRestart {
                thread_id,
                turn_id,
                item_id,
                tool_name,
                status,
                reason,
                interrupted_at,
            } => {
                self.mark_tool_interrupted_by_restart(
                    thread_id,
                    turn_id,
                    item_id,
                    tool_name,
                    *status,
                    reason.as_deref(),
                    *interrupted_at,
                );
                self.push_board_message(
                    "harness",
                    "harness",
                    format!(
                        "Tool `{tool_name}` marked {} on thread {thread_id}",
                        status.as_str()
                    ),
                );
            }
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
            } => {
                self.apply_thread_rewound(
                    thread_id,
                    *frame_id,
                    *restored_files,
                    *truncated_frames,
                    *rewound_at,
                );
                self.push_board_message(
                    "harness",
                    "harness",
                    format!(
                        "Thread {thread_id} rewound to frame #{frame_id} ({restored_files} file(s) restored)"
                    ),
                );
            }
            HarnessEvent::GoalStarted {
                thread_id,
                goal_id,
                goal,
                max_iterations,
                started_at,
            } => {
                {
                    let thread = self.ensure_thread(thread_id, *started_at);
                    thread.active_goal = Some(ActiveGoalState {
                        goal_id: goal_id.clone(),
                        goal: goal.clone(),
                        status: "running".to_owned(),
                        iteration: 1,
                        max_iterations: *max_iterations,
                        last_summary: None,
                    });
                    "Goal Running".clone_into(&mut thread.status_label);
                }
                self.push_system_note(
                    thread_id,
                    format!("Goal started (max {max_iterations} iterations): {goal}"),
                    *started_at,
                );
            }
            HarnessEvent::GoalReviewing {
                thread_id,
                goal_id,
                iteration,
                max_iterations,
                message,
            } => {
                {
                    let thread = self.ensure_thread(thread_id, now);
                    if let Some(ref mut g) = thread.active_goal
                        && g.goal_id == *goal_id
                    {
                        "reviewing".clone_into(&mut g.status);
                        g.iteration = *iteration;
                        g.max_iterations = *max_iterations;
                        g.last_summary = Some(message.clone());
                    }
                    "Goal Reviewing".clone_into(&mut thread.status_label);
                }
                self.push_system_note(
                    thread_id,
                    format!("[Goal Review {iteration}/{max_iterations}] {message}"),
                    now,
                );
            }
            HarnessEvent::GoalFollowUpSent {
                thread_id,
                goal_id,
                iteration,
                max_iterations,
                prompt,
            } => {
                {
                    let thread = self.ensure_thread(thread_id, now);
                    if let Some(ref mut g) = thread.active_goal
                        && g.goal_id == *goal_id
                    {
                        "running".clone_into(&mut g.status);
                        g.iteration = *iteration;
                        g.max_iterations = *max_iterations;
                        g.last_summary = Some(prompt.clone());
                    }
                    "Goal Running".clone_into(&mut thread.status_label);
                }
                self.push_system_note(
                    thread_id,
                    format!("[Goal Follow-Up {iteration}/{max_iterations}] {prompt}"),
                    now,
                );
            }
            HarnessEvent::GoalCompleted {
                thread_id,
                goal_id,
                iterations,
                summary,
                completed_at,
            } => {
                {
                    let thread = self.ensure_thread(thread_id, *completed_at);
                    if let Some(ref mut g) = thread.active_goal
                        && g.goal_id == *goal_id
                    {
                        "completed".clone_into(&mut g.status);
                        g.iteration = *iterations;
                        g.last_summary = Some(summary.clone());
                    }
                    "Goal Complete".clone_into(&mut thread.status_label);
                }
                self.push_system_note(
                    thread_id,
                    format!("Goal completed in {iterations} iteration(s): {summary}"),
                    *completed_at,
                );
            }
            HarnessEvent::GoalStopped {
                thread_id,
                goal_id,
                iterations,
                reason,
                stopped_at,
            } => {
                {
                    let thread = self.ensure_thread(thread_id, *stopped_at);
                    thread.active_turn_id = None;
                    if let Some(ref mut g) = thread.active_goal
                        && g.goal_id == *goal_id
                    {
                        "stopped".clone_into(&mut g.status);
                        g.iteration = *iterations;
                        g.last_summary = Some(reason.clone());
                    }
                    "Goal Stopped".clone_into(&mut thread.status_label);
                }
                self.push_system_note(
                    thread_id,
                    format!("Goal stopped after {iterations} iteration(s): {reason}"),
                    *stopped_at,
                );
            }
            HarnessEvent::HookExecuted {
                thread_id, record, ..
            } => {
                let detail = record
                    .message
                    .as_deref()
                    .map(|m| format!(" — {m}"))
                    .unwrap_or_default();
                self.push_board_message(
                    "hook",
                    "lifecycle",
                    format!(
                        "{:?} `{}` on `{}` -> {:?} ({}ms){detail}",
                        record.event,
                        record.hook_name,
                        record.tool_name,
                        record.verdict,
                        record.duration_ms
                    ),
                );
                self.push_system_note(
                    thread_id,
                    format!(
                        "[Hook {:?}] `{}` on `{}` -> {:?}{detail}",
                        record.event, record.hook_name, record.tool_name, record.verdict
                    ),
                    now,
                );
            }
            HarnessEvent::BoardUpdated { card, .. } => {
                self.push_board_message(
                    "board",
                    "kanban",
                    format!("Card `{}` is now in `{}`", card.title, card.column),
                );
            }
            HarnessEvent::BudgetWarning {
                provider,
                pct_used,
                paused,
                ..
            } => {
                self.push_board_message(
                    "budget",
                    "quota",
                    format!(
                        "Provider `{provider}` reached {pct_used}% daily quota{}",
                        if *paused { " (paused)" } else { "" }
                    ),
                );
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
        self.upsert_member_for_thread(
            agent_name,
            role,
            member_state,
            action,
            Some(thread_id.as_str()),
        );
        if let Some(message) = message {
            self.push_board_message(agent_name, role, message);
        }
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use agent_protocol::{
        FrameStatus, HarnessEvent, InterruptedToolInfo, ItemId, SessionRecoverySummary, SubAgentId,
        ThreadId, ThreadRecoveryState, ThreadRecoverySummary, TurnId,
    };
    use chrono::Utc;

    use crate::state::{DesktopConfig, StudioStore, ThreadItem};

    #[test]
    fn swarm_progress_outside_a_swarm_run_fills_the_board() {
        let mut store = StudioStore::new(&DesktopConfig::default());
        let event = HarnessEvent::SwarmProgress {
            thread_id: ThreadId::new("thread-team"),
            turn_id: TurnId::new_v4(),
            sub_agent_id: SubAgentId::new("explorer-1"),
            role: "explorer".to_owned(),
            status: "running".to_owned(),
            message: Some("Scanning repository layout".to_owned()),
        };
        store.apply_harness_event(&event);

        let snapshot = store.snapshot();
        assert_eq!(snapshot.members.len(), 1);
        assert_eq!(snapshot.members[0].state, "working");
        assert_eq!(snapshot.tasks.len(), 1);
        assert!(
            snapshot
                .board_messages
                .iter()
                .any(|message| message.text == "Scanning repository layout")
        );
    }

    #[test]
    fn usage_shows_the_server_window_and_warns_once_on_overflow() {
        let mut store = StudioStore::new(&DesktopConfig::default());
        let thread_id = ThreadId::new("thread-window");
        let usage = HarnessEvent::UsageUpdated {
            thread_id: thread_id.clone(),
            turn_id: TurnId::new_v4(),
            model: "qwen3".to_owned(),
            input_tokens: 4_000,
            output_tokens: 200,
            cache_read_input_tokens: 0,
            cache_creation_input_tokens: 0,
            cost_micro_usd: None,
            context_window: Some(4_096),
            context_overflowed: true,
        };
        store.apply_harness_event(&usage);
        store.apply_harness_event(&usage);

        let view = store.thread(&thread_id).expect("thread exists");
        assert_eq!(view.telemetry.context_window, Some(4_096));
        assert_eq!(view.telemetry.max_context_tokens, 4_096);
        let notes = view
            .items
            .iter()
            .filter(|item| matches!(item, ThreadItem::SystemNote { .. }))
            .count();
        assert_eq!(notes, 1);
    }

    #[test]
    fn thread_updated_tracks_models_and_fork_lineage() {
        let mut store = StudioStore::new(&DesktopConfig::default());
        let parent_id = ThreadId::new("thread-parent");
        let child_id = ThreadId::new("thread-child");

        store.apply_harness_event(&HarnessEvent::ThreadUpdated {
            thread_id: child_id.clone(),
            title: Some("Forked exploration".to_owned()),
            active_model: Some("claude-sonnet-4".to_owned()),
            pending_model: Some("gpt-5".to_owned()),
            parent_thread_id: Some(parent_id.clone()),
            fork_from_frame_id: Some("frame-42".to_owned()),
            team_mode: Some(true),
            updated_at: Utc::now(),
        });

        let view = store.thread(&child_id).expect("child thread exists");
        assert_eq!(view.summary.title.as_deref(), Some("Forked exploration"));
        assert_eq!(view.active_model.as_deref(), Some("claude-sonnet-4"));
        assert_eq!(view.pending_model.as_deref(), Some("gpt-5"));
        assert_eq!(view.parent_thread_id.as_ref(), Some(&parent_id));
        assert_eq!(
            view.fork_from_frame_id.as_ref(),
            Some(&"frame-42".to_owned())
        );
        assert!(view.team_mode);
    }

    #[test]
    fn recovery_events_mark_interrupted_turn_tool_and_summary() {
        let mut store = StudioStore::new(&DesktopConfig::default());
        let thread_id = ThreadId::new("thread-recover");
        let turn_id = TurnId::new("turn-1");
        let text_item = ItemId::new("item-text-1");
        let tool_item = ItemId::new("item-tool-1");
        let now = Utc::now();

        store.apply_harness_event(&HarnessEvent::TurnStarted {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            started_at: now,
        });
        store.apply_harness_event(&HarnessEvent::TextDelta {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            item_id: text_item.clone(),
            delta: "partial stream".to_owned(),
        });
        store.apply_harness_event(&HarnessEvent::ToolCallStarted {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            item_id: tool_item.clone(),
            tool_name: "shell_exec".to_owned(),
            arguments: serde_json::json!({"cmd": "cargo test"}),
        });

        store.apply_harness_event(&HarnessEvent::TurnInterrupted {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            status: FrameStatus::Interrupted,
            reason: Some("process restarted".to_owned()),
            interrupted_at: now,
        });
        store.apply_harness_event(&HarnessEvent::ToolInterruptedByRestart {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            item_id: tool_item.clone(),
            tool_name: "shell_exec".to_owned(),
            status: FrameStatus::InterruptedByRestart,
            reason: Some("in-flight during restart".to_owned()),
            interrupted_at: now,
        });

        let summary = SessionRecoverySummary {
            threads: vec![ThreadRecoverySummary {
                thread_id: thread_id.clone(),
                state: ThreadRecoveryState::Interrupted,
                interrupted_turn_id: Some(turn_id.clone()),
                auto_resumed: false,
                rehydrated_approval_ids: Vec::new(),
                interrupted_tools: vec![InterruptedToolInfo {
                    item_id: tool_item.clone(),
                    tool_name: "shell_exec".to_owned(),
                    status: FrameStatus::InterruptedByRestart,
                    reason: Some("in-flight during restart".to_owned()),
                }],
            }],
            rehydrated_approvals: 0,
            auto_resumed_turns: 0,
            interrupted_tools: 1,
            recovered_at: now,
        };
        store.apply_harness_event(&HarnessEvent::SessionRecovered {
            summary: summary.clone(),
        });

        let snapshot = store.snapshot();
        assert_eq!(snapshot.recovery_summary.as_ref(), Some(&summary));
        let view = store.thread(&thread_id).expect("thread exists");
        assert_eq!(view.recovery_state, Some(ThreadRecoveryState::Interrupted));
        assert!(view.items.iter().any(|item| matches!(
            item,
            ThreadItem::AssistantText {
                status: Some(FrameStatus::Interrupted),
                ..
            }
        )));
        assert!(view.items.iter().any(|item| matches!(
            item,
            ThreadItem::ToolCall {
                item_id,
                status: Some(FrameStatus::InterruptedByRestart),
                is_error: true,
                completed: true,
                ..
            } if item_id == &tool_item
        )));
    }

    #[test]
    fn thread_rewound_truncates_items_and_records_telemetry() {
        let mut store = StudioStore::new(&DesktopConfig::default());
        let thread_id = ThreadId::new("thread-rewind");
        let turn_id = TurnId::new("turn-1");
        let now = Utc::now();

        store.apply_harness_event(&HarnessEvent::TurnStarted {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            started_at: now,
        });
        store.apply_harness_event(&HarnessEvent::TextDelta {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            item_id: ItemId::new("item-0"),
            delta: "first".to_owned(),
        });
        store.apply_harness_event(&HarnessEvent::TextDelta {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            item_id: ItemId::new("item-1"),
            delta: "second".to_owned(),
        });
        store.apply_harness_event(&HarnessEvent::ContextCompacted {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            before_tokens: 12000,
            after_tokens: 4500,
            summary: None,
        });

        let before = store.thread(&thread_id).expect("thread exists");
        assert_eq!(before.telemetry.context_tokens, 4500);
        assert_eq!(before.items.len(), 3);

        store.apply_harness_event(&HarnessEvent::ThreadRewound {
            thread_id: thread_id.clone(),
            frame_id: 0,
            restored_files: 2,
            truncated_frames: 2,
            rewound_at: now,
        });

        let after = store.thread(&thread_id).expect("thread exists");
        assert_eq!(after.status_label, "Rewound");
        assert!(after.active_turn_id.is_none());
        assert_eq!(after.items.len(), 2);
        assert!(after.items.iter().any(|item| matches!(
            item,
            ThreadItem::SystemNote { text, .. } if text.contains("Rewound to frame #0")
        )));
    }
}
