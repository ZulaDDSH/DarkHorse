use std::io::Write;
use std::sync::Arc;

use agent_core::ToolRegistry;
use agent_harness::{ApprovalBroker, HookGate, PolicyEngine, SandboxPolicy};
use agent_protocol::{ThreadId, TurnId};
use agent_swarm::{
    AgentRole, AgentScope, SubAgentTask, SwarmBudget, SwarmCoordinator, SwarmLimits, SwarmPlan,
    SwarmReport,
};
use agent_tools::register_builtin_tools;
use anyhow::Result;
use tokio::sync::broadcast;

use crate::cli::{SwarmCommands, SwarmRunArgs, ThreadsCommands};
use crate::commands::runtime::spawn_event_stream;
use crate::config::{
    CliPaths, build_provider, default_model_for, resolve_profile_flags, resolved_provider,
};

pub async fn execute_swarm<W: Write>(
    cmd: &SwarmCommands,
    paths: &CliPaths,
    out: &mut W,
) -> Result<()> {
    match cmd {
        SwarmCommands::Run(args) => execute_swarm_run(args, paths, out).await,
    }
}

#[allow(clippy::too_many_lines)]
async fn execute_swarm_run<W: Write>(
    args: &SwarmRunArgs,
    paths: &CliPaths,
    out: &mut W,
) -> Result<()> {
    let workspace_dir = args
        .common
        .workspace
        .canonicalize()
        .unwrap_or_else(|_| args.common.workspace.clone());

    let profile_paths = paths.profile_manager().resolve_profile(None)?;
    let profile_cfg = profile_paths.load_config()?;
    let profile_budget = Arc::new(agent_core::ProfileBudgetStore::new(
        profile_paths.budget_db(),
        profile_cfg.daily_max_tokens,
        profile_cfg.daily_max_usd,
    ));
    let flags = resolve_profile_flags(&args.common, &profile_cfg);
    let provider = build_provider(&flags, paths, 3).await?;
    let mut registry = ToolRegistry::new();
    register_builtin_tools(&mut registry);

    let mut sandbox = SandboxPolicy::workspace_default(workspace_dir.clone());
    sandbox.allow_network = args.common.allow_network;
    let policy = Arc::new(PolicyEngine::new(sandbox)?);
    let approvals = Arc::new(ApprovalBroker::default());
    let (event_tx, event_rx) = broadcast::channel(256);

    let model = flags
        .model
        .clone()
        .unwrap_or_else(|| default_model_for(resolved_provider(&flags)).to_owned());

    let coordinator = SwarmCoordinator::new(
        provider,
        Arc::new(registry),
        policy,
        Arc::clone(&approvals),
        event_tx.clone(),
        model,
    )
    .with_budget_store(Arc::new(agent_core::ProviderBudgetStore::default_home()))
    .with_profile_budget_store(profile_budget)
    .with_hook_gate(HookGate::new(
        paths.config_dir().to_path_buf(),
        Arc::clone(&approvals),
        event_tx.clone(),
    ))
    .with_limits(SwarmLimits {
        max_tokens_per_agent: args.max_tokens_per_agent,
        max_total_steps: args
            .max_total_steps
            .or(SwarmLimits::default().max_total_steps),
    })
    .with_context_window_provider({
        let window = args.common.context_window;
        Arc::new(move |_: &ThreadId| window)
    });
    drop(event_tx);

    let plan = SwarmPlan {
        objective: args.goal.clone(),
        explorers: vec![SubAgentTask::new(
            AgentRole::Explorer,
            format!("Explore codebase for goal: {}", args.goal),
            AgentScope::ReadOnlySlice {
                allowed_paths: vec![workspace_dir.clone()],
            },
        )],
        implementer: Some(SubAgentTask::new(
            AgentRole::Implementer,
            format!("Implement goal: {}", args.goal),
            AgentScope::WorkspaceScoped {
                root: workspace_dir.clone(),
            },
        )),
        verifier: Some(SubAgentTask::new(
            AgentRole::Verifier,
            format!("Verify goal: {}", args.goal),
            AgentScope::WorkspaceScoped {
                root: workspace_dir,
            },
        )),
        budget: SwarmBudget {
            max_concurrency: args.max_concurrency,
            max_steps_per_agent: args.max_steps,
            max_total_tokens: args.max_tokens,
            timeout_ms: args.timeout_ms,
        },
    };

    let mut lines = spawn_event_stream(event_rx, approvals, args.auto_approve);
    let thread_id = ThreadId::new_v4();
    let turn_id = TurnId::new_v4();
    // Dropping the coordinator closes the event channel, which ends the line stream.
    let mut run = Box::pin(async move {
        let report = coordinator.run_plan(&thread_id, &turn_id, plan).await;
        drop(coordinator);
        report
    });
    let report = loop {
        tokio::select! {
            Some(line) = lines.recv() => writeln!(out, "{line}")?,
            report = &mut run => break report,
        }
    };
    while let Some(line) = lines.recv().await {
        writeln!(out, "{line}")?;
    }

    let report = report?;
    write_report(&report, out)?;
    if !report.succeeded {
        anyhow::bail!("swarm run failed: a sub-agent reported failure");
    }
    Ok(())
}

fn write_report<W: Write>(report: &SwarmReport, out: &mut W) -> Result<()> {
    writeln!(out, "\nSwarm Report — objective: {}", report.objective)?;
    writeln!(
        out,
        "succeeded={} total_tokens={} explorers={}",
        report.succeeded,
        report.total_tokens,
        report.explorer_results.len()
    )?;
    for exp in &report.explorer_results {
        writeln!(out, "  [explorer:{}] {}", exp.id, exp.summary)?;
    }
    if let Some(ref imp) = report.implementer_result {
        writeln!(out, "  [implementer:{}] {}", imp.id, imp.summary)?;
    }
    if let Some(ref ver) = report.verifier_result {
        writeln!(out, "  [verifier:{}] {}", ver.id, ver.summary)?;
    }

    Ok(())
}

pub fn execute_threads<W: Write>(
    cmd: &ThreadsCommands,
    paths: &CliPaths,
    out: &mut W,
) -> Result<()> {
    match cmd {
        ThreadsCommands::List { workspace, limit } => {
            let ws = workspace
                .canonicalize()
                .unwrap_or_else(|_| workspace.clone());
            let mut threads = paths.session_store(&ws).list_threads()?;
            if let Ok(profile) = paths.profile_manager().resolve_profile(None) {
                let profile_store = agent_core::JsonlSessionStore::new(profile.sessions_dir());
                if let Ok(profile_threads) = profile_store.list_threads() {
                    for th in profile_threads {
                        if !threads
                            .iter()
                            .any(|existing| existing.thread_id == th.thread_id)
                        {
                            threads.push(th);
                        }
                    }
                }
            }
            if let Some(cap) = limit {
                threads.truncate(*cap);
            }
            if threads.is_empty() {
                writeln!(out, "No persisted threads in {}.", ws.display())?;
                return Ok(());
            }
            writeln!(out, "{:<38} {:<8} TITLE", "THREAD_ID", "TURNS")?;
            for t in threads {
                writeln!(
                    out,
                    "{:<38} {:<8} {}",
                    t.thread_id,
                    t.turn_count,
                    t.title.as_deref().unwrap_or("<untitled>")
                )?;
            }
            Ok(())
        }
    }
}
