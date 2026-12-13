use agent_protocol::{ApprovalRequest, FrameStatus, ItemId, ThreadId, TurnId};
use chrono::DateTime;
use chrono::Utc;
use serde_json::Value;

use crate::state::StudioStore;
use crate::state::types::PendingApproval;

impl StudioStore {
    pub(crate) fn on_turn_started(
        &mut self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        started_at: DateTime<Utc>,
    ) {
        let thread = self.ensure_thread(thread_id, started_at);
        thread.active_turn_id = Some(turn_id.clone());
        "Moving".clone_into(&mut thread.status_label);
        thread.summary.updated_at = started_at;
        thread.summary.turn_count = thread.summary.turn_count.saturating_add(1);
        self.upsert_member("harness", "harness", "working", "Executing turn");
    }

    pub(crate) fn on_text_delta(
        &mut self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        item_id: &ItemId,
        delta: &str,
        now: DateTime<Utc>,
    ) {
        self.append_text_delta(thread_id, turn_id, item_id, delta, now);
    }

    pub(crate) fn on_tool_call_started(
        &mut self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        item_id: &ItemId,
        tool_name: &str,
        arguments: &Value,
        now: DateTime<Utc>,
    ) {
        self.start_tool_call(thread_id, turn_id, item_id, tool_name, arguments, now);
    }

    pub(crate) fn on_tool_call_completed(
        &mut self,
        thread_id: &ThreadId,
        item_id: &ItemId,
        tool_name: &str,
        output: &agent_protocol::ToolOutputEnvelope,
        is_error: bool,
        now: DateTime<Utc>,
    ) {
        self.complete_tool_call(thread_id, item_id, tool_name, output, is_error, now);
    }

    pub(crate) fn on_approval_requested(
        &mut self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        request: &ApprovalRequest,
        now: DateTime<Utc>,
    ) {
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

    pub(crate) fn on_approval_resolved(
        &mut self,
        thread_id: &ThreadId,
        approval_id: &agent_protocol::ApprovalId,
        decision: &agent_protocol::ApprovalDecision,
    ) {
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

    pub(crate) fn on_context_compacted(
        &mut self,
        thread_id: &ThreadId,
        before_tokens: u64,
        after_tokens: u64,
        summary: Option<&str>,
        now: DateTime<Utc>,
    ) {
        {
            let thread = self.ensure_thread(thread_id, now);
            thread.telemetry.context_tokens = after_tokens;
        }
        let note = format!(
            "Context compacted: {before_tokens} -> {after_tokens} tokens{}",
            summary.map_or_else(String::new, |text| format!(" ({text})"))
        );
        self.push_system_note(thread_id, note, now);
    }

    pub(crate) fn on_turn_completed(&mut self, thread_id: &ThreadId, completed_at: DateTime<Utc>) {
        self.assign_missing_frame_ids(thread_id);
        let thread = self.ensure_thread(thread_id, completed_at);
        thread.active_turn_id = None;
        "Done".clone_into(&mut thread.status_label);
        thread.summary.updated_at = completed_at;
        self.upsert_member("harness", "harness", "waiting", "Turn completed");
    }

    pub(crate) fn on_turn_failed(
        &mut self,
        thread_id: &ThreadId,
        error: &str,
        failed_at: DateTime<Utc>,
    ) {
        self.assign_missing_frame_ids(thread_id);
        {
            let thread = self.ensure_thread(thread_id, failed_at);
            thread.active_turn_id = None;
            "Failed".clone_into(&mut thread.status_label);
            thread.summary.updated_at = failed_at;
        }
        self.push_system_note(thread_id, format!("Turn failed: {error}"), failed_at);
        self.upsert_member("harness", "harness", "waiting", error);
    }

    pub(crate) fn on_turn_interrupted(
        &mut self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        status: FrameStatus,
        reason: Option<&str>,
        interrupted_at: DateTime<Utc>,
    ) {
        self.mark_turn_interrupted(thread_id, turn_id, status, reason, interrupted_at);
        self.upsert_member("harness", "harness", "waiting", "Turn interrupted");
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn on_tool_interrupted_by_restart(
        &mut self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        item_id: &ItemId,
        tool_name: &str,
        status: FrameStatus,
        reason: Option<&str>,
        interrupted_at: DateTime<Utc>,
    ) {
        self.mark_tool_interrupted_by_restart(
            thread_id,
            turn_id,
            item_id,
            tool_name,
            status,
            reason,
            interrupted_at,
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
}
