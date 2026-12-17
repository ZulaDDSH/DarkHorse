#![forbid(unsafe_code)]
#![cfg_attr(windows, windows_subsystem = "windows")]

use std::path::PathBuf;

use agent_desktop::{
    AntigravityWatcher, AppLogLayer, AppLogStore, BrowserTabManager, DesktopApp, DesktopConfig,
    LocalHarness, MobileRelayManager, SparkyVoiceManager, TauriState, TerminalManager,
    UpdaterManager, commands, spawn_tauri_event_bridge,
};
use clap::Parser;
use tauri::{Emitter as _, Manager};
use tokio::sync::watch;
use tracing::info;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

const _FRONTEND_STAMP: &str = env!("DARKHORSE_FRONTEND_STAMP");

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

    let env_filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| {
        EnvFilter::new(
            "agent_desktop=info,darkhorse_desktop=info,agent_harness=info,agent_core=warn",
        )
    });
    let log_store = AppLogStore::new();
    tracing_subscriber::registry()
        .with(env_filter)
        .with(tracing_subscriber::fmt::layer())
        .with(AppLogLayer::new(log_store.clone()))
        .init();

    let cli = Cli::parse();
    let mut config = match cli.harness_url.clone() {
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
        let harness = LocalHarness::spawn(&config.harness_url, config.workspace.as_deref())?;
        config.harness_url = LocalHarness::with_token(&config.harness_url, harness.token());
        Some(harness)
    } else {
        None
    };

    let bridge = DesktopApp::new(config.clone());
    let (shutdown_tx, shutdown_rx) = watch::channel(false);

    info!(url = %config.display_harness_url(), "launching DarkHorse Studio Tauri v2 shell");
    let setup_bridge = bridge.clone();
    let browser_manager = BrowserTabManager::with_default_storage();
    let setup_browser = browser_manager.clone();
    let terminal_manager = TerminalManager::new();
    let updater_manager = UpdaterManager::new();
    let voice_manager = SparkyVoiceManager::new();
    let setup_voice = voice_manager.clone();
    let cleanup_voice = voice_manager.clone();
    let antigravity_watcher = AntigravityWatcher::new();
    let setup_antigravity = antigravity_watcher.clone();
    let mobile_relay = MobileRelayManager::new();
    let setup_mobile_relay = mobile_relay.clone();
    let reaper_terminal = terminal_manager.clone();
    let cleanup_terminal = terminal_manager.clone();
    let exit_shutdown_tx = shutdown_tx.clone();
    let result = tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(TauriState {
            bridge,
            browser: browser_manager,
            logs: log_store,
            terminal: terminal_manager,
            updater: updater_manager,
            voice: voice_manager,
            antigravity: antigravity_watcher,
            mobile_relay,
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_snapshot,
            commands::get_health,
            commands::send_rpc,
            commands::get_config,
            commands::pick_folder,
            commands::open_external_url,
            commands::get_app_logs,
            commands::clear_app_logs,
            commands::upload_logs_github_issue,
            commands::thread_fork,
            commands::thread_set_model,
            commands::thread_rewind,
            commands::git_workspace_diffs,
            commands::git_accept_file,
            commands::git_revert_file,
            commands::git_worktree_list,
            commands::git_worktree_remove,
            commands::git_worktree_prune,
            commands::git_worktree_cleanup_merged,
            commands::agent_instructions_list,
            commands::agent_instructions_save,
            commands::agent_instructions_delete,
            commands::computer_use_status,
            commands::computer_use_set_settings,
            commands::computer_use_list_windows,
            commands::computer_use_focus_window,
            commands::computer_use_screenshot,
            commands::computer_use_input,
            commands::workspace_list_files,
            commands::inspect_repo_agents_dir,
            commands::set_git_commit_user_only,
            commands::browser_open_tab,
            commands::browser_close_tab,
            commands::browser_focus_tab,
            commands::browser_navigate_tab,
            commands::browser_reload_tab,
            commands::browser_dock_active_tab,
            commands::browser_hide_all_tabs,
            commands::browser_set_muted,
            commands::browser_list_tabs,
            commands::memory_list,
            commands::memory_search,
            commands::memory_save,
            commands::memory_delete,
            commands::memory_pin,
            commands::memory_graph,
            commands::memory_ask,
            commands::memory_organize,
            commands::memory_commitments_list,
            commands::memory_commitments_update,
            commands::memory_voice_ingest,
            commands::plugin_registry_sync,
            commands::plugin_list_available,
            commands::plugin_list_installed,
            commands::plugin_install,
            commands::plugin_uninstall,
            commands::plugin_set_enabled,
            commands::discover_external_chats,
            commands::read_external_chat,
            commands::hooks_list,
            commands::hooks_discover,
            commands::hooks_save,
            commands::hooks_import,
            commands::hooks_toggle,
            commands::hooks_delete,
            commands::profile_status,
            commands::profile_use,
            commands::profile_set_execution_backend,
            commands::schedule_list,
            commands::schedule_add,
            commands::schedule_remove,
            commands::schedule_set_enabled,
            commands::schedule_run_now,
            commands::skill_list,
            commands::skill_read,
            commands::skill_draft_from_thread,
            commands::skill_save,
            commands::skill_set_enabled,
            commands::board_list,
            commands::board_card_create,
            commands::board_card_move,
            commands::board_card_approve_merge,
            commands::board_card_reject,
            commands::budget_status,
            commands::budget_set_limit,
            commands::budget_acknowledge,
            commands::budget_reset,
            commands::get_notification_prefs,
            commands::set_notification_prefs,
            commands::send_native_notification,
            commands::terminal_spawn,
            commands::terminal_write,
            commands::terminal_resize,
            commands::terminal_kill,
            commands::thread_session_path,
            commands::updater_get_state,
            commands::updater_set_preferences,
            commands::updater_check,
            commands::updater_download_and_install,
            commands::sparky_voice_get_prefs,
            commands::sparky_voice_set_prefs,
            commands::sparky_voice_list_voices,
            commands::sparky_voice_clean_text,
            commands::sparky_voice_synthesize,
            commands::sparky_voice_transcribe,
            commands::sparky_voice_status,
            commands::sparky_voice_install_pack,
            commands::sparky_voice_install_piper,
            commands::sparky_live_start,
            commands::sparky_live_send_audio,
            commands::sparky_live_send_text,
            commands::sparky_live_send_tool_response,
            commands::sparky_live_stop,
            commands::antigravity_list_sessions,
            commands::sparky_persona_list,
            commands::sparky_persona_save,
            commands::sparky_persona_reset,
            commands::sparky_persona_context,
            commands::sparky_history_load,
            commands::sparky_history_append,
            commands::sparky_history_clear,
            commands::sparky_learning_get_prefs,
            commands::sparky_learning_set_prefs,
            commands::sparky_learning_list,
            commands::sparky_learning_delete,
            commands::sparky_learning_reflect_now,
            commands::sparky_projects_scan,
            commands::sparky_projects_list_briefs,
            commands::mobile_relay_status,
            commands::mobile_relay_configure,
            commands::mobile_relay_create_pairing,
            commands::mobile_relay_revoke_device,
            commands::mobile_relay_rotate_keys,
            commands::mobile_relay_send_sparky_reply,
            commands::window_ready_show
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
                .visible(false)
                .decorations(false)
                .build()?,
            };
            main_win.set_title("DarkHorse Studio")?;
            let fallback_win = main_win.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(2500)).await;
                if !fallback_win.is_visible().unwrap_or(false) {
                    let _ = fallback_win.unminimize();
                    let _ = fallback_win.maximize();
                    let _ = fallback_win.show();
                    let _ = fallback_win.set_focus();
                    info!("main window shown via startup fallback timer");
                }
            });
            info!(
                title = ?main_win.title(),
                visible = ?main_win.is_visible(),
                size = ?main_win.inner_size(),
                url = ?main_win.url(),
                "main window initialized (awaiting frontend mount)"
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
                    let term_for_evict = reaper_terminal.clone();
                    let evicted = tokio::task::spawn_blocking(move || {
                        term_for_evict.evict_idle(std::time::Duration::from_secs(
                            agent_desktop::DEFAULT_IDLE_EVICT_SECS,
                        ))
                    })
                    .await
                    .unwrap_or_default();
                    for session_id in evicted {
                        let _ = reaper_app.emit(
                            agent_desktop::TERMINAL_EXIT_EVENT,
                            agent_desktop::TerminalExitEvent { session_id },
                        );
                    }
                }
            });
            let bridge_for_ws = setup_bridge.clone();
            let bridge_for_mobile = setup_bridge.clone();
            let inbox_shutdown = shutdown_rx.clone();
            let agy_shutdown = shutdown_rx.clone();
            let mobile_shutdown = shutdown_rx.clone();
            let inbox_app = app_handle.clone();
            let agy_app = app_handle.clone();
            let mobile_app = app_handle.clone();
            tauri::async_runtime::spawn(async move {
                bridge_for_ws.spawn_upstream_bridge(shutdown_rx);
                drop(setup_voice.spawn_inbox_watcher(inbox_app, inbox_shutdown));
                drop(setup_antigravity.spawn_poller(agy_app, agy_shutdown));
                setup_mobile_relay.spawn(bridge_for_mobile, mobile_app, mobile_shutdown);
                drop(spawn_tauri_event_bridge(setup_bridge, app_handle));
            });
            Ok(())
        })
        .build(tauri::generate_context!())
        .map_err(|err| anyhow::anyhow!("DarkHorse Studio failed: {err}"))
        .map(|app| {
            app.run(move |_handle, event| {
                if matches!(event, tauri::RunEvent::Exit) {
                    cleanup_terminal.kill_all();
                    cleanup_voice.remove_heartbeat();
                    let _ = exit_shutdown_tx.send(true);
                }
            });
        });

    let _ = shutdown_tx.send(true);
    result
}
