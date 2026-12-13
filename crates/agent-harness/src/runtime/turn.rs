use agent_core::{ChatMessage, SessionRecord, SkillLoader};
use agent_protocol::{HarnessEvent, ItemId, ThreadId, TurnId};
use chrono::Utc;
use tokio::sync::watch;

use crate::error::HarnessError;
use crate::runtime::HarnessRuntime;

impl HarnessRuntime {
    pub async fn run_turn(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        input: String,
        model_override: Option<String>,
    ) -> Result<String, HarnessError> {
        self.run_turn_with_input(thread_id, turn_id, Some(input), model_override)
            .await
    }

    pub async fn resume_turn_from_journal(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
    ) -> Result<String, HarnessError> {
        self.run_turn_with_input(thread_id, turn_id, None, None)
            .await
    }

    pub(crate) fn journal_has_completed_tool_for_item(
        &self,
        thread_id: &ThreadId,
        item_id: &ItemId,
    ) -> bool {
        let Ok(records) = self.sessions.load(thread_id) else {
            return false;
        };
        records.iter().any(|record| {
            matches!(
                record,
                SessionRecord::Event(HarnessEvent::ToolCallCompleted {
                    item_id: done_id,
                    ..
                }) if done_id == item_id
            )
        })
    }

    pub(crate) fn journal_has_completed_or_mutating_inflight_tool_for_turn(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
    ) -> bool {
        let Ok(records) = self.sessions.load(thread_id) else {
            return false;
        };
        let mut completed_item_ids: std::collections::HashSet<String> =
            std::collections::HashSet::new();
        let mut in_flight: Vec<(agent_protocol::ItemId, String)> = Vec::new();
        for record in &records {
            let SessionRecord::Event(event) = record else {
                continue;
            };
            match event {
                HarnessEvent::ToolCallCompleted {
                    item_id,
                    turn_id: t,
                    ..
                } if t == turn_id => {
                    completed_item_ids.insert(item_id.as_str().to_owned());
                }
                HarnessEvent::ToolCallStarted {
                    item_id,
                    tool_name,
                    turn_id: t,
                    ..
                } if t == turn_id => {
                    in_flight.push((item_id.clone(), tool_name.clone()));
                }
                HarnessEvent::ToolInterruptedByRestart { item_id, .. } => {
                    in_flight.retain(|(id, _)| id != item_id);
                }
                _ => {}
            }
        }
        if !completed_item_ids.is_empty() {
            return true;
        }
        in_flight.iter().any(|(_, tool_name)| {
            let lower = tool_name.to_ascii_lowercase();
            let mutating_name = lower.contains("write")
                || lower.contains("shell")
                || lower.contains("exec")
                || lower.contains("edit")
                || lower.contains("delete")
                || lower.contains("move")
                || lower.contains("patch");
            if mutating_name {
                return true;
            }
            self.tools.get(tool_name).is_some_and(|tool| {
                matches!(
                    tool.approval_kind(),
                    Some(
                        agent_protocol::ApprovalKind::FileWrite
                            | agent_protocol::ApprovalKind::ShellCommand
                    )
                )
            })
        })
    }

    async fn run_turn_with_input(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        input: Option<String>,
        model_override: Option<String>,
    ) -> Result<String, HarnessError> {
        let (cancel_tx, cancel_rx) = watch::channel(false);
        {
            let mut guard = self
                .active_turns
                .lock()
                .map_err(|_| HarnessError::InvalidState("active_turns lock poisoned".to_owned()))?;
            guard.insert(turn_id.clone(), (thread_id.clone(), cancel_tx));
        }

        let result = self
            .run_turn_inner(thread_id, turn_id, input, model_override, cancel_rx)
            .await;

        if let Ok(mut guard) = self.active_turns.lock() {
            guard.remove(turn_id);
        }

        match &result {
            Ok(_) => {
                let completed = HarnessEvent::TurnCompleted {
                    thread_id: thread_id.clone(),
                    turn_id: turn_id.clone(),
                    completed_at: Utc::now(),
                };
                let _ = self.event_tx.send(completed.clone());
                let _ = self
                    .sessions
                    .append(thread_id, &SessionRecord::Event(completed));
            }
            Err(err) => {
                let failed = HarnessEvent::TurnFailed {
                    thread_id: thread_id.clone(),
                    turn_id: turn_id.clone(),
                    error: err.to_string(),
                    failed_at: Utc::now(),
                };
                let _ = self.event_tx.send(failed.clone());
                let _ = self
                    .sessions
                    .append(thread_id, &SessionRecord::Event(failed));
            }
        }

        result
    }

    #[allow(clippy::too_many_lines)]
    async fn run_turn_inner(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        input: Option<String>,
        model_override: Option<String>,
        cancel_rx: watch::Receiver<bool>,
    ) -> Result<String, HarnessError> {
        let model = self.promote_and_resolve_turn_model(thread_id, model_override)?;

        self.record_checkpoint_at_current_frame(thread_id);

        let started = HarnessEvent::TurnStarted {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            started_at: Utc::now(),
        };
        let _ = self.event_tx.send(started.clone());
        self.sessions
            .append(thread_id, &SessionRecord::Event(started))?;

        let records = self.sessions.load(thread_id)?;
        let mut messages: Vec<ChatMessage> = records
            .into_iter()
            .filter_map(|rec| match rec {
                SessionRecord::Message(msg) => Some(msg),
                _ => None,
            })
            .collect();

        if let Some(user_input) = input {
            let user_msg = ChatMessage::user(user_input);
            self.sessions
                .append(thread_id, &SessionRecord::Message(user_msg.clone()))?;
            messages.push(user_msg);
            self.record_checkpoint_at_current_frame(thread_id);
        }

        let rules = SkillLoader::load_workspace_rules(&self.config.workspace_dir)?;
        let pinned_memory = self.pinned_memory_prefix_for_thread(thread_id);
        let plugin_prefix = self.render_enabled_skill_pack_prefix()?;
        let mut sections: Vec<String> = Vec::new();
        if let Some(pinned) = pinned_memory {
            sections.push(pinned);
        }
        if !rules.is_empty() {
            sections.push(rules.combined());
        }
        if let Some(prefix) = plugin_prefix {
            sections.push(prefix);
        }
        let system_prompt = if sections.is_empty() {
            None
        } else {
            Some(sections.join("\n\n---\n\n"))
        };

        let tool_specs = self.tools.list_specs();

        for _step in 0..self.config.max_tool_steps {
            if *cancel_rx.borrow() {
                return Err(HarnessError::TurnCancelled {
                    turn_id: turn_id.clone(),
                });
            }

            let compaction = self.compactor.compact(system_prompt.as_deref(), &messages);
            if compaction.compacted {
                messages = compaction.messages;
                let event = HarnessEvent::ContextCompacted {
                    thread_id: thread_id.clone(),
                    turn_id: turn_id.clone(),
                    before_tokens: compaction.before_tokens,
                    after_tokens: compaction.after_tokens,
                    summary: compaction.summary,
                };
                let _ = self.event_tx.send(event.clone());
                self.sessions
                    .append(thread_id, &SessionRecord::Event(event))?;
            }

            let streamed = self
                .stream_completion_for_turn(
                    thread_id,
                    turn_id,
                    &model,
                    system_prompt.clone(),
                    &messages,
                    &tool_specs,
                    &cancel_rx,
                )
                .await?;
            let assistant_text = streamed.assistant_text;
            let tool_calls = streamed.tool_calls;

            let mut assistant_msg = ChatMessage::assistant(assistant_text.clone());
            assistant_msg.tool_calls.clone_from(&tool_calls);
            self.sessions
                .append(thread_id, &SessionRecord::Message(assistant_msg.clone()))?;
            messages.push(assistant_msg);

            if tool_calls.is_empty() {
                return Ok(assistant_text);
            }

            for call in tool_calls {
                if *cancel_rx.borrow() {
                    return Err(HarnessError::TurnCancelled {
                        turn_id: turn_id.clone(),
                    });
                }
                let item_id = ItemId::new(call.id.clone());
                let envelope = self
                    .execute_tool_with_policy(
                        thread_id,
                        turn_id,
                        &item_id,
                        &call.name,
                        call.arguments,
                    )
                    .await?;
                let content = serde_json::to_string(&envelope)?;
                let tool_msg = ChatMessage::tool_result(call.id, call.name, content);
                self.sessions
                    .append(thread_id, &SessionRecord::Message(tool_msg.clone()))?;
                messages.push(tool_msg);
            }
        }

        Err(HarnessError::MaxStepsExceeded {
            max_steps: self.config.max_tool_steps,
        })
    }
}
