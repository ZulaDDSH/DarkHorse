use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use agent_control::{
    ControlConfig, DEFAULT_MAX_TASKS, HeuristicPlanner, MasterController, TaskPlanner,
    cancel_stored_session,
};
use agent_harness::HarnessRuntime;
use agent_protocol::{
    ApprovalDecision, HarnessEvent, Project, ProjectId, SessionId, TaskDag, ThreadId, ThreadInfo,
};
use agent_swarm::SwarmCoordinator;
use anyhow::Result;
use tokio::sync::broadcast;
use tokio::task::JoinHandle;

use crate::cli::{
    ControlCommands, ControlPlanArgs, ControlRunArgs, ProjectCommands, ProjectCreateArgs,
    ProviderFlags, SessionCommands, SessionCreateArgs, ThreadCommands,
};
use crate::commands::runtime::build_runtime;
use crate::config::CliPaths;

pub fn execute_project<W: Write>(
    cmd: &ProjectCommands,
    paths: &CliPaths,
    out: &mut W,
) -> Result<()> {
    let store = paths.hierarchy_store();
    match cmd {
        ProjectCommands::Create(ProjectCreateArgs { name, workspace }) => {
            let canonical = workspace
                .canonicalize()
                .unwrap_or_else(|_| workspace.clone());
            let mut project = agent_protocol::Project::new(
                name.clone(),
                canonical.to_string_lossy().into_owned(),
            );
            project.rules_files = ["AGENTS.md", "CLAUDE.md"]
                .iter()
                .filter(|file| canonical.join(file).is_file())
                .map(|file| (*file).to_owned())
                .collect();
            store.create_project(&project)?;
            writeln!(
                out,
                "Created project {} ({}) at {}",
                project.id, project.name, project.workspace_root
            )?;
        }
        ProjectCommands::List { limit } => {
            let projects = store.list_projects(*limit)?;
            if projects.is_empty() {
                writeln!(
                    out,
                    "No projects yet. Run `darkhorse project create <name>`."
                )?;
                return Ok(());
            }
            writeln!(out, "{:<38} {:<18} WORKSPACE", "PROJECT_ID", "NAME")?;
            for project in projects {
                writeln!(
                    out,
                    "{:<38} {:<18} {}",
                    project.id, project.name, project.workspace_root
                )?;
            }
        }
    }
    Ok(())
}

pub fn execute_session<W: Write>(
    cmd: &SessionCommands,
    paths: &CliPaths,
    out: &mut W,
) -> Result<()> {
    let store = paths.hierarchy_store();
    match cmd {
        SessionCommands::Create(SessionCreateArgs { project_id, title }) => {
            let project = store.load_project(&ProjectId::new(project_id.clone()))?;
            let session = agent_protocol::Session::new(project.id, title.clone());
            store.create_session(&session)?;
            writeln!(
                out,
                "Created session {} ({}) in project {}",
                session.id, session.title, session.project_id
            )?;
        }
        SessionCommands::List { project_id, limit } => {
            let project = ProjectId::new(project_id.clone());
            let sessions = store.list_sessions(&project, *limit)?;
            if sessions.is_empty() {
                writeln!(out, "No sessions in project {project}.")?;
                return Ok(());
            }
            writeln!(out, "{:<38} {:<12} TITLE", "SESSION_ID", "STATUS")?;
            for session in sessions {
                writeln!(
                    out,
                    "{:<38} {:<12} {}",
                    session.id,
                    session.status.as_str(),
                    session.title
                )?;
            }
        }
    }
    Ok(())
}

pub fn execute_thread<W: Write>(cmd: &ThreadCommands, paths: &CliPaths, out: &mut W) -> Result<()> {
    let store = paths.hierarchy_store();
    match cmd {
        ThreadCommands::List { session_id, limit } => {
            let session = find_session(paths, &SessionId::new(session_id.clone()))?;
            let threads = store.list_threads(&session.project_id, &session.id, *limit)?;
            if threads.is_empty() {
                writeln!(out, "No threads in session {}.", session.id)?;
                return Ok(());
            }
            writeln!(
                out,
                "{:<38} {:<8} {:<8} TITLE",
                "THREAD_ID", "ROLE", "TURNS"
            )?;
            for thread in threads {
                writeln!(
                    out,
                    "{:<38} {:<8} {:<8} {}",
                    thread.id,
                    thread.role.as_str(),
                    thread.turn_count,
                    thread.title
                )?;
            }
        }
    }
    Ok(())
}

pub async fn execute_control<W: Write>(
    cmd: &ControlCommands,
    paths: &CliPaths,
    out: &mut W,
) -> Result<()> {
    match cmd {
        ControlCommands::Status { session_id } => {
            let store = paths.hierarchy_store();
            let session = find_session(paths, &SessionId::new(session_id.clone()))?;
            let threads = store.list_threads(&session.project_id, &session.id, None)?;
            writeln!(
                out,
                "Session {} — {} ({})",
                session.id,
                session.title,
                session.status.as_str()
            )?;
            writeln!(
                out,
                "workstream: {}  tokens: {}/{}  steps: {}/{}",
                session.workstream,
                session.budget.tokens_used,
                session.budget.max_total_tokens,
                session.budget.steps_used,
                session.budget.max_steps
            )?;
            print_dag(&session.task_dag, out)?;
            print_threads(&threads, out)?;
            Ok(())
        }
        ControlCommands::Plan(ControlPlanArgs { session_id, prompt }) => {
            let store = paths.hierarchy_store();
            let mut session = find_session(paths, &SessionId::new(session_id.clone()))?;
            let _plan_lock = agent_core::lock_session_for_planning(&store, &session)?;
            let dag = HeuristicPlanner::new().plan(prompt, DEFAULT_MAX_TASKS);
            session.apply_plan(dag.clone())?;
            store.create_session(&session)?;
            writeln!(
                out,
                "Planned session {} as a {}-node DAG",
                session.id,
                dag.nodes.len()
            )?;
            print_dag(&dag, out)?;
            Ok(())
        }
        ControlCommands::Cancel { session_id } => {
            let session = cancel_stored_session(
                &paths.hierarchy_store(),
                &SessionId::new(session_id.clone()),
            )?;
            writeln!(out, "Session {} — {}", session.id, session.status.as_str())?;
            print_dag(&session.task_dag, out)?;
            Ok(())
        }
        ControlCommands::Run(args) => {
            let session = find_session(paths, &SessionId::new(args.session_id.clone()))?;
            let project = paths.hierarchy_store().load_project(&session.project_id)?;
            let common = project_flags(&args.common, &project, out)?;
            let runtime = build_runtime(&common, paths, 64).await?;
            let controller = controller_from(&runtime, paths, args);
            let approver = spawn_approver(&runtime, args.auto_approve);

            let result = controller.run(session, args.prompt.as_deref(), None).await;
            approver.abort();

            let outcome = result?;
            writeln!(
                out,
                "Session {} — {} (tokens: {})",
                outcome.session_id,
                outcome.status.as_str(),
                outcome.tokens_used
            )?;
            print_dag(&outcome.task_dag, out)?;
            print_threads(&outcome.threads, out)?;
            print_gate_report(outcome.gate.as_ref(), out)?;
            ensure_succeeded(&outcome)
        }
    }
}

/// Points a controlled run at the session's project root, never at the
/// directory the command was started from.
fn project_flags<W: Write>(
    flags: &ProviderFlags,
    project: &Project,
    out: &mut W,
) -> Result<ProviderFlags> {
    let root = PathBuf::from(&project.workspace_root);
    if !root.is_dir() {
        anyhow::bail!(
            "project {} workspace `{}` is not a directory",
            project.name,
            project.workspace_root
        );
    }
    // `.` is the flag's default and means "not given".
    if flags.workspace != Path::new(".")
        && flags.workspace.canonicalize()? != root.canonicalize()?
    {
        anyhow::bail!(
            "--workspace `{}` does not match the session's project root `{}`; omit --workspace or point it at the project root",
            flags.workspace.display(),
            project.workspace_root
        );
    }
    if flags.allow_network && !project.sandbox.allow_network {
        writeln!(
            out,
            "note: project {} disables network access; --allow-network is ignored",
            project.name
        )?;
    }
    let mut flags = flags.clone();
    flags.workspace = root;
    Ok(flags)
}

fn controller_from(
    runtime: &Arc<HarnessRuntime>,
    paths: &CliPaths,
    args: &ControlRunArgs,
) -> MasterController {
    let model = runtime.config().default_model.clone();
    let workspace = runtime.config().workspace_dir.clone();

    let coordinator = SwarmCoordinator::new(
        Arc::clone(runtime.provider()),
        Arc::clone(runtime.tools()),
        Arc::clone(runtime.policy()),
        Arc::clone(runtime.approvals()),
        runtime.event_sender().clone(),
        model.clone(),
    )
    .with_budget_store(Arc::clone(runtime.budgets()))
    .with_hook_gate(runtime.hook_gate())
    .with_context_window_provider({
        let rt_window = Arc::clone(runtime);
        Arc::new(move |thread_id: &ThreadId| rt_window.context_window_override(thread_id))
    });
    let coordinator = if let Some(profile_budget) = runtime.profile_budget() {
        coordinator.with_profile_budget_store(Arc::clone(profile_budget))
    } else {
        coordinator
    };

    let mut config = ControlConfig::new(model, &workspace);
    if args.skip_gate {
        config = config.without_gate();
    }
    if args.use_worktrees {
        config = config.with_worktrees();
    }

    MasterController::new(
        paths.hierarchy_store(),
        coordinator,
        runtime.event_sender().clone(),
        workspace,
        config,
    )
}

fn spawn_approver(runtime: &Arc<HarnessRuntime>, auto_approve: bool) -> JoinHandle<()> {
    let mut rx = runtime.subscribe();
    let approvals = Arc::clone(runtime.approvals());

    tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(HarnessEvent::ApprovalRequested { request, .. }) => {
                    let decision = if auto_approve {
                        ApprovalDecision::ApproveForSession
                    } else {
                        ApprovalDecision::Deny {
                            reason: Some(
                                "control runs require --auto-approve to grant approvals".to_owned(),
                            ),
                        }
                    };
                    let _ = approvals.resolve(&request.id, decision);
                }
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    })
}

fn find_session(paths: &CliPaths, session_id: &SessionId) -> Result<agent_protocol::Session> {
    let store = paths.hierarchy_store();
    for project in store.list_projects(None)? {
        if let Ok(session) = store.load_session(&project.id, session_id) {
            return Ok(session);
        }
    }
    anyhow::bail!("session {session_id} not found; run `darkhorse session create` first")
}

fn print_gate_report<W: Write>(
    report: Option<&agent_control::GateReport>,
    out: &mut W,
) -> Result<()> {
    let Some(report) = report else {
        return Ok(());
    };
    writeln!(
        out,
        "Verification gate: {}",
        if report.passed { "passed" } else { "failed" }
    )?;
    for check in &report.checks {
        writeln!(
            out,
            "  {} — {} ({}, {} ms)",
            check.label,
            if check.success { "ok" } else { "failed" },
            exit_label(check.exit_code),
            check.duration_ms
        )?;
        if !check.success {
            for line in check.output.lines() {
                writeln!(out, "      {line}")?;
            }
        }
    }
    Ok(())
}

fn ensure_succeeded(outcome: &agent_control::ControlOutcome) -> Result<()> {
    if outcome.succeeded() {
        return Ok(());
    }
    let summary = outcome
        .gate
        .as_ref()
        .and_then(agent_control::GateReport::failure_summary);
    match summary {
        Some(summary) => anyhow::bail!(
            "controlled session {} finished with status {}; failing checks: {summary}",
            outcome.session_id,
            outcome.status.as_str()
        ),
        None => anyhow::bail!(
            "controlled session {} finished with status {}",
            outcome.session_id,
            outcome.status.as_str()
        ),
    }
}

fn exit_label(exit_code: Option<i32>) -> String {
    match exit_code {
        Some(code) => format!("exit {code}"),
        None => "no exit code".to_owned(),
    }
}

fn print_dag<W: Write>(dag: &TaskDag, out: &mut W) -> Result<()> {
    if dag.nodes.is_empty() {
        writeln!(out, "  (no task plan yet)")?;
        return Ok(());
    }
    writeln!(
        out,
        "{:<38} {:<10} {:<10} {:<28} TARGET",
        "TASK", "ROLE", "STATUS", "TITLE"
    )?;
    for node in &dag.nodes {
        writeln!(
            out,
            "{:<38} {:<10} {:<10} {:<28} {}",
            node.id,
            node.role.as_str(),
            node.status.as_str(),
            node.title,
            node.target.as_deref().unwrap_or("workspace")
        )?;
    }
    Ok(())
}

fn print_threads<W: Write>(threads: &[ThreadInfo], out: &mut W) -> Result<()> {
    if threads.is_empty() {
        return Ok(());
    }
    writeln!(out, "threads:")?;
    for thread in threads {
        writeln!(
            out,
            "  {} [{}] {}",
            thread.id,
            thread.role.as_str(),
            thread.title
        )?;
    }
    Ok(())
}
