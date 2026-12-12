#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::sync::Arc;

use agent_desktop::{DarkHorseApp, DesktopApp, DesktopConfig, LocalHarness, SnapshotCache};
use anyhow::Context;
use clap::Parser;
use tokio::sync::watch;
use tracing::info;
use tracing_subscriber::EnvFilter;

#[derive(Debug, Parser)]
#[command(
    name = "darkhorse-desktop",
    version,
    about = "DarkHorse Studio — native Rust desktop client for agent-harness"
)]
struct Cli {
    #[arg(
        long,
        default_value = "ws://127.0.0.1:7878/ws",
        env = "DARKHORSE_HARNESS_URL"
    )]
    harness_url: String,

    #[arg(long, env = "DARKHORSE_WORKSPACE")]
    workspace: Option<PathBuf>,

    #[arg(long, default_value_t = false)]
    spawn_harness: bool,
}

fn main() -> anyhow::Result<()> {
    let env_filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("agent_desktop=info,darkhorse_desktop=info"));
    tracing_subscriber::fmt().with_env_filter(env_filter).init();

    let cli = Cli::parse();
    let config = DesktopConfig {
        harness_url: cli.harness_url,
        workspace: cli.workspace,
        spawn_harness: cli.spawn_harness,
    };

    let runtime = Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .context("failed to start the DarkHorse async runtime")?,
    );

    let bridge = DesktopApp::new(config.clone());
    let initial_snapshot = runtime.block_on(bridge.snapshot());

    let _local_harness = if config.spawn_harness {
        Some(LocalHarness::spawn(
            &config.harness_url,
            config.workspace.as_deref(),
        )?)
    } else {
        None
    };

    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    {
        let _guard = runtime.enter();
        bridge.spawn_upstream_bridge(shutdown_rx);
    }

    info!(url = %config.harness_url, "opening DarkHorse desktop window");
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("DarkHorse")
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([960.0, 640.0]),
        ..eframe::NativeOptions::default()
    };

    let cache = SnapshotCache::new(initial_snapshot);
    let handle = runtime.handle().clone();
    eframe::run_native(
        "DarkHorse",
        options,
        Box::new(move |cc| {
            Ok(Box::new(DarkHorseApp::new(
                cc,
                bridge,
                handle,
                cache,
                shutdown_tx,
            )))
        }),
    )
    .map_err(|err| anyhow::anyhow!("DarkHorse window failed: {err}"))?;

    Ok(())
}
