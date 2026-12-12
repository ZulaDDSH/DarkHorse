use chrono::Utc;

use super::StudioStore;
use super::bounded::push_bounded_deque;
use super::types::{BoardMessage, MAX_BOARD_MESSAGES};

impl StudioStore {
    pub fn push_board_message(
        &mut self,
        agent: impl Into<String>,
        role: impl Into<String>,
        text: impl Into<String>,
    ) {
        let seq = self.next_board_seq;
        self.next_board_seq = self.next_board_seq.saturating_add(1);
        push_bounded_deque(
            &mut self.board_messages,
            BoardMessage {
                seq,
                timestamp: Utc::now(),
                agent: agent.into(),
                role: role.into(),
                text: text.into(),
            },
            MAX_BOARD_MESSAGES,
        );
    }
}
