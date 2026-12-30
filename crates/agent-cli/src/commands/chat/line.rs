use std::io::{self, Write};
use std::sync::Arc;

use anyhow::Result;

use super::command::{ChatCommand, parse_command};
use super::session::ChatSession;
use crate::commands::runtime::spawn_event_listener;

/// The stdin line loop, used for pipes and when `--no-tui` is set.
pub(crate) async fn run(session: &mut ChatSession, auto_approve: bool) -> Result<()> {
    let mut stdout = io::stdout();
    writeln!(
        stdout,
        "DarkHorse chat (thread: {}). Commands: /threads, /resume <id>, /status, /help, /exit",
        session.thread_id()
    )?;

    loop {
        write!(stdout, "\ndarkhorse> ")?;
        stdout.flush()?;

        let Some(line) = read_line().await? else {
            break;
        };
        let Some(command) = parse_command(&line) else {
            continue;
        };
        match command {
            ChatCommand::Exit => break,
            ChatCommand::Prompt(prompt) => {
                let listener = spawn_event_listener(
                    session.runtime().subscribe(),
                    Arc::clone(session.runtime().approvals()),
                    auto_approve,
                );
                let result = session.run_turn(prompt).await;
                for event_line in listener.await.unwrap_or_default() {
                    writeln!(stdout, "{event_line}")?;
                }
                match result {
                    Ok(reply) => writeln!(stdout, "{reply}")?,
                    Err(err) => writeln!(stdout, "error: {err}")?,
                }
            }
            other => {
                for output in session.execute_command(&other) {
                    writeln!(stdout, "{output}")?;
                }
            }
        }
    }
    Ok(())
}

/// Reads one line from stdin, or `None` at end of input.
async fn read_line() -> Result<Option<String>> {
    let line = tokio::task::spawn_blocking(|| {
        let mut buf = String::new();
        let bytes = io::stdin().read_line(&mut buf)?;
        Ok::<Option<String>, io::Error>((bytes > 0).then_some(buf))
    })
    .await??;
    Ok(line)
}
