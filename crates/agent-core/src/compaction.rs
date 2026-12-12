use crate::provider::{ChatMessage, MessageRole};
use crate::truncation::truncate_head_tail;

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

        let split_idx = non_system
            .len()
            .saturating_sub(self.preserve_recent_messages);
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
