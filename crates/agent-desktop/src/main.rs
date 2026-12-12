#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::process::Command;

use agent_desktop::{DesktopConfig, serve_with_shutdown};
use anyhow::Context;
use clap::Parser;
use tokio::sync::watch;
use tracing::{info, warn};
use tracing_subscriber::EnvFilter;

#[derive(Debug, Parser)]
#[command(
    name = "darkhorse-desktop",
    version,
    about = "DarkHorse Desktop Studio — dark-mode Swarm Board & agent-harness web shell"
)]
struct Cli {
    #[arg(long, default_value = "127.0.0.1", env = "DARKHORSE_DESKTOP_HOST")]
    host: String,

    #[arg(long, default_value_t = 7879, env = "DARKHORSE_DESKTOP_PORT")]
    port: u16,

    #[arg(
        long,
        default_value = "ws://127.0.0.1:7878/ws",
        env = "DARKHORSE_HARNESS_URL"
    )]
    harness_url: String,

    #[arg(long, default_value_t = false)]
    open: bool,

    #[arg(long, env = "DARKHORSE_WORKSPACE")]
    workspace: Option<PathBuf>,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let env_filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("agent_desktop=info,darkhorse_desktop=info"));
    tracing_subscriber::fmt().with_env_filter(env_filter).init();

    let cli = Cli::parse();
    let studio_url = format!("http://{}:{}", cli.host, cli.port);

    if cli.open
        && let Err(err) = open_in_browser(&studio_url)
    {
        warn!(url = %studio_url, error = %err, "failed to launch default browser");
    }

    let config = DesktopConfig {
        host: cli.host,
        port: cli.port,
        harness_url: cli.harness_url,
        workspace: cli.workspace,
        open_browser: cli.open,
    };

    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            info!("received shutdown signal");
            let _ = shutdown_tx.send(true);
        }
    });

    info!(url = %studio_url, "starting darkhorse-desktop");
    serve_with_shutdown(config, shutdown_rx)
        .await
        .context("darkhorse-desktop server exited with error")?;
    Ok(())
}

fn open_in_browser(url: &str) -> std::io::Result<()> {
    #[cfg(target_os = "windows")]
    {
        Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn()
            .map(|_| ())
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open").arg(url).spawn().map(|_| ())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Command::new("xdg-open").arg(url).spawn().map(|_| ())
    }
}
