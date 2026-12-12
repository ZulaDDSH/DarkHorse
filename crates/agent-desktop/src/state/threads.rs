use agent_protocol::{ItemId, ThreadId, ThreadSummary, ToolOutputEnvelope, TurnId};
use chrono::{DateTime, Utc};
use serde_json::Value;

use super::StudioStore;
use super::bounded::push_bounded;
use super::types::{MAX_ITEMS_PER_THREAD, ThreadItem, ThreadView};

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
                    items: Vec::new(),
                });
        }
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
                status_label: "Moving".to_owned(),
                active_turn_id: None,
                items: Vec::new(),
            })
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
            return;
        }
        push_bounded(
            &mut thread.items,
            ThreadItem::AssistantText {
                item_id: item_id.clone(),
                turn_id: turn_id.clone(),
                text: delta.to_owned(),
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
            push_bounded(
                &mut thread.items,
                ThreadItem::ToolCall {
                    item_id: item_id.clone(),
                    turn_id: turn_id.clone(),
                    tool_name: tool_name.to_owned(),
                    arguments: arguments.clone(),
                    output: None,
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
            if let Some(ThreadItem::ToolCall {
                output: slot,
                is_error: err_slot,
                completed,
                ..
            }) = thread.items.iter_mut().rev().find(
                |item| matches!(item, ThreadItem::ToolCall { item_id: id, .. } if id == item_id),
            ) {
                *slot = Some(output.clone());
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
        push_bounded(
            &mut thread.items,
            ThreadItem::SystemNote {
                item_id: format!("note-{}", uuid::Uuid::new_v4()),
                text,
                timestamp: ts,
            },
            MAX_ITEMS_PER_THREAD,
        );
    }
}
