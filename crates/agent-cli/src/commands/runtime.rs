use std::io::{self, Write};
use std::sync::Arc;

use agent_core::{
    BoardStore, ContextCompactor, JsonlSessionStore, MemoryStore, ProfileBudgetStore,
    ScheduleStore, ToolRegistry,
};
use agent_harness::{
    ApprovalBroker, HarnessConfig, HarnessRuntime, PolicyEngine, SandboxPolicy, StdioServer,
    WsServer,
};
use agent_protocol::{
    ApprovalDecision, HarnessEvent, ThreadCreateParams, ThreadId, ThreadListParams, TurnId,
};
use agent_tools::{
    McpManager, backend_from_config, register_board_tools, register_builtin_tools_with_backend,
};
use anyhow::Result;
use tokio::io::BufReader;
use tokio::sync::{broadcast, mpsc};
use tracing::warn;

use crate::cli::{ChatArgs, ProviderFlags, RunArgs, ServeArgs};
use crate::config::{CliPaths, build_auth_resolver, build_provider, default_model_for};

#[derive(Debug, Clone, Default)]
pub(crate) struct RuntimeProfileOptions<'a> {
    pub profile: Option<&'a str>,
    pub max_tool_steps: Option<usize>,
}

pub(crate) async fn build_runtime(
    flags: &ProviderFlags,
    paths: &CliPaths,
    mock_turns: usize,
) -> Result<Arc<HarnessRuntime>> {
    build_runtime_for_profile(flags, paths, mock_turns, RuntimeProfileOptions::default()).await
}

pub(crate) async fn build_runtime_for_profile(
    flags: &ProviderFlags,
    paths: &CliPaths,
    mock_turns: usize,
    opts: RuntimeProfileOptions<'_>,
) -> Result<Arc<HarnessRuntime>> {
    let workspace_dir = flags
        .workspace
        .canonicalize()
        .unwrap_or_else(|_| flags.workspace.clone());

    let profile_mgr = paths.profile_manager();
    let profile_paths = profile_mgr.resolve_profile(opts.profile)?;
    let profile_cfg = profile_paths.load_config()?;

    let provider = build_provider(flags, paths, mock_turns).await?;
    let mut registry = ToolRegistry::new();
    let exec_backend = backend_from_config(&profile_cfg.execution_backend)?;
    register_builtin_tools_with_backend(&mut registry, Some(exec_backend));
    registry.register(Arc::new(agent_tools::SkillReadTool::with_global_dir(
        paths.config_dir().to_path_buf(),
    )));
    let board_store = Arc::new(BoardStore::for_workspace(&workspace_dir));
    register_board_tools(&mut registry, Arc::clone(&board_store));

    let mcp_servers = paths.load_mcp_servers()?;
    if !mcp_servers.is_empty() {
        let mut manager = McpManager::new().with_credential_store(paths.credential_store());
        for srv in &mcp_servers {
            manager.add_server(srv.clone());
        }
        if let Err(err) = manager.register_all_enabled(&mut registry).await {
            warn!(error = %err, "some enabled MCP servers could not be discovered on startup");
        }
    }

    let mut sandbox = SandboxPolicy::workspace_default(workspace_dir.clone());
    sandbox.allow_network = flags.allow_network;
    let policy = Arc::new(PolicyEngine::new(sandbox)?);
    let approvals = Arc::new(ApprovalBroker::default());
    let sessions = JsonlSessionStore::new(profile_paths.sessions_dir());
    let memory = MemoryStore::new(
        profile_paths.memory_dir(),
        Some(profile_paths.memory_dir().join("project")),
    );
    let schedules = Arc::new(ScheduleStore::new(profile_paths.schedules_toml()));
    let budget = Arc::new(ProfileBudgetStore::new(
        profile_paths.budget_db(),
        profile_cfg.daily_max_tokens,
        profile_cfg.daily_max_usd,
    ));
    let compactor = ContextCompactor::new(100_000, 12);

    let model = flags
        .model
        .clone()
        .unwrap_or_else(|| default_model_for(flags.provider).to_owned());
    let mut config = HarnessConfig::new(workspace_dir, model);
    if let Some(max_steps) = opts.max_tool_steps {
        config.max_tool_steps = max_steps.max(1);
    }
    config.context_window = flags
        .context_window
        .or(profile_cfg.context_window)
        .filter(|window| *window > 0);
    let auth_resolver = Arc::new(build_auth_resolver(flags, paths));

    let runtime = HarnessRuntime::new(
        provider,
        Arc::new(registry),
        policy,
        approvals,
        sessions,
        compactor,
        config,
    )
    .with_memory_store(memory)
    .with_schedule_store(schedules)
    .with_profile_budget_store(budget)
    .with_board_store(board_store)
    .with_auth_resolver(auth_resolver)
    .with_mcp_servers(mcp_servers)
    .with_global_dir(paths.config_dir().to_path_buf())
    .with_hierarchy_store(paths.hierarchy_store());

    Ok(Arc::new(runtime))
}

pub(crate) fn spawn_event_listener(
    rx: broadcast::Receiver<HarnessEvent>,
    approvals: Arc<ApprovalBroker>,
    auto_approve: bool,
) -> tokio::task::JoinHandle<Vec<String>> {
    let mut lines = spawn_event_stream(rx, approvals, auto_approve);
    tokio::spawn(async move {
        let mut log_lines = Vec::new();
        while let Some(line) = lines.recv().await {
            log_lines.push(line);
        }
        log_lines
    })
}

/// Turns the first overflowing usage event of a run into one warning, shared by chat, run and headless.
#[derive(Debug, Default)]
pub(crate) struct OverflowWarning {
    reported: bool,
}

impl OverflowWarning {
    pub(crate) fn observe(&mut self, event: &HarnessEvent) -> Option<String> {
        let HarnessEvent::UsageUpdated {
            context_window: Some(window),
            context_overflowed: true,
            ..
        } = event
        else {
            return None;
        };
        if std::mem::replace(&mut self.reported, true) {
            return None;
        }
        Some(format!(
            "warning: the server trimmed or shifted context to fit its {window}-token window"
        ))
    }
}

/// Answers approval requests and yields progress lines as the events arrive.
pub(crate) fn spawn_event_stream(
    mut rx: broadcast::Receiver<HarnessEvent>,
    approvals: Arc<ApprovalBroker>,
    auto_approve: bool,
) -> mpsc::Receiver<String> {
    let (line_tx, line_rx) = mpsc::channel(256);
    tokio::spawn(async move {
        let mut overflow = OverflowWarning::default();
        loop {
            let line = match rx.recv().await {
                Ok(event) => {
                    let warning = overflow.observe(&event);
                    match event {
                        HarnessEvent::ApprovalRequested { request, .. } => {
                            let decision = if auto_approve {
                                ApprovalDecision::ApproveForSession
                            } else {
                                prompt_approval_interactive(&request.summary).await
                            };
                            let _ = approvals.resolve(&request.id, decision);
                            None
                        }
                        HarnessEvent::ToolCallCompleted {
                            tool_name,
                            output,
                            is_error,
                            ..
                        } => {
                            let status = if is_error { "error" } else { "ok" };
                            Some(format!(
                                "[tool:{tool_name} {status} {}ms {}B]",
                                output.duration_ms, output.total_bytes
                            ))
                        }
                        HarnessEvent::SwarmProgress {
                            role,
                            status,
                            message,
                            ..
                        } => {
                            let msg = message.unwrap_or_default();
                            Some(format!("[swarm:{role}] {status}: {msg}"))
                        }
                        HarnessEvent::TurnCompleted { .. } | HarnessEvent::TurnFailed { .. } => {
                            break;
                        }
                        _ => warning,
                    }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => None,
                Err(broadcast::error::RecvError::Closed) => break,
            };
            if let Some(line) = line
                && line_tx.send(line).await.is_err()
            {
                break;
            }
        }
    });
    line_rx
}

async fn prompt_approval_interactive(summary: &str) -> ApprovalDecision {
    let summary_owned = summary.to_owned();
    tokio::task::spawn_blocking(move || {
        let mut stderr = io::stderr();
        let _ = write!(
            stderr,
            "\nApproval required: {summary_owned}\n  [a]pprove once / [s]ession / [d]eny > "
        );
        let _ = stderr.flush();

        let mut line = String::new();
        if io::stdin().read_line(&mut line).is_err() {
            return ApprovalDecision::Deny {
                reason: Some("stdin closed".to_owned()),
            };
        }

        match line.trim().to_ascii_lowercase().as_str() {
            "a" | "approve" | "y" | "yes" => ApprovalDecision::ApproveOnce,
            "s" | "session" => ApprovalDecision::ApproveForSession,
            _ => ApprovalDecision::Deny {
                reason: Some("denied by user".to_owned()),
            },
        }
    })
    .await
    .unwrap_or_else(|_| ApprovalDecision::Deny {
        reason: Some("approval prompt task failed".to_owned()),
    })
}

pub async fn execute_run<W: Write>(
    args: &RunArgs,
    paths: &CliPaths,
    profile: Option<&str>,
    out: &mut W,
) -> Result<String> {
    let runtime = build_runtime_for_profile(
        &args.common,
        paths,
        1,
        RuntimeProfileOptions {
            profile,
            max_tool_steps: None,
        },
    )
    .await?;
    let thread_id = if let Some(ref existing) = args.thread {
        let tid = ThreadId::new(existing.clone());
        let _ = runtime.resume_thread(&tid)?;
        tid
    } else {
        let summary = runtime.create_thread(ThreadCreateParams {
            title: Some(args.prompt.chars().take(60).collect()),
            workspace_dir: Some(
                runtime
                    .config()
                    .workspace_dir
                    .to_string_lossy()
                    .into_owned(),
            ),
            model: args.common.model.clone(),
            session_id: None,
        })?;
        summary.thread_id
    };

    let listener = spawn_event_listener(
        runtime.subscribe(),
        Arc::clone(runtime.approvals()),
        args.auto_approve,
    );

    let turn_id = TurnId::new_v4();
    let response = runtime
        .run_turn(
            &thread_id,
            &turn_id,
            args.prompt.clone(),
            args.common.model.clone(),
        )
        .await?;

    let event_lines = listener.await.unwrap_or_default();
    for line in event_lines {
        writeln!(out, "{line}")?;
    }
    writeln!(out, "{response}")?;
    Ok(response)
}

#[allow(clippy::too_many_lines)]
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
    let mut current_thread = if let Some(ref existing) = args.thread {
        let tid = ThreadId::new(existing.clone());
        let _ = runtime.resume_thread(&tid)?;
        tid
    } else {
        runtime
            .create_thread(ThreadCreateParams {
                title: Some("interactive chat".to_owned()),
                workspace_dir: Some(
                    runtime
                        .config()
                        .workspace_dir
                        .to_string_lossy()
                        .into_owned(),
                ),
                model: args.common.model.clone(),
                session_id: None,
            })?
            .thread_id
    };

    let mut stdout = io::stdout();
    writeln!(
        stdout,
        "DarkHorse chat (thread: {current_thread}). Commands: /threads, /resume <id>, /status, /exit"
    )?;

    loop {
        write!(stdout, "\ndarkhorse> ")?;
        stdout.flush()?;

        let read_result = tokio::task::spawn_blocking(|| {
            let mut buf = String::new();
            let bytes = io::stdin().read_line(&mut buf)?;
            Ok::<(usize, String), io::Error>((bytes, buf))
        })
        .await??;

        let (bytes, line) = read_result;
        if bytes == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        if trimmed == "/exit" || trimmed == "/quit" {
            break;
        }
        if trimmed == "/threads" {
            let threads = runtime.list_threads(&ThreadListParams {
                limit: Some(20),
                cursor: None,
            })?;
            for t in threads {
                writeln!(
                    stdout,
                    "  {}  {}  (turns: {})",
                    t.thread_id,
                    t.title.as_deref().unwrap_or("<untitled>"),
                    t.turn_count
                )?;
            }
            continue;
        }
        if let Some(id_str) = trimmed.strip_prefix("/resume ") {
            let tid = ThreadId::new(id_str.trim().to_owned());
            match runtime.resume_thread(&tid) {
                Ok((summary, _)) => {
                    current_thread = summary.thread_id;
                    writeln!(stdout, "Resumed thread {current_thread}")?;
                }
                Err(err) => writeln!(stdout, "error: {err}")?,
            }
            continue;
        }
        if trimmed == "/status" {
            writeln!(
                stdout,
                "thread={current_thread} model={} workspace={}",
                runtime.config().default_model,
                runtime.config().workspace_dir.display()
            )?;
            continue;
        }

        let listener = spawn_event_listener(
            runtime.subscribe(),
            Arc::clone(runtime.approvals()),
            args.auto_approve,
        );
        let turn_id = TurnId::new_v4();
        let result = runtime
            .run_turn(
                &current_thread,
                &turn_id,
                trimmed.to_owned(),
                args.common.model.clone(),
            )
            .await;
        let event_lines = listener.await.unwrap_or_default();
        for ev in event_lines {
            writeln!(stdout, "{ev}")?;
        }
        match result {
            Ok(reply) => writeln!(stdout, "{reply}")?,
            Err(err) => writeln!(stdout, "error: {err}")?,
        }
    }

    Ok(())
}

pub async fn execute_serve(
    args: &ServeArgs,
    paths: &CliPaths,
    profile: Option<&str>,
) -> Result<()> {
    let runtime = build_runtime_for_profile(
        &args.common,
        paths,
        128,
        RuntimeProfileOptions {
            profile,
            max_tool_steps: None,
        },
    )
    .await?;
    let (sched_cancel, sched_handle) = runtime.spawn_schedule_loop(30_000);

    let run_result = if args.stdio {
        let server = StdioServer::default();
        let reader = BufReader::new(tokio::io::stdin());
        let writer = tokio::io::stdout();
        server
            .run(runtime, reader, writer)
            .await
            .map_err(Into::into)
    } else {
        let shared_token = std::env::var("DARKHORSE_HARNESS_TOKEN")
            .ok()
            .filter(|token| !token.trim().is_empty());
        let (addr, token, handle) = match (shared_token, args.allow_remote) {
            (Some(token), true) => {
                eprintln!(
                    "WARNING: binding {} on a non-loopback address; remote clients can reach this harness",
                    args.ws
                );
                WsServer::bind_remote_with_token(&args.ws, runtime, token).await?
            }
            (Some(token), false) => WsServer::bind_with_token(&args.ws, runtime, token).await?,
            (None, true) => WsServer::bind_remote(&args.ws, runtime).await?,
            (None, false) => WsServer::bind(&args.ws, runtime).await?,
        };
        eprintln!(
            "DarkHorse app-server listening on ws://{addr}/ws?token={token} (health: http://{addr}/health)"
        );
        eprintln!(
            "Pass this URL to the Studio with `--harness-url`, or set DARKHORSE_HARNESS_TOKEN."
        );
        match handle.await {
            Ok(res) => res.map_err(Into::into),
            Err(err) => Err(err.into()),
        }
    };

    let _ = sched_cancel.send(true);
    let _ = sched_handle.await;
    run_result
}

#[cfg(test)]
mod tests {
    use agent_protocol::{HarnessEvent, ThreadId, TurnId};

    use super::OverflowWarning;

    fn usage(window: Option<u64>, overflowed: bool) -> HarnessEvent {
        HarnessEvent::UsageUpdated {
            thread_id: ThreadId::new("thread-1"),
            turn_id: TurnId::new_v4(),
            model: "mock-v1".to_owned(),
            input_tokens: 12,
            output_tokens: 8,
            cache_read_input_tokens: 0,
            cache_creation_input_tokens: 0,
            cost_micro_usd: None,
            context_window: window,
            context_overflowed: overflowed,
        }
    }

    #[test]
    fn overflow_warning_is_reported_once_per_run() {
        let mut warning = OverflowWarning::default();
        assert_eq!(warning.observe(&usage(Some(4096), false)), None);
        assert_eq!(warning.observe(&usage(None, true)), None);
        let first = warning.observe(&usage(Some(4096), true));
        assert_eq!(
            first.as_deref(),
            Some("warning: the server trimmed or shifted context to fit its 4096-token window")
        );
        assert_eq!(warning.observe(&usage(Some(4096), true)), None);
    }
}
