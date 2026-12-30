#[cfg(unix)]
use std::io::IsTerminal;

#[cfg(unix)]
use tokio::signal::unix::{Signal, SignalKind, signal};
#[cfg(windows)]
use tokio::signal::windows::{ctrl_break, ctrl_c, ctrl_close};

/// Kills the running command and MCP trees, then exits with `128 + signal`.
#[cfg(unix)]
pub async fn exit_on_termination_signal() {
    let (Ok(mut interrupt), Ok(mut terminate)) = (
        signal(SignalKind::interrupt()),
        signal(SignalKind::terminate()),
    ) else {
        tracing::warn!("cannot listen for termination signals");
        return;
    };
    // Hooking SIGHUP would override `nohup`, so only do it for a terminal.
    let hangup = if std::io::stdin().is_terminal() {
        signal(SignalKind::hangup()).ok()
    } else {
        None
    };
    let code = tokio::select! {
        _ = interrupt.recv() => 130,
        _ = terminate.recv() => 143,
        () = received(hangup) => 129,
    };
    crate::commands::chat::restore_terminal_if_active();
    agent_tools::kill_tracked_process_trees();
    std::process::exit(code);
}

/// Children have their own hidden consoles and never see this console's events.
#[cfg(windows)]
pub async fn exit_on_termination_signal() {
    let (Ok(mut interrupt), Ok(mut brk), Ok(mut close)) = (ctrl_c(), ctrl_break(), ctrl_close())
    else {
        tracing::warn!("cannot listen for console events");
        return;
    };
    let code = tokio::select! {
        _ = interrupt.recv() => 130,
        _ = brk.recv() => 131,
        _ = close.recv() => 129,
    };
    crate::commands::chat::restore_terminal_if_active();
    agent_tools::kill_tracked_process_trees();
    std::process::exit(code);
}

#[cfg(unix)]
async fn received(listener: Option<Signal>) {
    match listener {
        Some(mut listener) => {
            listener.recv().await;
        }
        None => std::future::pending().await,
    }
}
