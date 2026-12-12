#![forbid(unsafe_code)]

use std::path::PathBuf;

use agent_desktop::{
    DesktopApp, DesktopConfig, LocalHarness, TauriState, commands, spawn_tauri_event_bridge,
};
use clap::Parser;
use tauri::Manager;
use tokio::sync::watch;
use tracing::info;
use tracing_subscriber::EnvFilter;

#[derive(Debug, Parser)]
#[command(
    name = "darkhorse-desktop",
    version,
    about = "DarkHorse Studio — Tauri v2 desktop client for agent-harness"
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

    let _local_harness = if config.spawn_harness {
        Some(LocalHarness::spawn(
            &config.harness_url,
            config.workspace.as_deref(),
        )?)
    } else {
        None
    };

    let bridge = DesktopApp::new(config.clone());
    let (shutdown_tx, shutdown_rx) = watch::channel(false);

    info!(url = %config.harness_url, "launching DarkHorse Studio Tauri v2 shell");
    let setup_bridge = bridge.clone();
    let result = tauri::Builder::default()
        .manage(TauriState { bridge })
        .invoke_handler(tauri::generate_handler![
            commands::get_snapshot,
            commands::get_health,
            commands::send_rpc,
            commands::get_config,
            commands::pick_folder,
            commands::open_external_url
        ])
        .setup(move |app| {
            let labels: Vec<String> = app.webview_windows().keys().cloned().collect();
            info!(windows = ?labels, "Tauri webview windows initialized");

            let main_win = match app.get_webview_window("main") {
                Some(win) => win,
                None => tauri::WebviewWindowBuilder::new(
                    app,
                    "main",
                    tauri::WebviewUrl::App("index.html".into()),
                )
                .title("DarkHorse Studio")
                .inner_size(1400.0, 900.0)
                .min_inner_size(960.0, 640.0)
                .center()
                .visible(true)
                .decorations(false)
                .build()?,
            };
            main_win.set_title("DarkHorse Studio")?;
            main_win.show()?;
            main_win.set_focus()?;
            info!(
                title = ?main_win.title(),
                visible = ?main_win.is_visible(),
                size = ?main_win.inner_size(),
                url = ?main_win.url(),
                "main window ready"
            );

            let app_handle = app.handle().clone();
            let bridge_for_ws = setup_bridge.clone();
            tauri::async_runtime::spawn(async move {
                bridge_for_ws.spawn_upstream_bridge(shutdown_rx);
                drop(spawn_tauri_event_bridge(setup_bridge, app_handle));
            });
            Ok(())
        })
        .run(tauri::generate_context!())
        .map_err(|err| anyhow::anyhow!("DarkHorse Studio failed: {err}"));

    let _ = shutdown_tx.send(true);
    result
}
