use agent_protocol::{
    ApprovalDecision, ApprovalId, ApprovalRequest, HarnessEvent, ItemId, ThreadId,
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::input::InputLine;
use super::transcript::{Entry, Tone};
use crate::commands::chat::command::{ChatCommand, parse_command};
use crate::commands::runtime::{OverflowWarning, progress_line};

/// Rows moved by `PageUp` and `PageDown`.
const PAGE_ROWS: usize = 10;

/// What the event loop must do after a key press.
pub(crate) enum Action {
    Nothing,
    Quit,
    Submit(String),
    Run(ChatCommand),
    Decide {
        id: ApprovalId,
        decision: ApprovalDecision,
    },
}

/// Everything the full-screen chat shows. It handles keys and events but never draws or waits.
pub(crate) struct ChatState {
    entries: Vec<Entry>,
    input: InputLine,
    thread_id: ThreadId,
    model: String,
    busy: bool,
    streamed: bool,
    streaming_item: Option<ItemId>,
    approval: Option<ApprovalRequest>,
    overflow: OverflowWarning,
    scroll_back: usize,
}

impl ChatState {
    pub(crate) fn new(thread_id: ThreadId, model: String) -> Self {
        Self {
            entries: Vec::new(),
            input: InputLine::default(),
            thread_id,
            model,
            busy: false,
            streamed: false,
            streaming_item: None,
            approval: None,
            overflow: OverflowWarning::default(),
            scroll_back: 0,
        }
    }

    pub(crate) fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub(crate) fn input(&self) -> &InputLine {
        &self.input
    }

    pub(crate) fn thread_id(&self) -> &ThreadId {
        &self.thread_id
    }

    pub(crate) fn model(&self) -> &str {
        &self.model
    }

    pub(crate) fn scroll_back(&self) -> usize {
        self.scroll_back
    }

    pub(crate) fn approval(&self) -> Option<&ApprovalRequest> {
        self.approval.as_ref()
    }

    pub(crate) fn status_text(&self) -> &'static str {
        if self.approval.is_some() {
            "approval needed"
        } else if self.busy {
            "working"
        } else {
            "ready"
        }
    }

    pub(crate) fn switch_thread(&mut self, thread_id: ThreadId) {
        self.thread_id = thread_id;
        self.entries.clear();
        self.input.clear();
        self.busy = false;
        self.streamed = false;
        self.streaming_item = None;
        self.approval = None;
        self.overflow = OverflowWarning::default();
        self.scroll_back = 0;
    }

    pub(crate) fn push_notice(&mut self, text: &str) {
        self.entries.push(Entry::new(Tone::Notice, text));
    }

    /// Command output; lines starting with `error: ` are shown as errors.
    pub(crate) fn push_output(&mut self, line: String) {
        match line.strip_prefix("error: ") {
            Some(rest) => self.entries.push(Entry::new(Tone::Error, rest)),
            None => self.entries.push(Entry::new(Tone::Notice, line)),
        }
    }

    pub(crate) fn begin_turn(&mut self, prompt: &str) {
        self.entries.push(Entry::new(Tone::User, prompt));
        self.busy = true;
        self.streamed = false;
        self.streaming_item = None;
        self.scroll_back = 0;
    }

    /// Ends the turn. The reply is shown here only when no text streamed in.
    pub(crate) fn finish_turn(&mut self, result: Result<String, String>) {
        match result {
            Ok(reply) => {
                if !self.streamed && !reply.trim().is_empty() {
                    self.entries.push(Entry::new(Tone::Assistant, reply));
                }
            }
            Err(err) => self.entries.push(Entry::new(Tone::Error, err)),
        }
        self.busy = false;
        self.streamed = false;
        self.streaming_item = None;
        self.approval = None;
    }

    /// Pasted text goes in as one line; control characters become spaces.
    pub(crate) fn paste(&mut self, text: &str) {
        if self.approval.is_some() {
            return;
        }
        let clean: String = text
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        self.input.insert_str(&clean);
    }

    /// Applies one runtime event. Returns an approval id to approve for the session when
    /// `auto_approve` is set; otherwise the request waits for a key press.
    pub(crate) fn apply_event(
        &mut self,
        event: &HarnessEvent,
        auto_approve: bool,
    ) -> Option<ApprovalId> {
        if event_thread(event).is_some_and(|thread| *thread != self.thread_id) {
            return None;
        }
        match event {
            HarnessEvent::ApprovalRequested { request, .. } => {
                let text = format!("approval needed: {}", request.summary);
                self.entries.push(Entry::new(Tone::Activity, text));
                if auto_approve {
                    return Some(request.id.clone());
                }
                self.approval = Some(request.clone());
                return None;
            }
            HarnessEvent::ApprovalResolved {
                approval_id,
                decision,
                ..
            } => {
                if self
                    .approval
                    .as_ref()
                    .is_some_and(|pending| &pending.id == approval_id)
                {
                    self.approval = None;
                }
                let text = format!("approval {}", decision_label(decision));
                self.entries.push(Entry::new(Tone::Activity, text));
                return None;
            }
            _ => {}
        }
        if let Some(warning) = self.overflow.observe(event) {
            self.entries.push(Entry::new(Tone::Notice, warning));
        }
        match event {
            HarnessEvent::TextDelta { item_id, delta, .. } => self.append_delta(item_id, delta),
            HarnessEvent::ToolCallStarted { tool_name, .. } => {
                let text = format!("running {tool_name}");
                self.entries.push(Entry::new(Tone::Activity, text));
            }
            HarnessEvent::ContextCompacted {
                before_tokens,
                after_tokens,
                ..
            } => {
                let text = format!("context compacted: {before_tokens} -> {after_tokens} tokens");
                self.entries.push(Entry::new(Tone::Activity, text));
            }
            _ => {
                if let Some(line) = progress_line(event) {
                    self.entries.push(Entry::new(Tone::Activity, line));
                }
            }
        }
        None
    }

    fn append_delta(&mut self, item_id: &ItemId, delta: &str) {
        self.streamed = true;
        let same_item = self.streaming_item.as_ref() == Some(item_id);
        let extend = same_item
            && self
                .entries
                .last()
                .is_some_and(|entry| entry.tone == Tone::Assistant);
        match self.entries.last_mut() {
            Some(entry) if extend => entry.text.push_str(delta),
            _ => {
                self.entries.push(Entry::new(Tone::Assistant, delta));
                self.streaming_item = Some(item_id.clone());
            }
        }
    }

    /// Maps one key press to what the loop must do. Keys are press-only; the loop filters releases.
    pub(crate) fn handle_key(&mut self, key: KeyEvent) -> Action {
        if self.approval.is_some() {
            return self.handle_approval_key(key);
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        match key.code {
            KeyCode::Char('c') if ctrl => return Action::Quit,
            KeyCode::Char('d') if ctrl => {
                if self.input.is_empty() {
                    return Action::Quit;
                }
                self.input.delete();
            }
            KeyCode::Char('l') if ctrl => self.scroll_back = 0,
            KeyCode::Char(c) if !ctrl && !alt => self.input.insert(c),
            KeyCode::Enter => return self.submit(),
            KeyCode::Backspace => self.input.backspace(),
            KeyCode::Delete => self.input.delete(),
            KeyCode::Left => self.input.move_left(),
            KeyCode::Right => self.input.move_right(),
            KeyCode::Home => self.input.home(),
            KeyCode::End => self.input.end(),
            KeyCode::Up => self.scroll_up(1),
            KeyCode::Down => self.scroll_down(1),
            KeyCode::PageUp => self.scroll_up(PAGE_ROWS),
            KeyCode::PageDown => self.scroll_down(PAGE_ROWS),
            KeyCode::Esc => self.input.clear(),
            _ => {}
        }
        Action::Nothing
    }

    fn handle_approval_key(&mut self, key: KeyEvent) -> Action {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            return Action::Quit;
        }
        let decision = match key.code {
            KeyCode::Char('a' | 'A') => ApprovalDecision::ApproveOnce,
            KeyCode::Char('s' | 'S') => ApprovalDecision::ApproveForSession,
            KeyCode::Char('d' | 'D' | 'n' | 'N') | KeyCode::Esc => {
                ApprovalDecision::Deny { reason: None }
            }
            _ => return Action::Nothing,
        };
        match self.approval.take() {
            Some(request) => Action::Decide {
                id: request.id,
                decision,
            },
            None => Action::Nothing,
        }
    }

    fn submit(&mut self) -> Action {
        if self.busy {
            return Action::Nothing;
        }
        let text = self.input.take();
        match parse_command(&text) {
            None => Action::Nothing,
            Some(ChatCommand::Exit) => Action::Quit,
            Some(ChatCommand::Prompt(prompt)) => {
                self.begin_turn(&prompt);
                Action::Submit(prompt)
            }
            Some(command) => Action::Run(command),
        }
    }

    fn scroll_up(&mut self, rows: usize) {
        self.scroll_back = self.scroll_back.saturating_add(rows);
    }

    fn scroll_down(&mut self, rows: usize) {
        self.scroll_back = self.scroll_back.saturating_sub(rows);
    }
}

fn event_thread(event: &HarnessEvent) -> Option<&ThreadId> {
    match event {
        HarnessEvent::ThreadCreated { thread_id, .. }
        | HarnessEvent::TurnStarted { thread_id, .. }
        | HarnessEvent::UserMessage { thread_id, .. }
        | HarnessEvent::UsageUpdated { thread_id, .. }
        | HarnessEvent::TextDelta { thread_id, .. }
        | HarnessEvent::ToolCallStarted { thread_id, .. }
        | HarnessEvent::ToolCallCompleted { thread_id, .. }
        | HarnessEvent::ApprovalRequested { thread_id, .. }
        | HarnessEvent::ApprovalResolved { thread_id, .. }
        | HarnessEvent::ContextCompacted { thread_id, .. }
        | HarnessEvent::SwarmProgress { thread_id, .. }
        | HarnessEvent::TurnCompleted { thread_id, .. }
        | HarnessEvent::TurnFailed { thread_id, .. } => Some(thread_id),
        _ => None,
    }
}

fn decision_label(decision: &ApprovalDecision) -> &'static str {
    match decision {
        ApprovalDecision::ApproveOnce => "approved once",
        ApprovalDecision::ApproveForSession => "approved for session",
        ApprovalDecision::Deny { .. } => "denied",
        _ => "resolved",
    }
}

#[cfg(test)]
mod tests;
