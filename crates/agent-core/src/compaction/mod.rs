use crate::provider::{ChatMessage, MessageRole};
use crate::truncation::truncate_head_tail;

const MIN_COMPACT_TOKENS: u64 = 8_000;
const DEFAULT_COMPACT_RATIO_NUM: u64 = 4;
const DEFAULT_COMPACT_RATIO_DEN: u64 = 5;
const SUMMARY_PREFIX: &str = "Compacted ";
const SUMMARY_SUFFIX: &str = " earlier messages:";
const MIN_SUMMARY_BYTES: usize = 256;

pub fn model_max_context_tokens(model: &str) -> u64 {
    let lower = model.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return 200_000;
    }
    if lower.contains("subq-savant") {
        4_194_304
    } else if lower.contains("gpt-4.1")
        || lower.contains("gemini")
        || lower.contains("hy4")
        || lower.contains("muse-ember")
        || lower.contains("muse-spark")
        || lower.contains("nemotron-3.5-super")
        || lower.contains("tidepool")
        || (lower.contains("claude") && lower.contains("1m"))
    {
        1_048_576
    } else if lower.contains("gpt-5") || lower.contains("codex") {
        272_000
    } else if lower.contains("flint")
        || lower.contains("iceman")
        || lower.contains("nemotron-3.5-lightning")
        || lower.contains("qwen")
        || lower.contains("kimi")
        || lower.contains("minimax")
        || lower.contains("glm-")
        || lower.contains("grok")
    {
        262_144
    } else if lower.contains("claude")
        || lower.contains("o1")
        || lower.contains("o3")
        || lower.contains("o4")
        || lower.contains("big-pickle")
        || lower.contains("deepseek")
        || lower.contains("mimo")
        || lower.contains("beam")
        || lower.contains("longcat")
    {
        200_000
    } else if lower.contains("gpt-4o") || lower.contains("gpt-4-") {
        128_000
    } else {
        200_000
    }
}

pub fn default_compact_tokens(model: &str) -> u64 {
    model_max_context_tokens(model).saturating_mul(DEFAULT_COMPACT_RATIO_NUM)
        / DEFAULT_COMPACT_RATIO_DEN
}

pub fn clamp_compact_tokens(model: &str, requested: Option<u64>) -> u64 {
    clamp_compact_to_window(model_max_context_tokens(model), requested)
}

/// Compaction threshold for a context window, leaving room for the reply.
pub fn clamp_compact_to_window(window: u64, requested: Option<u64>) -> u64 {
    let default = window.saturating_mul(DEFAULT_COMPACT_RATIO_NUM) / DEFAULT_COMPACT_RATIO_DEN;
    let floor = MIN_COMPACT_TOKENS.min(default);
    requested.unwrap_or(default).clamp(floor, window)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompactionResult {
    pub messages: Vec<ChatMessage>,
    pub compacted: bool,
    pub before_tokens: u64,
    pub after_tokens: u64,
    pub summary: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContextCompactor {
    max_tokens: usize,
    preserve_recent_messages: usize,
    keep_last_prompt: bool,
}

impl ContextCompactor {
    pub const fn new(max_tokens: usize, preserve_recent_messages: usize) -> Self {
        Self {
            max_tokens,
            preserve_recent_messages,
            keep_last_prompt: false,
        }
    }

    /// Carries the latest user message over verbatim instead of summarising it.
    pub const fn keeping_last_prompt(mut self) -> Self {
        self.keep_last_prompt = true;
        self
    }

    pub const fn max_tokens(&self) -> usize {
        self.max_tokens
    }

    pub const fn preserve_recent_messages(&self) -> usize {
        self.preserve_recent_messages
    }

    pub fn estimate_tokens(text: &str) -> usize {
        text.len().div_ceil(4)
    }

    pub fn estimate_message_tokens(message: &ChatMessage) -> usize {
        let mut total = 4 + Self::estimate_tokens(&message.content);
        for call in &message.tool_calls {
            total += Self::estimate_tokens(&call.name);
            total += Self::estimate_tokens(&call.arguments.to_string());
        }
        total
    }

    pub fn estimate_total_tokens(system: Option<&str>, messages: &[ChatMessage]) -> usize {
        let sys = system.map_or(0, Self::estimate_tokens);
        let msg_sum: usize = messages.iter().map(Self::estimate_message_tokens).sum();
        sys.saturating_add(msg_sum)
    }

    pub fn compact(&self, system: Option<&str>, messages: &[ChatMessage]) -> CompactionResult {
        let before = Self::estimate_total_tokens(system, messages);
        let before_u64 = u64::try_from(before).unwrap_or(u64::MAX);

        if before <= self.max_tokens || messages.len() <= self.preserve_recent_messages {
            return unchanged(messages, before_u64);
        }

        let mut system_messages = Vec::new();
        let mut non_system = Vec::new();
        // Under a token budget, earlier summaries fold into the new one so they cannot pile up.
        let mut earlier_lines = Vec::new();
        for msg in messages {
            if msg.role != MessageRole::System {
                non_system.push(msg.clone());
            } else if let Some(lines) = summary_body(&msg.content).filter(|_| self.max_tokens > 0) {
                earlier_lines.extend(lines.lines().map(str::to_owned));
            } else {
                system_messages.push(msg.clone());
            }
        }

        if non_system.len() <= self.preserve_recent_messages {
            return unchanged(messages, before_u64);
        }

        let mut split_idx = non_system
            .len()
            .saturating_sub(self.preserve_recent_messages);
        while split_idx > 0
            && non_system
                .get(split_idx)
                .is_some_and(|msg| msg.role == MessageRole::Tool)
        {
            split_idx -= 1;
        }
        let prompt = non_system
            .iter()
            .rposition(|msg| msg.role == MessageRole::User)
            .filter(|&index| self.keep_last_prompt && index < split_idx)
            .map(|index| non_system.remove(index));
        if prompt.is_some() {
            split_idx -= 1;
        }
        if split_idx == 0 {
            return unchanged(messages, before_u64);
        }
        let older = &non_system[..split_idx];
        let recent = &non_system[split_idx..];

        let mut summary_lines = Vec::with_capacity(older.len() + earlier_lines.len() + 1);
        summary_lines.push(format!("{SUMMARY_PREFIX}{}{SUMMARY_SUFFIX}", older.len()));
        summary_lines.append(&mut earlier_lines);
        for msg in older {
            let role = match msg.role {
                MessageRole::System => "system",
                MessageRole::User => "user",
                MessageRole::Assistant => "assistant",
                MessageRole::Tool => "tool",
            };
            let snippet = truncate_head_tail(&msg.content, 160, 2);
            let single_line = snippet.content.replace('\n', " ");
            summary_lines.push(format!("- [{role}] {single_line}"));
        }

        let summary_text = summary_lines.join("\n");
        let summary_budget_bytes = (self.max_tokens / 4)
            .saturating_mul(4)
            .max(MIN_SUMMARY_BYTES);
        let bounded_summary = truncate_head_tail(&summary_text, summary_budget_bytes, 40).content;

        let mut compacted_messages = Vec::with_capacity(system_messages.len() + 2 + recent.len());
        compacted_messages.extend(system_messages);
        compacted_messages.push(ChatMessage::system(bounded_summary.clone()));
        compacted_messages.extend(prompt);
        compacted_messages.extend_from_slice(recent);

        let after = Self::estimate_total_tokens(system, &compacted_messages);
        let after_u64 = u64::try_from(after).unwrap_or(u64::MAX);

        CompactionResult {
            messages: compacted_messages,
            compacted: true,
            before_tokens: before_u64,
            after_tokens: after_u64,
            summary: Some(bounded_summary),
        }
    }

    /// Shrinks the compaction summary of an over-budget request, or drops it
    /// when too little room is left. `summary` still reports the full text.
    pub fn fit_summary(&self, system: Option<&str>, result: &mut CompactionResult) {
        let total = Self::estimate_total_tokens(system, &result.messages);
        let summaries: usize = result
            .messages
            .iter()
            .filter(|msg| is_summary(msg))
            .map(Self::estimate_message_tokens)
            .sum();
        if total <= self.max_tokens || summaries == 0 {
            return;
        }
        let room = self.max_tokens.saturating_sub(total - summaries);
        let bytes = room.saturating_sub(4).saturating_mul(4);
        if bytes < MIN_SUMMARY_BYTES {
            result.messages.retain(|msg| !is_summary(msg));
        } else {
            for msg in result.messages.iter_mut().filter(|msg| is_summary(msg)) {
                // The header is what marks a summary, so only the body is cut.
                if let Some((header, body)) = msg.content.split_once('\n') {
                    let body_bytes = bytes.saturating_sub(header.len() + 1);
                    // A line limit equal to the line count keeps the newest lines too.
                    let body = truncate_head_tail(body, body_bytes, body.lines().count()).content;
                    msg.content = format!("{header}\n{body}");
                }
            }
        }
        let after = Self::estimate_total_tokens(system, &result.messages);
        result.after_tokens = u64::try_from(after).unwrap_or(u64::MAX);
        result.compacted = true;
    }
}

fn unchanged(messages: &[ChatMessage], tokens: u64) -> CompactionResult {
    CompactionResult {
        messages: messages.to_vec(),
        compacted: false,
        before_tokens: tokens,
        after_tokens: tokens,
        summary: None,
    }
}

fn is_summary(message: &ChatMessage) -> bool {
    message.role == MessageRole::System && summary_body(&message.content).is_some()
}

fn summary_body(content: &str) -> Option<&str> {
    let (header, body) = content.split_once('\n')?;
    (header.starts_with(SUMMARY_PREFIX) && header.ends_with(SUMMARY_SUFFIX)).then_some(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_windows_compact_below_the_fixed_floor() {
        assert_eq!(clamp_compact_to_window(4_096, None), 3_276);
        assert_eq!(clamp_compact_to_window(4_096, Some(100_000)), 4_096);
        assert_eq!(clamp_compact_to_window(4_096, Some(100)), 3_276);
        assert_eq!(clamp_compact_to_window(200_000, Some(1_000)), 8_000);
    }

    #[test]
    fn repeated_compaction_keeps_one_summary() {
        let compactor = ContextCompactor::new(100, 1);
        let first = compactor.compact(
            None,
            &[
                ChatMessage::user(format!("first {}", "x".repeat(400))),
                ChatMessage::assistant("second"),
            ],
        );
        let mut messages = first.messages;
        messages.push(ChatMessage::user("y".repeat(400)));
        messages.push(ChatMessage::assistant("fourth"));
        let second = compactor.compact(None, &messages);
        let summaries: Vec<&ChatMessage> = second
            .messages
            .iter()
            .filter(|msg| msg.role == MessageRole::System)
            .collect();
        assert_eq!(summaries.len(), 1);
        assert!(summaries[0].content.contains("first"));
    }

    #[test]
    fn kept_prompt_follows_the_summary_verbatim() {
        let prompt = format!("task {}", "x".repeat(400));
        let messages = [
            ChatMessage::user("earlier question"),
            ChatMessage::assistant("earlier answer"),
            ChatMessage::user(prompt.clone()),
            ChatMessage::assistant("step one"),
            ChatMessage::assistant("step two"),
        ];
        let result = ContextCompactor::new(50, 1)
            .keeping_last_prompt()
            .compact(None, &messages);
        assert!(result.compacted);
        assert_eq!(result.messages.len(), 3);
        assert_eq!(result.messages[0].role, MessageRole::System);
        assert!(result.messages[0].content.contains("step one"));
        assert!(!result.messages[0].content.contains("task"));
        assert_eq!(result.messages[1].content, prompt);
        assert_eq!(result.messages[2].content, "step two");
    }

    #[test]
    fn kept_prompt_alone_leaves_nothing_to_compact() {
        let messages = [
            ChatMessage::user("x".repeat(400)),
            ChatMessage::assistant("step one"),
        ];
        let result = ContextCompactor::new(50, 1)
            .keeping_last_prompt()
            .compact(None, &messages);
        assert!(!result.compacted);
        assert_eq!(result.messages, messages);
    }

    #[test]
    fn fitting_shrinks_the_summary_and_then_drops_it() {
        let mut messages: Vec<ChatMessage> = (0..20)
            .map(|_| ChatMessage::user("x".repeat(200)))
            .collect();
        messages.push(ChatMessage::user("task"));
        let mut result = ContextCompactor::new(1_000, 1).compact(None, &messages);
        assert!(result.after_tokens > 200);

        ContextCompactor::new(200, 1).fit_summary(None, &mut result);
        assert!(result.after_tokens <= 200, "{}", result.after_tokens);
        assert_eq!(result.messages.len(), 2);
        assert!(is_summary(&result.messages[0]));
        let newest = result.messages[0].content.lines().last();
        assert!(newest.is_some_and(|line| line.starts_with("- [user] ")));

        ContextCompactor::new(20, 1).fit_summary(None, &mut result);
        assert_eq!(result.messages, [ChatMessage::user("task")]);
    }

    #[test]
    fn model_limits_and_clamping_respect_model_max() {
        assert_eq!(
            model_max_context_tokens("opencode/flint-v1.1-free"),
            262_144
        );
        assert_eq!(
            model_max_context_tokens("opencode/muse-ember-1.1-free"),
            1_048_576
        );
        assert_eq!(model_max_context_tokens("claude-sonnet-5-5"), 200_000);
        assert_eq!(default_compact_tokens("claude-sonnet-5-5"), 160_000);
        assert_eq!(clamp_compact_tokens("claude-sonnet-5-5", None), 160_000);
        assert_eq!(
            clamp_compact_tokens("claude-sonnet-5-5", Some(500_000)),
            200_000
        );
        assert_eq!(
            clamp_compact_tokens("claude-sonnet-5-5", Some(1_000)),
            8_000
        );
        assert_eq!(
            clamp_compact_tokens("claude-sonnet-5-5", Some(120_000)),
            120_000
        );
    }

    #[test]
    fn compaction_keeps_tool_results_with_their_tool_call() {
        let call = ChatMessage {
            role: MessageRole::Assistant,
            content: String::new(),
            name: None,
            tool_calls: vec![crate::provider::ToolCallRequest {
                id: "call_1".to_owned(),
                name: "read_file".to_owned(),
                arguments: serde_json::json!({"path": "a.rs"}),
            }],
            tool_call_id: None,
        };
        let filler = "x".repeat(400);
        let messages = vec![
            ChatMessage::user(filler.clone()),
            ChatMessage::assistant(filler.clone()),
            ChatMessage::user(filler),
            call,
            ChatMessage::tool_result("call_1", "read_file", "a"),
            ChatMessage::tool_result("call_1", "read_file", "b"),
            ChatMessage::assistant("done"),
        ];
        let result = ContextCompactor::new(50, 3).compact(None, &messages);
        assert!(result.compacted);
        let first_recent = result
            .messages
            .iter()
            .find(|msg| msg.role != MessageRole::System);
        assert_eq!(first_recent.map(|m| m.role), Some(MessageRole::Assistant));
        assert_eq!(first_recent.map(|m| m.tool_calls.len()), Some(1));
        let tool_count = result
            .messages
            .iter()
            .filter(|msg| msg.role == MessageRole::Tool)
            .count();
        assert_eq!(tool_count, 2);
    }
}
