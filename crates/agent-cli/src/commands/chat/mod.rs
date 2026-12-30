mod command;
mod line;
mod session;
mod tui;

use std::io::{self, IsTerminal};

use anyhow::Result;

use crate::cli::ChatArgs;
use crate::commands::runtime::{RuntimeProfileOptions, build_runtime_for_profile};
use crate::config::CliPaths;

use session::ChatSession;

pub(crate) use tui::restore_terminal_if_active;

pub async fn execute_chat(args: &ChatArgs, paths: &CliPaths, profile: Option<&str>) -> Result<()> {
    let runtime = build_runtime_for_profile(
        &args.common,
        paths,
        64,
        RuntimeProfileOptions {
            profile,
            max_tool_steps: None,
        },
    )
    .await?;
    let mut session =
        ChatSession::open(runtime, args.thread.as_deref(), args.common.model.clone())?;
    if full_screen_wanted(args) {
        tui::run(&mut session, args.auto_approve).await
    } else {
        line::run(&mut session, args.auto_approve).await
    }
}

fn full_screen_wanted(args: &ChatArgs) -> bool {
    !args.no_tui && io::stdin().is_terminal() && io::stdout().is_terminal()
}
