//! Sub-agent context windows: discovery, trimming and overflow notices, shared with the lead loop.

use agent_core::{ChatMessage, LlmProvider};
use agent_harness::HarnessError;
use agent_harness::runtime::{compact_for_request, context_overflowed};
use agent_protocol::ThreadId;

use super::SwarmCoordinator;

/// Recent messages a sub-agent keeps verbatim when its history is compacted.
const PRESERVE_RECENT_MESSAGES: usize = 12;

impl SwarmCoordinator {
    /// The window for one step: the lead thread's override, else what the provider serves.
    pub(super) async fn step_window(&self, thread_id: &ThreadId, model: &str) -> Option<u64> {
        let overridden = self
            .context_windows
            .as_ref()
            .and_then(|provider| provider(thread_id))
            .filter(|window| *window > 0);
        match overridden {
            Some(window) => Some(window),
            None => self.provider.context_window(model).await,
        }
    }
}

/// Trims one step's history to the window and returns a notice when messages were compacted.
pub(super) fn fit_step(
    model: &str,
    window: Option<u64>,
    system_prompt: &str,
    tool_tokens: u64,
    messages: &mut Vec<ChatMessage>,
) -> Result<Option<String>, HarnessError> {
    let compaction = compact_for_request(
        model,
        window,
        None,
        PRESERVE_RECENT_MESSAGES,
        Some(system_prompt),
        tool_tokens,
        messages.as_slice(),
    )?;
    if !compaction.compacted {
        return Ok(None);
    }
    *messages = compaction.messages;
    Ok(Some(match window {
        Some(window) => {
            format!("Older messages were compacted to fit the {window}-token context window.")
        }
        None => "Older messages were compacted to fit the model's context budget.".to_owned(),
    }))
}

/// Warns when a reply's usage reached the window, or the prompt shrank without compaction.
pub(super) fn overflow_notice(
    window: Option<u64>,
    usage: (u64, u64),
    previous_input: Option<u64>,
) -> Option<String> {
    if !context_overflowed(window, usage.0, usage.1, previous_input) {
        return None;
    }
    let window = window.unwrap_or_default();
    Some(format!(
        "The server may have dropped part of this sub-agent's context: it reached the {window}-token window."
    ))
}
