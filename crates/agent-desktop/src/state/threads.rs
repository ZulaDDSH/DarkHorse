use agent_core::{MessageRole, SessionRecord};
use agent_protocol::{
    FrameStatus, HarnessEvent, ItemId, ThreadId, ThreadInfo, ThreadRecoveryState, ThreadSummary,
    ToolOutputEnvelope, TurnId,
};
use chrono::{DateTime, Utc};
use serde_json::Value;

use super::StudioStore;
use super::bounded::push_bounded;
use super::types::{
    MAX_ITEMS_PER_THREAD, ModelUsageEntry, ThreadItem, ThreadTelemetry, ThreadView,
};

const MAX_ASSISTANT_TEXT_BYTES: usize = 512 * 1024;
const HEAD_KEEP_BYTES: usize = 64 * 1024;

fn floor_char_boundary(s: &str, max_len: usize) -> usize {
    if max_len >= s.len() {
        return s.len();
    }
    let mut idx = max_len;
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

fn ceil_char_boundary(s: &str, min_len: usize) -> usize {
    if min_len >= s.len() {
        return s.len();
    }
    let mut idx = min_len;
    while idx < s.len() && !s.is_char_boundary(idx) {
        idx += 1;
    }
    idx
}

fn clamp_bounded_text(text: &mut String, max_bytes: usize) {
    if text.len() <= max_bytes {
        return;
    }
    let marker = "\n…[earlier output truncated to prevent memory exhaustion]…\n";
    let head_budget = HEAD_KEEP_BYTES.min(max_bytes / 4);
    let tail_budget = max_bytes.saturating_sub(head_budget + marker.len());
    let head_end = floor_char_boundary(text, head_budget);
    let tail_start = ceil_char_boundary(text, text.len().saturating_sub(tail_budget));
    let mut compacted = String::with_capacity(max_bytes);
    compacted.push_str(&text[..head_end]);
    compacted.push_str(marker);
    compacted.push_str(&text[tail_start..]);
    *text = compacted;
}

impl StudioStore {
    pub fn merge_thread_summaries(&mut self, summaries: Vec<ThreadSummary>) {
        for summary in summaries {
            let key = summary.thread_id.as_str().to_owned();
            self.threads
                .entry(key)
                .and_modify(|existing| {
                    existing.summary = summary.clone();
                })
                .or_insert_with(|| ThreadView {
                    summary,
                    status_label: "Idle".to_owned(),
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
        }
    }

    pub fn upsert_thread_info(&mut self, info: &ThreadInfo) {
        let workspace = self.workspace.clone();
        let entry = self
            .threads
            .entry(info.id.as_str().to_owned())
            .or_insert_with(|| ThreadView {
                summary: ThreadSummary {
                    thread_id: info.id.clone(),
                    title: (!info.title.is_empty()).then(|| info.title.clone()),
                    workspace_dir: workspace,
                    created_at: info.created_at,
                    updated_at: info.updated_at,
                    turn_count: info.turn_count,
                },
                status_label: "Idle".to_owned(),
                active_turn_id: None,
                parent_thread_id: info.parent_thread_id.clone(),
                fork_from_frame_id: info.fork_from_frame_id.clone(),
                active_model: info.active_model.clone(),
                pending_model: info.pending_model.clone(),
                recovery_state: None,
                active_goal: None,
                team_mode: false,
                telemetry: ThreadTelemetry::default(),
                items: Vec::new(),
            });

        if !info.title.is_empty() {
            entry.summary.title = Some(info.title.clone());
        }
        entry.summary.updated_at = info.updated_at;
        entry.summary.turn_count = entry.summary.turn_count.max(info.turn_count);
        if info.parent_thread_id.is_some() {
            entry.parent_thread_id.clone_from(&info.parent_thread_id);
        }
        if info.fork_from_frame_id.is_some() {
            entry
                .fork_from_frame_id
                .clone_from(&info.fork_from_frame_id);
        }
        if info.active_model.is_some() {
            entry.active_model.clone_from(&info.active_model);
        }
        entry.pending_model.clone_from(&info.pending_model);
    }

    pub fn apply_thread_model_state(
        &mut self,
        thread_id: &ThreadId,
        active_model: Option<String>,
        pending_model: Option<String>,
        updated_at: DateTime<Utc>,
    ) {
        let thread = self.ensure_thread(thread_id, updated_at);
        thread.summary.updated_at = updated_at;
        if active_model.is_some() {
            thread.active_model = active_model;
        }
        thread.pending_model = pending_model;
    }

    pub fn apply_thread_rewound(
        &mut self,
        thread_id: &ThreadId,
        frame_id: u64,
        restored_files: usize,
        truncated_frames: usize,
        rewound_at: DateTime<Utc>,
    ) {
        {
            let thread = self.ensure_thread(thread_id, rewound_at);
            thread.active_turn_id = None;
            "Rewound".clone_into(&mut thread.status_label);
            thread.summary.updated_at = rewound_at;
            if let Some(pos) = thread
                .items
                .iter()
                .position(|item| item.frame_id() == Some(frame_id))
            {
                thread.items.truncate(pos.saturating_add(1));
            } else if let Ok(target_idx) = usize::try_from(frame_id) {
                let keep = target_idx.saturating_add(1);
                if keep < thread.items.len() {
                    thread.items.truncate(keep);
                }
            }
        }
        self.push_system_note(
            thread_id,
            format!(
                "Rewound to frame #{frame_id} ({restored_files} file(s) restored, {truncated_frames} frame(s) truncated)"
            ),
            rewound_at,
        );
    }

    pub(crate) fn mark_turn_interrupted(
        &mut self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        status: FrameStatus,
        reason: Option<&str>,
        ts: DateTime<Utc>,
    ) {
        {
            let thread = self.ensure_thread(thread_id, ts);
            thread.active_turn_id = None;
            "Interrupted".clone_into(&mut thread.status_label);
            thread.recovery_state = Some(ThreadRecoveryState::Interrupted);
            thread.summary.updated_at = ts;
            if let Some(ThreadItem::AssistantText {
                status: slot, ..
            }) = thread.items.iter_mut().rev().find(|item| {
                matches!(item, ThreadItem::AssistantText { turn_id: id, .. } if id == turn_id)
            }) {
                *slot = Some(status);
            }
        }
        let detail = reason.unwrap_or("interrupted");
        self.push_system_note(
            thread_id,
            format!("Turn {turn_id} interrupted ({}): {detail}", status.as_str()),
            ts,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn mark_tool_interrupted_by_restart(
        &mut self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        item_id: &ItemId,
        tool_name: &str,
        status: FrameStatus,
        reason: Option<&str>,
        ts: DateTime<Utc>,
    ) {
        {
            let thread = self.ensure_thread(thread_id, ts);
            thread.recovery_state = Some(ThreadRecoveryState::Interrupted);
            thread.summary.updated_at = ts;
            let next_frame = next_frame_id(&thread.items);
            if let Some(ThreadItem::ToolCall {
                status: status_slot,
                frame_id: frame_slot,
                is_error,
                completed,
                ..
            }) = thread.items.iter_mut().rev().find(
                |item| matches!(item, ThreadItem::ToolCall { item_id: id, .. } if id == item_id),
            ) {
                if frame_slot.is_none() {
                    *frame_slot = next_frame;
                }
                *status_slot = Some(status);
                *is_error = true;
                *completed = true;
            } else {
                push_bounded(
                    &mut thread.items,
                    ThreadItem::ToolCall {
                        item_id: item_id.clone(),
                        turn_id: turn_id.clone(),
                        tool_name: tool_name.to_owned(),
                        arguments: Value::Null,
                        output: None,
                        status: Some(status),
                        frame_id: next_frame,
                        is_error: true,
                        completed: true,
                        timestamp: ts,
                    },
                    MAX_ITEMS_PER_THREAD,
                );
            }
        }
        let detail =
            reason.unwrap_or("interrupted by restart; verify workspace state before retrying");
        self.push_system_note(
            thread_id,
            format!("Tool `{tool_name}` ({}): {detail}", status.as_str()),
            ts,
        );
    }

    pub fn thread(&self, thread_id: &ThreadId) -> Option<&ThreadView> {
        self.threads.get(thread_id.as_str())
    }

    pub(crate) fn ensure_thread(
        &mut self,
        thread_id: &ThreadId,
        ts: DateTime<Utc>,
    ) -> &mut ThreadView {
        let workspace = self.workspace.clone();
        self.threads
            .entry(thread_id.as_str().to_owned())
            .or_insert_with(|| ThreadView {
                summary: ThreadSummary {
                    thread_id: thread_id.clone(),
                    title: None,
                    workspace_dir: workspace,
                    created_at: ts,
                    updated_at: ts,
                    turn_count: 0,
                },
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
            })
    }

    pub(crate) fn push_user_message(
        &mut self,
        thread_id: &ThreadId,
        item_id: &ItemId,
        text: &str,
        ts: DateTime<Utc>,
    ) {
        let thread = self.ensure_thread(thread_id, ts);
        thread.summary.updated_at = ts;
        if thread
            .items
            .iter()
            .rev()
            .any(|item| matches!(item, ThreadItem::UserMessage { item_id: id, .. } if id == item_id.as_str()))
        {
            return;
        }
        let frame_id = next_frame_id(&thread.items);
        push_bounded(
            &mut thread.items,
            ThreadItem::UserMessage {
                item_id: item_id.as_str().to_owned(),
                text: text.to_owned(),
                frame_id,
                timestamp: ts,
            },
            MAX_ITEMS_PER_THREAD,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn record_usage(
        &mut self,
        thread_id: &ThreadId,
        model: &str,
        input_tokens: u64,
        output_tokens: u64,
        cache_read_input_tokens: u64,
        cache_creation_input_tokens: u64,
        cost_micro_usd: Option<u64>,
        ts: DateTime<Utc>,
    ) {
        let thread = self.ensure_thread(thread_id, ts);
        thread.summary.updated_at = ts;
        let total_input = input_tokens.max(cache_read_input_tokens);
        thread.telemetry.input_tokens = thread.telemetry.input_tokens.saturating_add(total_input);
        thread.telemetry.output_tokens =
            thread.telemetry.output_tokens.saturating_add(output_tokens);
        thread.telemetry.cached_input_tokens = thread
            .telemetry
            .cached_input_tokens
            .saturating_add(cache_read_input_tokens);
        thread.telemetry.context_tokens = thread
            .telemetry
            .context_tokens
            .max(total_input.saturating_add(output_tokens));
        thread.telemetry.max_context_tokens = agent_core::model_max_context_tokens(model);
        let step_cost = cost_micro_usd.or_else(|| {
            estimate_cost_micro_usd(
                model,
                total_input,
                output_tokens,
                cache_read_input_tokens,
                cache_creation_input_tokens,
            )
        });
        if let Some(delta_cost) = step_cost {
            thread.telemetry.cost_micro_usd = Some(
                thread
                    .telemetry
                    .cost_micro_usd
                    .unwrap_or(0)
                    .saturating_add(delta_cost),
            );
        }

        let model_key = model.trim();
        if !model_key.is_empty() {
            let entry = self
                .model_usage
                .entry(model_key.to_owned())
                .or_insert_with(|| ModelUsageEntry {
                    model: model_key.to_owned(),
                    input_tokens: 0,
                    output_tokens: 0,
                    cached_input_tokens: 0,
                    requests: 0,
                    cost_micro_usd: 0,
                    last_used_at: ts,
                });
            entry.input_tokens = entry.input_tokens.saturating_add(total_input);
            entry.output_tokens = entry.output_tokens.saturating_add(output_tokens);
            entry.cached_input_tokens = entry
                .cached_input_tokens
                .saturating_add(cache_read_input_tokens);
            entry.requests = entry.requests.saturating_add(1);
            if let Some(delta_cost) = step_cost {
                entry.cost_micro_usd = entry.cost_micro_usd.saturating_add(delta_cost);
            }
            entry.last_used_at = ts;
        }
    }

    pub(crate) fn record_context_window(
        &mut self,
        thread_id: &ThreadId,
        window: Option<u64>,
        overflowed: bool,
        ts: DateTime<Utc>,
    ) {
        let thread = self.ensure_thread(thread_id, ts);
        thread.telemetry.context_window = window;
        if let Some(window) = window {
            thread.telemetry.max_context_tokens = window;
        }
        let first_overflow = overflowed && !thread.telemetry.context_overflowed;
        thread.telemetry.context_overflowed |= overflowed;
        if first_overflow {
            let size = window.map_or_else(String::new, |w| format!(" of {w} tokens"));
            self.push_system_note(
                thread_id,
                format!(
                    "The server trimmed or shifted context to fit its window{size}; older messages may be ignored. Compact the thread or raise OLLAMA_CONTEXT_LENGTH / num_ctx."
                ),
                ts,
            );
        }
    }

    pub(crate) fn append_text_delta(
        &mut self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        item_id: &ItemId,
        delta: &str,
        ts: DateTime<Utc>,
    ) {
        let thread = self.ensure_thread(thread_id, ts);
        thread.summary.updated_at = ts;
        if let Some(ThreadItem::AssistantText { text, .. }) = thread.items.iter_mut().rev().find(
            |item| matches!(item, ThreadItem::AssistantText { item_id: id, .. } if id == item_id),
        ) {
            text.push_str(delta);
            clamp_bounded_text(text, MAX_ASSISTANT_TEXT_BYTES);
            return;
        }
        let mut initial = delta.to_owned();
        clamp_bounded_text(&mut initial, MAX_ASSISTANT_TEXT_BYTES);
        let frame_id = next_frame_id(&thread.items);
        push_bounded(
            &mut thread.items,
            ThreadItem::AssistantText {
                item_id: item_id.clone(),
                turn_id: turn_id.clone(),
                text: initial,
                status: None,
                frame_id,
                timestamp: ts,
            },
            MAX_ITEMS_PER_THREAD,
        );
    }

    pub(crate) fn start_tool_call(
        &mut self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        item_id: &ItemId,
        tool_name: &str,
        arguments: &Value,
        ts: DateTime<Utc>,
    ) {
        {
            let thread = self.ensure_thread(thread_id, ts);
            thread.summary.updated_at = ts;
            let frame_id = next_frame_id(&thread.items);
            push_bounded(
                &mut thread.items,
                ThreadItem::ToolCall {
                    item_id: item_id.clone(),
                    turn_id: turn_id.clone(),
                    tool_name: tool_name.to_owned(),
                    arguments: arguments.clone(),
                    output: None,
                    status: Some(FrameStatus::Running),
                    frame_id,
                    is_error: false,
                    completed: false,
                    timestamp: ts,
                },
                MAX_ITEMS_PER_THREAD,
            );
        }
        self.start_tool_task(thread_id, item_id, tool_name, ts);
    }

    pub(crate) fn complete_tool_call(
        &mut self,
        thread_id: &ThreadId,
        item_id: &ItemId,
        tool_name: &str,
        output: &ToolOutputEnvelope,
        is_error: bool,
        ts: DateTime<Utc>,
    ) {
        {
            let thread = self.ensure_thread(thread_id, ts);
            thread.summary.updated_at = ts;
            thread.telemetry.tool_calls = thread.telemetry.tool_calls.saturating_add(1);
            thread.telemetry.total_tool_duration_ms = thread
                .telemetry
                .total_tool_duration_ms
                .saturating_add(output.duration_ms);
            if let Some(ThreadItem::ToolCall {
                output: slot,
                status: status_slot,
                is_error: err_slot,
                completed,
                ..
            }) = thread.items.iter_mut().rev().find(
                |item| matches!(item, ThreadItem::ToolCall { item_id: id, .. } if id == item_id),
            ) {
                *slot = Some(output.clone());
                *status_slot = Some(if is_error {
                    FrameStatus::Failed
                } else {
                    FrameStatus::Completed
                });
                *err_slot = is_error;
                *completed = true;
            }
        }
        self.finish_tool_task(thread_id, item_id, tool_name, output, is_error, ts);
        self.record_diff(item_id, tool_name, output, is_error, ts);
    }

    pub(crate) fn push_system_note(
        &mut self,
        thread_id: &ThreadId,
        text: String,
        ts: DateTime<Utc>,
    ) {
        let thread = self.ensure_thread(thread_id, ts);
        thread.summary.updated_at = ts;
        let frame_id = next_frame_id(&thread.items);
        push_bounded(
            &mut thread.items,
            ThreadItem::SystemNote {
                item_id: format!("note-{}", uuid::Uuid::new_v4()),
                text,
                frame_id,
                timestamp: ts,
            },
            MAX_ITEMS_PER_THREAD,
        );
    }

    pub(crate) fn assign_missing_frame_ids(&mut self, thread_id: &ThreadId) {
        let Some(thread) = self.threads.get_mut(thread_id.as_str()) else {
            return;
        };
        let mut next = thread
            .items
            .iter()
            .filter_map(ThreadItem::frame_id)
            .max()
            .map_or(0, |max| max.saturating_add(1));
        for item in &mut thread.items {
            if item.frame_id().is_none() {
                item.set_frame_id(Some(next));
                next = next.saturating_add(1);
            }
        }
    }

    pub fn hydrate_thread_records(&mut self, thread_id: &ThreadId, records: &[SessionRecord]) {
        let framed: Vec<(u64, SessionRecord)> = records
            .iter()
            .enumerate()
            .map(|(index, record)| (u64::try_from(index).unwrap_or(u64::MAX), record.clone()))
            .collect();
        self.hydrate_thread_records_with_frames(thread_id, &framed);
    }

    pub fn hydrate_thread_records_with_frames(
        &mut self,
        thread_id: &ThreadId,
        records: &[(u64, SessionRecord)],
    ) {
        let already_populated = self
            .threads
            .get(thread_id.as_str())
            .is_some_and(|t| !t.items.is_empty());
        if already_populated {
            return;
        }

        let mut ts = Utc::now();
        for (idx, (frame, record)) in records.iter().enumerate() {
            let frame_id = Some(*frame);
            match record {
                SessionRecord::Header(summary) => {
                    ts = summary.updated_at;
                    let thread = self.ensure_thread(thread_id, ts);
                    thread.summary = summary.clone();
                }
                SessionRecord::Message(msg) => {
                    let body = msg.content.trim();
                    if body.is_empty() {
                        continue;
                    }
                    let thread = self.ensure_thread(thread_id, ts);
                    match msg.role {
                        MessageRole::User => {
                            push_bounded(
                                &mut thread.items,
                                ThreadItem::UserMessage {
                                    item_id: format!("hist-user-{idx}"),
                                    text: msg.content.clone(),
                                    frame_id,
                                    timestamp: ts,
                                },
                                MAX_ITEMS_PER_THREAD,
                            );
                        }
                        MessageRole::Assistant => {
                            let mut text = msg.content.clone();
                            clamp_bounded_text(&mut text, MAX_ASSISTANT_TEXT_BYTES);
                            push_bounded(
                                &mut thread.items,
                                ThreadItem::AssistantText {
                                    item_id: ItemId::new(format!("hist-asst-{idx}")),
                                    turn_id: TurnId::new(format!("hist-turn-{idx}")),
                                    text,
                                    status: Some(FrameStatus::Completed),
                                    frame_id,
                                    timestamp: ts,
                                },
                                MAX_ITEMS_PER_THREAD,
                            );
                        }
                        _ => {}
                    }
                }
                SessionRecord::Event(event) => match event {
                    HarnessEvent::ToolCallStarted {
                        item_id,
                        turn_id,
                        tool_name,
                        arguments,
                        ..
                    } => {
                        self.start_tool_call(thread_id, turn_id, item_id, tool_name, arguments, ts);
                    }
                    HarnessEvent::ToolCallCompleted {
                        item_id,
                        tool_name,
                        output,
                        is_error,
                        ..
                    } => {
                        self.complete_tool_call(
                            thread_id, item_id, tool_name, output, *is_error, ts,
                        );
                    }
                    _ => {}
                },
                _ => {}
            }
        }

        if let Some(thread) = self.threads.get_mut(thread_id.as_str()) {
            thread.active_turn_id = None;
            "Idle".clone_into(&mut thread.status_label);
        }
    }
}

fn next_frame_id(items: &[ThreadItem]) -> Option<u64> {
    match items.iter().filter_map(ThreadItem::frame_id).max() {
        Some(max) => Some(max.saturating_add(1)),
        None => u64::try_from(items.len()).ok(),
    }
}

fn estimate_cost_micro_usd(
    model: &str,
    total_input: u64,
    output_tokens: u64,
    cache_read_tokens: u64,
    cache_create_tokens: u64,
) -> Option<u64> {
    let lower = model.trim().to_ascii_lowercase();
    if lower.ends_with("-free") || lower.contains("free") {
        return Some(0);
    }
    let (in_per_m, out_per_m, cache_read_per_m, cache_write_per_m): (u64, u64, u64, u64) =
        if lower.contains("opus") {
            (15_000_000, 75_000_000, 1_500_000, 18_750_000)
        } else if lower.contains("sonnet") || lower.contains("fable") {
            (3_000_000, 15_000_000, 300_000, 3_750_000)
        } else if lower.contains("haiku") {
            (800_000, 4_000_000, 80_000, 1_000_000)
        } else if lower.contains("gpt-5") || lower.contains("codex") {
            (2_500_000, 10_000_000, 625_000, 2_500_000)
        } else if lower.contains("gpt-4o-mini") || lower.contains("mini") {
            (150_000, 600_000, 75_000, 150_000)
        } else if lower.contains("gpt-4") || lower.contains("o1") || lower.contains("o3") {
            (2_500_000, 10_000_000, 1_250_000, 2_500_000)
        } else if lower.contains("deepseek") {
            (270_000, 1_100_000, 70_000, 270_000)
        } else {
            return None;
        };
    let uncached_input = total_input
        .saturating_sub(cache_read_tokens)
        .saturating_sub(cache_create_tokens);
    let total_pico = u128::from(uncached_input)
        .saturating_mul(u128::from(in_per_m))
        .saturating_add(u128::from(cache_read_tokens).saturating_mul(u128::from(cache_read_per_m)))
        .saturating_add(
            u128::from(cache_create_tokens).saturating_mul(u128::from(cache_write_per_m)),
        )
        .saturating_add(u128::from(output_tokens).saturating_mul(u128::from(out_per_m)));
    u64::try_from(total_pico / 1_000_000).ok()
}

#[cfg(test)]
mod tests {
    use agent_core::{ChatMessage, SessionRecord};
    use agent_protocol::{ThreadId, ThreadSummary};
    use chrono::Utc;

    use crate::state::{DesktopConfig, StudioStore, ThreadItem};

    #[test]
    fn hydrates_saved_session_records_without_duplicating() {
        let mut store = StudioStore::new(&DesktopConfig::default());
        let tid = ThreadId::new("thread-hydrate-test");
        let now = Utc::now();
        let records = vec![
            SessionRecord::Header(ThreadSummary {
                thread_id: tid.clone(),
                title: Some("Audit Repo".to_owned()),
                workspace_dir: Some(".".to_owned()),
                created_at: now,
                updated_at: now,
                turn_count: 1,
            }),
            SessionRecord::Message(ChatMessage::user("Find 20 issues")),
            SessionRecord::Message(ChatMessage::assistant("Here are all 20 issues...")),
        ];

        store.hydrate_thread_records(&tid, &records);
        store.hydrate_thread_records(&tid, &records);

        let snap = store.snapshot();
        let thread = snap.threads.iter().find(|t| t.summary.thread_id == tid);
        assert!(thread.is_some());
        if let Some(thread) = thread {
            assert_eq!(thread.items.len(), 2);
            assert!(matches!(
                &thread.items[0],
                ThreadItem::UserMessage { text, .. } if text == "Find 20 issues"
            ));
            assert!(matches!(
                &thread.items[1],
                ThreadItem::AssistantText { text, .. } if text == "Here are all 20 issues..."
            ));
        }
    }

    #[test]
    fn hydrates_compacted_view_with_raw_frame_ids() {
        let mut store = StudioStore::new(&DesktopConfig::default());
        let tid = ThreadId::new("thread-compacted-hydrate-test");
        let now = Utc::now();
        let records = vec![
            (
                0,
                SessionRecord::Header(ThreadSummary {
                    thread_id: tid.clone(),
                    title: Some("Compacted".to_owned()),
                    workspace_dir: Some(".".to_owned()),
                    created_at: now,
                    updated_at: now,
                    turn_count: 2,
                }),
            ),
            (
                2,
                SessionRecord::Message(ChatMessage::user("Preserved question")),
            ),
            (
                4,
                SessionRecord::Message(ChatMessage::assistant("Preserved answer")),
            ),
        ];

        store.hydrate_thread_records_with_frames(&tid, &records);

        let snap = store.snapshot();
        let threads: Vec<_> = snap
            .threads
            .iter()
            .filter(|t| t.summary.thread_id == tid)
            .collect();
        assert_eq!(threads.len(), 1, "hydrated thread");
        let thread = threads[0];
        assert_eq!(thread.items.len(), 2);
        assert_eq!(thread.items[0].frame_id(), Some(2));
        assert_eq!(thread.items[1].frame_id(), Some(4));
    }
}
