use std::io::IsTerminal;

use tokio::signal::unix::{Signal, SignalKind, signal};

/// Kills the running command and MCP trees, then exits with `128 + signal`.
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
    agent_tools::kill_tracked_process_trees();
    std::process::exit(code);
}

async fn received(listener: Option<Signal>) {
    match listener {
        Some(mut listener) => {
            listener.recv().await;
        }
        None => std::future::pending().await,
    }
}
