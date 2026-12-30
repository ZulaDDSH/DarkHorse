use agent_protocol::{
    ApprovalDecision, ApprovalId, ApprovalKind, ApprovalRequest, HarnessEvent, ItemId, ThreadId,
    TurnId,
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::{Action, ChatState};
use crate::commands::chat::command::ChatCommand;
use crate::commands::chat::tui::transcript::Tone;

fn state() -> ChatState {
    ChatState::new(ThreadId::new("t1"), "model-x".to_owned())
}

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn ctrl(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
}

fn type_text(state: &mut ChatState, text: &str) {
    for c in text.chars() {
        state.handle_key(key(KeyCode::Char(c)));
    }
}

fn input_text(state: &ChatState) -> String {
    state.input().visible(200).0
}

fn delta(thread: &str, item: &str, text: &str) -> HarnessEvent {
    HarnessEvent::TextDelta {
        thread_id: ThreadId::new(thread),
        turn_id: TurnId::new_v4(),
        item_id: ItemId::new(item),
        delta: text.to_owned(),
    }
}

fn approval_event(id: &str) -> HarnessEvent {
    approval_event_for("t1", id)
}

fn approval_event_for(thread: &str, id: &str) -> HarnessEvent {
    HarnessEvent::ApprovalRequested {
        thread_id: ThreadId::new(thread),
        turn_id: TurnId::new_v4(),
        request: ApprovalRequest {
            id: ApprovalId::new(id),
            kind: ApprovalKind::ShellCommand,
            summary: "run ls".to_owned(),
            details: serde_json::Value::Null,
            created_at: chrono::Utc::now(),
        },
    }
}

#[test]
fn enter_submits_a_prompt_and_starts_a_turn() {
    let mut state = state();
    type_text(&mut state, "hi");
    let action = state.handle_key(key(KeyCode::Enter));
    assert!(matches!(action, Action::Submit(prompt) if prompt == "hi"));
    assert_eq!(state.entries().len(), 1);
    assert_eq!(state.entries()[0].tone, Tone::User);
    assert_eq!(input_text(&state), "");
    assert_eq!(state.status_text(), "working");
}

#[test]
fn enter_while_busy_keeps_the_input() {
    let mut state = state();
    type_text(&mut state, "first");
    state.handle_key(key(KeyCode::Enter));
    type_text(&mut state, "next");
    assert!(matches!(
        state.handle_key(key(KeyCode::Enter)),
        Action::Nothing
    ));
    assert_eq!(input_text(&state), "next");
}

#[test]
fn blank_enter_does_nothing() {
    let mut state = state();
    assert!(matches!(
        state.handle_key(key(KeyCode::Enter)),
        Action::Nothing
    ));
    assert_eq!(state.entries().len(), 0);
}

#[test]
fn slash_commands_map_to_actions() {
    let mut state = state();
    type_text(&mut state, "/threads");
    assert!(matches!(
        state.handle_key(key(KeyCode::Enter)),
        Action::Run(ChatCommand::Threads)
    ));
    type_text(&mut state, "/exit");
    assert!(matches!(
        state.handle_key(key(KeyCode::Enter)),
        Action::Quit
    ));
}

#[test]
fn ctrl_c_quits_and_ctrl_d_quits_only_when_empty() {
    let mut state = state();
    assert!(matches!(state.handle_key(ctrl('d')), Action::Quit));
    type_text(&mut state, "ab");
    state.handle_key(key(KeyCode::Home));
    assert!(matches!(state.handle_key(ctrl('d')), Action::Nothing));
    assert_eq!(input_text(&state), "b");
    assert!(matches!(state.handle_key(ctrl('c')), Action::Quit));
}

#[test]
fn editing_keys_move_and_delete() {
    let mut state = state();
    type_text(&mut state, "ac");
    state.handle_key(key(KeyCode::Left));
    type_text(&mut state, "b");
    assert_eq!(input_text(&state), "abc");
    state.handle_key(key(KeyCode::Backspace));
    assert_eq!(input_text(&state), "ac");
    state.handle_key(key(KeyCode::Esc));
    assert_eq!(input_text(&state), "");
}

#[test]
fn paste_turns_control_characters_into_spaces() {
    let mut state = state();
    state.paste("a\nb");
    assert_eq!(input_text(&state), "a b");
}

#[test]
fn streamed_text_becomes_one_assistant_entry() {
    let mut state = state();
    state.begin_turn("hi");
    assert!(
        state
            .apply_event(&delta("t1", "i1", "Hel"), false)
            .is_none()
    );
    state.apply_event(&delta("t1", "i1", "lo"), false);
    state.finish_turn(Ok("Hello".to_owned()));
    assert_eq!(state.entries().len(), 2);
    assert_eq!(state.entries()[1].tone, Tone::Assistant);
    assert_eq!(state.entries()[1].text, "Hello");
    assert!(!state.busy);
    assert_eq!(state.status_text(), "ready");
}

#[test]
fn reply_without_streaming_is_shown_once() {
    let mut state = state();
    state.begin_turn("hi");
    state.finish_turn(Ok("hey".to_owned()));
    assert_eq!(state.entries().len(), 2);
    assert_eq!(state.entries()[1].text, "hey");
}

#[test]
fn failed_turn_shows_an_error_entry() {
    let mut state = state();
    state.begin_turn("hi");
    state.finish_turn(Err("boom".to_owned()));
    assert_eq!(state.entries()[1].tone, Tone::Error);
    assert_eq!(state.entries()[1].text, "boom");
    assert_eq!(state.status_text(), "ready");
}

#[test]
fn events_for_other_threads_are_ignored() {
    let mut state = state();
    state.apply_event(&delta("other", "i1", "x"), false);
    assert_eq!(state.entries().len(), 0);
}

#[test]
fn output_with_error_prefix_becomes_an_error_entry() {
    let mut state = state();
    state.push_output("error: boom".to_owned());
    state.push_output("Resumed thread t2".to_owned());
    assert_eq!(state.entries()[0].tone, Tone::Error);
    assert_eq!(state.entries()[0].text, "boom");
    assert_eq!(state.entries()[1].tone, Tone::Notice);
}

#[test]
fn approval_waits_for_a_key_then_decides() {
    let mut state = state();
    assert!(state.apply_event(&approval_event("a1"), false).is_none());
    assert!(state.approval().is_some());
    assert_eq!(state.status_text(), "approval needed");
    assert!(matches!(
        state.handle_key(key(KeyCode::Char('x'))),
        Action::Nothing
    ));
    assert!(state.approval().is_some());
    let action = state.handle_key(key(KeyCode::Char('a')));
    assert!(matches!(
        action,
        Action::Decide { id, decision: ApprovalDecision::ApproveOnce }
            if id == ApprovalId::new("a1")
    ));
    assert!(state.approval().is_none());
}

#[test]
fn deny_keys_send_a_denial() {
    let mut state = state();
    state.apply_event(&approval_event("a1"), false);
    let action = state.handle_key(key(KeyCode::Char('d')));
    assert!(matches!(
        action,
        Action::Decide {
            decision: ApprovalDecision::Deny { .. },
            ..
        }
    ));
}

#[test]
fn session_approval_key_is_distinct() {
    let mut state = state();
    state.apply_event(&approval_event("a1"), false);
    let action = state.handle_key(key(KeyCode::Char('s')));
    assert!(matches!(
        action,
        Action::Decide {
            decision: ApprovalDecision::ApproveForSession,
            ..
        }
    ));
}

#[test]
fn auto_approve_returns_the_id_without_waiting() {
    let mut state = state();
    let id = state.apply_event(&approval_event("a2"), true);
    assert_eq!(id.map(|id| id.to_string()), Some("a2".to_owned()));
    assert!(state.approval().is_none());
}

#[test]
fn resolved_event_clears_the_pending_approval() {
    let mut state = state();
    state.apply_event(&approval_event("a1"), false);
    state.apply_event(
        &HarnessEvent::ApprovalResolved {
            thread_id: ThreadId::new("t1"),
            turn_id: TurnId::new_v4(),
            approval_id: ApprovalId::new("a1"),
            decision: ApprovalDecision::ApproveOnce,
        },
        false,
    );
    assert!(state.approval().is_none());
}

#[test]
fn scroll_keys_move_back_through_history() {
    let mut state = state();
    state.handle_key(key(KeyCode::PageUp));
    assert_eq!(state.scroll_back(), 10);
    state.handle_key(key(KeyCode::Up));
    assert_eq!(state.scroll_back(), 11);
    state.handle_key(key(KeyCode::PageDown));
    assert_eq!(state.scroll_back(), 1);
    state.handle_key(key(KeyCode::PageDown));
    assert_eq!(state.scroll_back(), 0);
    state.handle_key(key(KeyCode::PageUp));
    state.handle_key(ctrl('l'));
    assert_eq!(state.scroll_back(), 0);
}

#[test]
fn keys_during_approval_do_not_edit_the_input() {
    let mut state = state();
    state.apply_event(&approval_event("a1"), false);
    state.handle_key(key(KeyCode::Char('z')));
    assert_eq!(input_text(&state), "");
}

#[test]
fn approvals_for_other_threads_are_ignored() {
    let mut state = state();
    assert!(
        state
            .apply_event(&approval_event_for("other", "a1"), false)
            .is_none()
    );
    assert!(state.approval().is_none());
    assert_eq!(state.entries().len(), 0);
}

#[test]
fn paste_during_approval_does_not_edit_the_input() {
    let mut state = state();
    state.apply_event(&approval_event("a1"), false);
    state.paste("pasted");
    assert_eq!(input_text(&state), "");
    assert!(state.approval().is_some());
}

#[test]
fn switching_threads_clears_the_transcript_and_pending_approval() {
    let mut state = state();
    state.begin_turn("hi");
    state.finish_turn(Ok("hello".to_owned()));
    state.apply_event(&approval_event("a1"), false);
    state.switch_thread(ThreadId::new("t2"));
    assert_eq!(*state.thread_id(), ThreadId::new("t2"));
    assert_eq!(state.entries().len(), 0);
    assert!(state.approval().is_none());
    assert_eq!(state.status_text(), "ready");
}
