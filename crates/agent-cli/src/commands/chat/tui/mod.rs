mod input;
mod render;
mod state;
mod transcript;

use std::io::{self, Stdout};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use agent_protocol::{ApprovalDecision, ApprovalId};
use anyhow::Result;
use crossterm::cursor::Show;
use crossterm::event::{self, DisableBracketedPaste, EnableBracketedPaste, Event, KeyEventKind};
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::mpsc;
use tokio::task::{JoinError, JoinHandle};

use self::state::{Action, ChatState};
use super::command::ChatCommand;
use super::session::ChatSession;

type Screen = Terminal<CrosstermBackend<Stdout>>;
type TurnHandle = JoinHandle<Result<String>>;

/// True while the alternate screen and raw mode are on; cleared by whichever path restores them.
static ACTIVE: AtomicBool = AtomicBool::new(false);

/// Puts the terminal back as it was. Safe to call when the full-screen chat never started.
pub(crate) fn restore_terminal_if_active() {
    if ACTIVE.swap(false, Ordering::SeqCst) {
        let mut out = io::stdout();
        let _ = disable_raw_mode();
        let _ = crossterm::execute!(out, DisableBracketedPaste, LeaveAlternateScreen, Show);
    }
}

fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore_terminal_if_active();
        previous(info);
    }));
}

/// Owns the terminal for one chat session; dropping it restores the screen.
struct TerminalGuard {
    screen: Screen,
}

impl TerminalGuard {
    fn enter() -> Result<Self> {
        enable_raw_mode()?;
        ACTIVE.store(true, Ordering::SeqCst);
        install_panic_hook();
        let mut out = io::stdout();
        let setup = crossterm::execute!(out, EnterAlternateScreen, EnableBracketedPaste);
        let screen = setup.and_then(|()| Terminal::new(CrosstermBackend::new(out)));
        match screen {
            Ok(screen) => Ok(Self { screen }),
            Err(err) => {
                restore_terminal_if_active();
                Err(err.into())
            }
        }
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        restore_terminal_if_active();
    }
}

/// Runs the full-screen chat until the user quits. The terminal is restored on every exit path.
pub(crate) async fn run(session: &mut ChatSession, auto_approve: bool) -> Result<()> {
    let mut guard = TerminalGuard::enter()?;
    let result = event_loop(&mut guard.screen, session, auto_approve).await;
    drop(guard);
    result
}

async fn event_loop(
    screen: &mut Screen,
    session: &mut ChatSession,
    auto_approve: bool,
) -> Result<()> {
    let (keys_tx, mut keys) = mpsc::unbounded_channel::<Event>();
    spawn_key_reader(keys_tx);
    let mut feed = session.runtime().subscribe();
    let mut state = ChatState::new(session.thread_id().clone(), session.model_label());
    state.push_notice("Type a message and press Enter. /help lists the commands.");
    let mut turn: Option<TurnHandle> = None;
    loop {
        screen.draw(|frame| render::draw(frame, &state))?;
        tokio::select! {
            maybe_event = keys.recv() => {
                let Some(event) = maybe_event else { break };
                let action = match event {
                    Event::Key(key) if key.kind == KeyEventKind::Press => state.handle_key(key),
                    Event::Paste(text) => {
                        state.paste(&text);
                        Action::Nothing
                    }
                    _ => Action::Nothing,
                };
                if !apply_action(action, session, &mut state, &mut turn) {
                    break;
                }
            }
            received = feed.recv() => match received {
                Ok(event) => {
                    if let Some(id) = state.apply_event(&event, auto_approve) {
                        approve_for_session(session, &id);
                    }
                }
                Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => break,
            },
            joined = join_turn(&mut turn), if turn.is_some() => {
                turn = None;
                state.finish_turn(flatten_turn(joined));
            }
        }
    }
    if turn.is_some() {
        agent_tools::kill_tracked_process_trees();
    }
    Ok(())
}

/// Returns false when the loop should stop.
fn apply_action(
    action: Action,
    session: &mut ChatSession,
    state: &mut ChatState,
    turn: &mut Option<TurnHandle>,
) -> bool {
    match action {
        Action::Nothing => true,
        Action::Quit => false,
        Action::Submit(prompt) => {
            *turn = Some(session.spawn_turn(prompt));
            true
        }
        Action::Run(command) => {
            let resume = matches!(&command, ChatCommand::Resume(_));
            let lines = session.execute_command(&command);
            let failed = lines.iter().any(|line| line.starts_with("error: "));
            if resume && !failed {
                state.switch_thread(session.thread_id().clone());
            }
            for line in lines {
                state.push_output(line);
            }
            true
        }
        Action::Decide { id, decision } => {
            if !session.runtime().approvals().resolve(&id, decision) {
                state.push_notice("that approval was already closed");
            }
            true
        }
    }
}

fn approve_for_session(session: &ChatSession, id: &ApprovalId) {
    let _resolved = session
        .runtime()
        .approvals()
        .resolve(id, ApprovalDecision::ApproveForSession);
}

async fn join_turn(turn: &mut Option<TurnHandle>) -> Result<Result<String>, JoinError> {
    match turn {
        Some(handle) => handle.await,
        None => std::future::pending().await,
    }
}

fn flatten_turn(joined: Result<Result<String>, JoinError>) -> Result<String, String> {
    match joined {
        Ok(Ok(reply)) => Ok(reply),
        Ok(Err(err)) => Err(format!("{err:#}")),
        Err(err) => Err(format!("turn task failed: {err}")),
    }
}

/// Reads terminal events on a plain thread so blocking reads never stall the async loop.
fn spawn_key_reader(sender: mpsc::UnboundedSender<Event>) {
    thread::spawn(move || {
        loop {
            if sender.is_closed() {
                break;
            }
            let Ok(ready) = event::poll(Duration::from_millis(100)) else {
                break;
            };
            if !ready {
                continue;
            }
            let Ok(event) = event::read() else {
                break;
            };
            if sender.send(event).is_err() {
                break;
            }
        }
    });
}
