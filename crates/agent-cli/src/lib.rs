#![forbid(unsafe_code)]

pub mod cli;
pub mod commands;
pub mod config;

use std::io;

use anyhow::Result;

pub use cli::{
    AuthCommands, AuthLoginArgs, AuthModeArg, ChatArgs, Cli, Commands, ControlCommands,
    ControlPlanArgs, ControlRunArgs, McpAddArgs, McpCommands, MemoryCommands, ProjectCommands,
    ProjectCreateArgs, ProviderArg, ProviderFlags, RunArgs, ServeArgs, SessionCommands,
    SessionCreateArgs, SkillCommands, SkillScopeArg, SwarmCommands, SwarmRunArgs, ThreadCommands,
    ThreadsCommands,
};
pub use config::CliPaths;

pub async fn run_cli(cli: Cli) -> Result<()> {
    let paths = CliPaths::resolve(cli.config_dir)?;
    let mut stdout = io::stdout();

    match cli.command {
        Commands::Run(args) => {
            let _ = commands::execute_run(&args, &paths, &mut stdout).await?;
            Ok(())
        }
        Commands::Chat(args) => commands::execute_chat(&args, &paths).await,
        Commands::Serve(args) => commands::execute_serve(&args, &paths).await,
        Commands::Auth { command } => commands::execute_auth(&command, &paths, &mut stdout).await,
        Commands::Mcp { command } => commands::execute_mcp(&command, &paths, &mut stdout).await,
        Commands::Swarm { command } => commands::execute_swarm(&command, &paths, &mut stdout).await,
        Commands::Threads { command } => commands::execute_threads(&command, &paths, &mut stdout),
        Commands::Project { command } => commands::execute_project(&command, &paths, &mut stdout),
        Commands::Session { command } => commands::execute_session(&command, &paths, &mut stdout),
        Commands::Thread { command } => commands::execute_thread(&command, &paths, &mut stdout),
        Commands::Control { command } => {
            commands::execute_control(&command, &paths, &mut stdout).await
        }
        Commands::Memory { command } => {
            commands::execute_memory(&command, &paths, &mut stdout).await
        }
        Commands::Skill { command } => commands::execute_skill(&command, &paths, &mut stdout),
    }
}
