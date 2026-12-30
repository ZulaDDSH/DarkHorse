#![forbid(unsafe_code)]

use std::io;
use std::process::ExitCode;
use std::time::Duration;

use agent_cli::{Cli, run_cli_with_exit_code};
use clap::Parser;
use tracing_subscriber::EnvFilter;

fn bounded_worker_threads() -> usize {
    std::thread::available_parallelism()
        .map_or(2, std::num::NonZeroUsize::get)
        .clamp(2, 4)
}

fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .with_writer(io::stderr)
        .init();

    let Ok(runtime) = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(bounded_worker_threads())
        .enable_all()
        .build()
    else {
        eprintln!("failed to build tokio runtime");
        return ExitCode::from(1);
    };

    let cli = Cli::parse();
    #[cfg(any(unix, windows))]
    runtime.spawn(agent_cli::exit_on_termination_signal());
    let result = runtime.block_on(run_cli_with_exit_code(cli));
    // Bounded: a Windows pipe read held open by a background grandchild never returns.
    runtime.shutdown_timeout(Duration::from_secs(5));
    match result {
        Ok(code) => ExitCode::from(u8::try_from(code).unwrap_or(1)),
        Err(err) => {
            eprintln!("error: {err:#}");
            ExitCode::from(1)
        }
    }
}
