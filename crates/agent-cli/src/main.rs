#![forbid(unsafe_code)]

use std::io;

use agent_cli::{Cli, run_cli};
use anyhow::Result;
use clap::Parser;
use tracing_subscriber::EnvFilter;

fn bounded_worker_threads() -> usize {
    std::thread::available_parallelism()
        .map_or(2, std::num::NonZeroUsize::get)
        .clamp(2, 4)
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .with_writer(io::stderr)
        .init();

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(bounded_worker_threads())
        .enable_all()
        .build()?;

    let cli = Cli::parse();
    runtime.block_on(run_cli(cli))
}
