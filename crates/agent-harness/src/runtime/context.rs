//! Context window limits and the handling of replies that did not complete.

use agent_core::{
    ChatMessage, CompactionResult, ContextCompactor, SessionRecord, ToolSpec,
    clamp_compact_to_window, clamp_compact_tokens,
};
use agent_protocol::ThreadId;

use super::HarnessRuntime;
use crate::error::HarnessError;

impl HarnessRuntime {
    /// Sets the user's context window for a thread; `None` or zero clears it.
    pub fn set_thread_context_window(&self, thread_id: &ThreadId, window: Option<u64>) {
        if let Ok(mut guard) = self.thread_context_windows.lock() {
            match window.filter(|window| *window > 0) {
                Some(window) => guard.insert(thread_id.clone(), window),
                None => guard.remove(thread_id),
            };
        }
    }

    pub(super) fn context_window_override(&self, thread_id: &ThreadId) -> Option<u64> {
        self.thread_context_windows
            .lock()
            .ok()
            .and_then(|guard| guard.get(thread_id).copied())
            .or(self.config.context_window)
    }

    pub(super) fn journal_partial_reply(&self, thread_id: &ThreadId, text: &str) {
        if !text.is_empty() {
            let message = ChatMessage::assistant(text);
            let _ = self
                .sessions
                .append(thread_id, &SessionRecord::Message(message));
        }
    }
}

pub(super) fn tool_spec_tokens(specs: &[ToolSpec]) -> u64 {
    serde_json::to_string(specs).map_or(0, |json| {
        u64::try_from(ContextCompactor::estimate_tokens(&json)).unwrap_or(u64::MAX)
    })
}

/// Compacts history for one request. A window reported by the server or set by
/// the user is enforced; a window guessed from the model name is not.
pub(super) fn compact_for_request(
    model: &str,
    window: Option<u64>,
    requested: Option<u64>,
    preserve: usize,
    system: Option<&str>,
    tool_tokens: u64,
    messages: &[ChatMessage],
) -> Result<CompactionResult, HarnessError> {
    let threshold = match window {
        Some(window) => clamp_compact_to_window(window, requested)
            .min(window.saturating_mul(4) / 5)
            .saturating_sub(tool_tokens),
        None => clamp_compact_tokens(model, requested),
    };
    let target = usize::try_from(threshold).unwrap_or(usize::MAX).max(1);
    let mut best = ContextCompactor::new(target, preserve).compact(system, messages);
    if let Some(window) = window {
        let mut keep = preserve;
        while best.after_tokens > threshold && keep > 1 {
            keep /= 2;
            let tighter = ContextCompactor::new(target, keep).compact(system, messages);
            if tighter.compacted && tighter.after_tokens < best.after_tokens {
                best = tighter;
            }
        }
        let estimated = best.after_tokens.saturating_add(tool_tokens);
        if estimated > window {
            return Err(HarnessError::ContextWindowExceeded { estimated, window });
        }
    }
    Ok(best)
}

/// Infers that the server dropped or shifted context, which `/v1` never reports.
pub(super) fn context_overflowed(
    window: Option<u64>,
    input: u64,
    output: u64,
    previous_input: Option<u64>,
) -> bool {
    window.is_some_and(|window| {
        input.saturating_add(output) >= window
            || (input > 0 && previous_input.is_some_and(|previous| input < previous))
    })
}

pub(super) fn truncation_error(
    stop_reason: String,
    usage: Option<(u64, u64)>,
    window: Option<u64>,
) -> HarnessError {
    let mut facts = Vec::new();
    if let Some((prompt, reply)) = usage {
        facts.push(format!("prompt {prompt} tokens, reply {reply} tokens"));
    }
    if let Some(window) = window {
        facts.push(format!("window {window}"));
    }
    let advice = if stop_reason == "error" {
        "the provider failed part way through"
    } else if window.is_some() {
        "compact the thread or raise OLLAMA_CONTEXT_LENGTH / num_ctx"
    } else {
        "ask for a shorter reply or compact the thread"
    };
    facts.push(advice.to_owned());
    HarnessError::ResponseTruncated {
        stop_reason,
        detail: facts.join("; "),
    }
}
