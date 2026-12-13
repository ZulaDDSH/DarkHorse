#![forbid(unsafe_code)]

use std::path::PathBuf;

use agent_desktop::{
    BrowserTabManager, DesktopApp, DesktopConfig, LocalHarness, TauriState, commands,
    spawn_tauri_event_bridge,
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
    #[arg(long, env = "DARKHORSE_HARNESS_URL")]
    harness_url: Option<String>,

    #[arg(long, env = "DARKHORSE_WORKSPACE")]
    workspace: Option<PathBuf>,

    #[arg(long, default_value_t = false)]
    spawn_harness: bool,
}

fn bounded_worker_threads() -> usize {
    std::thread::available_parallelism()
        .map_or(2, std::num::NonZeroUsize::get)
        .clamp(2, 4)
}

#[allow(clippy::too_many_lines)]
fn main() -> anyhow::Result<()> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(bounded_worker_threads())
        .enable_all()
        .build()?;
    tauri::async_runtime::set(runtime.handle().clone());

    let env_filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("agent_desktop=info,darkhorse_desktop=info"));
    tracing_subscriber::fmt().with_env_filter(env_filter).init();

    let cli = Cli::parse();
    let config = match cli.harness_url.clone() {
        Some(url) => DesktopConfig {
            remote_harness_url: Some(url.clone()),
            harness_url: url,
            workspace: cli.workspace.clone(),
            spawn_harness: cli.spawn_harness,
        },
        None => DesktopConfig {
            harness_url: agent_desktop::EMBEDDED_HARNESS_URL.to_owned(),
            workspace: cli.workspace.clone(),
            spawn_harness: false,
            remote_harness_url: None,
        },
    };

    let _local_harness = if config.spawn_harness && config.remote_harness_url.is_some() {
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
    let browser_manager = BrowserTabManager::with_default_storage();
    let setup_browser = browser_manager.clone();
    let result = tauri::Builder::default()
        .manage(TauriState {
            bridge,
            browser: browser_manager,
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_snapshot,
            commands::get_health,
            commands::send_rpc,
            commands::get_config,
            commands::pick_folder,
            commands::open_external_url,
            commands::thread_fork,
            commands::thread_set_model,
            commands::thread_rewind,
            commands::git_workspace_diffs,
            commands::git_accept_file,
            commands::git_revert_file,
            commands::browser_open_tab,
            commands::browser_close_tab,
            commands::browser_focus_tab,
            commands::browser_navigate_tab,
            commands::browser_reload_tab,
            commands::browser_dock_active_tab,
            commands::browser_set_muted,
            commands::browser_list_tabs,
            commands::memory_list,
            commands::memory_search,
            commands::memory_save,
            commands::memory_delete,
            commands::memory_pin,
            commands::plugin_registry_sync,
            commands::plugin_list_available,
            commands::plugin_list_installed,
            commands::plugin_install,
            commands::plugin_uninstall,
            commands::plugin_set_enabled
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
            let reaper_app = app_handle.clone();
            let reaper_browser = setup_browser.clone();
            tauri::async_runtime::spawn(async move {
                let mut ticker = tokio::time::interval(std::time::Duration::from_secs(60));
                ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                ticker.tick().await;
                loop {
                    ticker.tick().await;
                    let _ = agent_desktop::browser::suspend_idle_webviews(
                        &reaper_app,
                        &reaper_browser,
                        std::time::Duration::from_secs(
                            agent_desktop::browser::DEFAULT_IDLE_SUSPEND_SECS,
                        ),
                    )
                    .await;
                }
            });
            let bridge_for_ws = setup_bridge.clone();
            let embedded_config = config.clone();
            tauri::async_runtime::spawn(async move {
                if embedded_config.is_embedded() {
                    if let Err(err) =
                        bridge_for_ws.boot_embedded_harness(embedded_config.workspace.as_deref())
                    {
                        tracing::warn!(error = %err, "embedded harness boot failed");
                    }
                } else {
                    bridge_for_ws.spawn_upstream_bridge(shutdown_rx);
                }
                drop(spawn_tauri_event_bridge(setup_bridge, app_handle));
            });
            Ok(())
        })
        .run(tauri::generate_context!())
        .map_err(|err| anyhow::anyhow!("DarkHorse Studio failed: {err}"));

    let _ = shutdown_tx.send(true);
    result
}
