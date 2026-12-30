#![forbid(unsafe_code)]

pub mod cli;
pub mod commands;
pub mod config;
#[cfg(any(unix, windows))]
mod shutdown;

use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use anyhow::{Result, bail};

/// Sends human-facing subcommand output to stderr when stdout is reserved for structured output.
enum HumanOutput {
    Stdout(io::Stdout),
    Stderr(io::Stderr),
}

impl Write for HumanOutput {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Self::Stdout(out) => out.write(buf),
            Self::Stderr(out) => out.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Stdout(out) => out.flush(),
            Self::Stderr(out) => out.flush(),
        }
    }
}

pub use cli::{
    ApprovalModeArg, AuthCommands, AuthLoginArgs, AuthModeArg, ChatArgs, Cli, Commands,
    ControlCommands, ControlPlanArgs, ControlRunArgs, McpAddArgs, McpCommands, MemoryCommands,
    OutputFormatArg, ProfileCommands, ProjectCommands, ProjectCreateArgs, ProviderArg,
    ProviderFlags, RunArgs, ScheduleCommands, ScheduleTargetArg, ServeArgs, SessionCommands,
    SessionCreateArgs, SetupArgs, SkillCommands, SkillScopeArg, SparkyCommands, SparkyPriorityArg,
    SparkySayArgs, SwarmCommands, SwarmRunArgs, ThreadCommands, ThreadsCommands,
};
pub use commands::{
    EXIT_APPROVAL_REQUIRED, EXIT_QUOTA_EXCEEDED, EXIT_RUNTIME_ERROR, EXIT_SUCCESS,
    HeadlessJsonResult, HeadlessOptions, HeadlessUsage,
};
pub use config::CliPaths;
#[cfg(any(unix, windows))]
pub use shutdown::exit_on_termination_signal;

pub async fn run_cli(cli: Cli) -> Result<()> {
    let code = Box::pin(run_cli_with_exit_code(cli)).await?;
    if code != EXIT_SUCCESS {
        bail!("command exited with status code {code}");
    }
    Ok(())
}

pub async fn run_cli_with_exit_code(cli: Cli) -> Result<i32> {
    let format = cli.output_format;
    let structured = matches!(format, OutputFormatArg::Json | OutputFormatArg::StreamJson);
    // `serve --stdio` owns stdout for JSON-RPC, so it never receives an error object.
    let stdio_serve = matches!(&cli.command, Some(Commands::Serve(args)) if args.stdio);
    match Box::pin(dispatch_cli(cli)).await {
        Ok(code) => Ok(code),
        Err(err) if structured && !stdio_serve => {
            commands::error_report::write_structured_error(
                &mut io::stdout(),
                &err,
                EXIT_RUNTIME_ERROR,
                format,
            )?;
            Ok(EXIT_RUNTIME_ERROR)
        }
        Err(err) => Err(err),
    }
}

async fn dispatch_cli(cli: Cli) -> Result<i32> {
    let structured = matches!(
        cli.output_format,
        OutputFormatArg::Json | OutputFormatArg::StreamJson
    );
    let paths = CliPaths::resolve(cli.config_dir)?;
    if let Some(prompt) = cli.prompt {
        let opts = HeadlessOptions {
            prompt,
            project: cli.project.unwrap_or_else(|| PathBuf::from(".")),
            profile: cli.profile,
            provider: cli.provider,
            model: cli.model,
            output_format: cli.output_format,
            max_turns: cli.max_turns,
            approval_mode: cli.approval_mode,
        };
        let out = Arc::new(Mutex::new(io::stdout()));
        return commands::execute_headless(&opts, &paths, out).await;
    }

    let Some(command) = cli.command else {
        bail!("provide a subcommand or `-p <prompt>` for headless execution");
    };
    let mut stdout = if structured {
        HumanOutput::Stderr(io::stderr())
    } else {
        HumanOutput::Stdout(io::stdout())
    };

    match command {
        Commands::Run(args) => {
            let _ =
                commands::execute_run(&args, &paths, cli.profile.as_deref(), &mut stdout).await?;
        }
        Commands::Chat(args) => {
            commands::execute_chat(&args, &paths, cli.profile.as_deref()).await?;
        }
        Commands::Serve(args) => {
            commands::execute_serve(&args, &paths, cli.profile.as_deref()).await?;
        }
        Commands::Auth { command } => commands::execute_auth(&command, &paths, &mut stdout).await?,
        Commands::Mcp { command } => commands::execute_mcp(&command, &paths, &mut stdout).await?,
        Commands::Swarm { command } => {
            commands::execute_swarm(&command, &paths, &mut stdout).await?;
        }
        Commands::Threads { command } => commands::execute_threads(&command, &paths, &mut stdout)?,
        Commands::Project { command } => commands::execute_project(&command, &paths, &mut stdout)?,
        Commands::Session { command } => commands::execute_session(&command, &paths, &mut stdout)?,
        Commands::Thread { command } => commands::execute_thread(&command, &paths, &mut stdout)?,
        Commands::Control { command } => {
            commands::execute_control(&command, &paths, &mut stdout).await?;
        }
        Commands::Memory { command } => {
            commands::execute_memory(&command, &paths, &mut stdout).await?;
        }
        Commands::Profile { command } => commands::execute_profile(&command, &paths, &mut stdout)?,
        Commands::Setup(args) => commands::execute_setup(&args, &paths, &mut stdout).await?,
        Commands::Schedule { command } => {
            commands::execute_schedule(&command, cli.profile.as_deref(), &paths, &mut stdout)
                .await?;
        }
        Commands::Skill { command } => commands::execute_skill(&command, &paths, &mut stdout)?,
        Commands::Sparky { command } => {
            commands::execute_sparky(&command, &paths, &mut stdout).await?;
        }
    }
    Ok(EXIT_SUCCESS)
}
