use crate::provider::{ChatMessage, MessageRole};
use crate::truncation::truncate_head_tail;

const MIN_COMPACT_TOKENS: u64 = 8_000;
const DEFAULT_COMPACT_RATIO_NUM: u64 = 4;
const DEFAULT_COMPACT_RATIO_DEN: u64 = 5;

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
    let max_ctx = model_max_context_tokens(model);
    let target = requested.unwrap_or_else(|| default_compact_tokens(model));
    let floor = MIN_COMPACT_TOKENS.min(max_ctx);
    target.clamp(floor, max_ctx)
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
}

impl ContextCompactor {
    pub const fn new(max_tokens: usize, preserve_recent_messages: usize) -> Self {
        Self {
            max_tokens,
            preserve_recent_messages,
        }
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
            return CompactionResult {
                messages: messages.to_vec(),
                compacted: false,
                before_tokens: before_u64,
                after_tokens: before_u64,
                summary: None,
            };
        }

        let mut system_messages = Vec::new();
        let mut non_system = Vec::new();
        for msg in messages {
            if msg.role == MessageRole::System {
                system_messages.push(msg.clone());
            } else {
                non_system.push(msg.clone());
            }
        }

        if non_system.len() <= self.preserve_recent_messages {
            return CompactionResult {
                messages: messages.to_vec(),
                compacted: false,
                before_tokens: before_u64,
                after_tokens: before_u64,
                summary: None,
            };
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
        if split_idx == 0 {
            return CompactionResult {
                messages: messages.to_vec(),
                compacted: false,
                before_tokens: before_u64,
                after_tokens: before_u64,
                summary: None,
            };
        }
        let older = &non_system[..split_idx];
        let recent = &non_system[split_idx..];

        let mut summary_lines = Vec::with_capacity(older.len() + 1);
        summary_lines.push(format!("Compacted {} earlier messages:", older.len()));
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
        let summary_budget_bytes = (self.max_tokens / 4).saturating_mul(4).max(256);
        let bounded_summary = truncate_head_tail(&summary_text, summary_budget_bytes, 40).content;

        let mut compacted_messages = Vec::with_capacity(system_messages.len() + 1 + recent.len());
        compacted_messages.extend(system_messages);
        compacted_messages.push(ChatMessage::system(bounded_summary.clone()));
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
}

#[cfg(test)]
mod tests {
    use super::*;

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
