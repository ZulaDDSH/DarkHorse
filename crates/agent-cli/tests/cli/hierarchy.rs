#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;

use agent_cli::commands::{execute_control, execute_project, execute_session, execute_thread};
use agent_cli::{
    CliPaths, ControlCommands, ControlPlanArgs, ControlRunArgs, ProjectCommands, ProjectCreateArgs,
    ProviderArg, ProviderFlags, SessionCommands, SessionCreateArgs, ThreadCommands,
};
use tempfile::TempDir;

fn provider_flags(workspace: std::path::PathBuf) -> ProviderFlags {
    ProviderFlags {
        workspace,
        provider: Some(ProviderArg::Mock),
        model: None,
        auth_mode: None,
        api_key: None,
        base_url: None,
        allow_network: false,
        context_window: None,
    }
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn project_session_thread_and_control_lifecycle() {
    let temp = TempDir::new().expect("tempdir");
    let workspace = temp.path().join("workspace");
    fs::create_dir_all(&workspace).expect("workspace");
    fs::write(workspace.join("AGENTS.md"), "# rules\n").expect("rules");

    let paths = CliPaths::resolve(Some(temp.path().join("config"))).expect("paths");
    let mut out = Vec::new();

    execute_project(
        &ProjectCommands::Create(ProjectCreateArgs {
            name: "demo".to_owned(),
            workspace: workspace.clone(),
        }),
        &paths,
        &mut out,
    )
    .expect("project create");
    let project = paths
        .hierarchy_store()
        .list_projects(None)
        .expect("projects")
        .into_iter()
        .next()
        .expect("project");
    assert_eq!(project.rules_files, vec!["AGENTS.md".to_owned()]);

    execute_project(&ProjectCommands::List { limit: None }, &paths, &mut out)
        .expect("project list");

    execute_session(
        &SessionCommands::Create(SessionCreateArgs {
            project_id: project.id.to_string(),
            title: "workstream".to_owned(),
        }),
        &paths,
        &mut out,
    )
    .expect("session create");
    let session = paths
        .hierarchy_store()
        .list_sessions(&project.id, None)
        .expect("sessions")
        .into_iter()
        .next()
        .expect("session");

    execute_session(
        &SessionCommands::List {
            project_id: project.id.to_string(),
            limit: None,
        },
        &paths,
        &mut out,
    )
    .expect("session list");

    execute_thread(
        &ThreadCommands::List {
            session_id: session.id.to_string(),
            limit: None,
        },
        &paths,
        &mut out,
    )
    .expect("thread list");

    execute_control(
        &ControlCommands::Plan(ControlPlanArgs {
            session_id: session.id.to_string(),
            prompt: "refactor crates/agent-core".to_owned(),
        }),
        &paths,
        &mut out,
    )
    .await
    .expect("control plan");

    execute_control(
        &ControlCommands::Run(ControlRunArgs {
            session_id: session.id.to_string(),
            prompt: None,
            auto_approve: true,
            skip_gate: true,
            use_worktrees: false,
            common: provider_flags(workspace),
        }),
        &paths,
        &mut out,
    )
    .await
    .expect("control run");

    execute_control(
        &ControlCommands::Status {
            session_id: session.id.to_string(),
        },
        &paths,
        &mut out,
    )
    .await
    .expect("control status");

    let rendered = String::from_utf8(out).expect("utf8 output");
    assert!(rendered.contains("demo"), "output: {rendered}");
    assert!(rendered.contains("workstream"), "output: {rendered}");
    assert!(rendered.contains("crates/agent-core"), "output: {rendered}");
    assert!(rendered.contains("completed"), "output: {rendered}");
    assert!(rendered.contains("scout"), "output: {rendered}");
    assert!(rendered.contains("[worker]"), "output: {rendered}");
    assert!(rendered.contains("[master]"), "output: {rendered}");

    let reloaded = paths
        .hierarchy_store()
        .load_session(&project.id, &session.id)
        .expect("reload session");
    assert_eq!(reloaded.status.as_str(), "completed");
    assert!(
        reloaded
            .task_dag
            .nodes
            .iter()
            .all(|node| node.status.as_str() == "succeeded")
    );

    let threads = paths
        .hierarchy_store()
        .list_threads(&project.id, &session.id, None)
        .expect("threads");
    assert_eq!(threads.len(), 4);
}

fn seeded_session(temp: &TempDir) -> (CliPaths, std::path::PathBuf, String) {
    let workspace = temp.path().join("workspace");
    fs::create_dir_all(&workspace).expect("workspace");
    let paths = CliPaths::resolve(Some(temp.path().join("config"))).expect("paths");
    let store = paths.hierarchy_store();
    let canonical = workspace.canonicalize().expect("canonical");
    let project = agent_protocol::Project::new("demo", canonical.to_string_lossy().into_owned());
    store.create_project(&project).expect("project");
    let session = agent_protocol::Session::new(project.id, "workstream");
    store.create_session(&session).expect("session");
    (paths, workspace, session.id.to_string())
}

fn run_command(session_id: &str, workspace: std::path::PathBuf) -> ControlCommands {
    ControlCommands::Run(ControlRunArgs {
        session_id: session_id.to_owned(),
        prompt: Some("summarize the project".to_owned()),
        auto_approve: true,
        skip_gate: true,
        use_worktrees: false,
        common: provider_flags(workspace),
    })
}

#[tokio::test]
async fn control_run_targets_the_session_project_root() {
    let temp = TempDir::new().expect("tempdir");
    let (paths, _workspace, session_id) = seeded_session(&temp);
    let elsewhere = temp.path().join("elsewhere");
    fs::create_dir_all(&elsewhere).expect("elsewhere");
    let mut out = Vec::new();

    let mismatch = execute_control(&run_command(&session_id, elsewhere), &paths, &mut out).await;
    let message = mismatch.expect_err("mismatch").to_string();
    assert!(message.contains("does not match"), "{message}");

    // The default `.` is not the project root; the run must still use the root.
    execute_control(&run_command(&session_id, ".".into()), &paths, &mut out)
        .await
        .expect("run in project root");
}

#[tokio::test]
async fn control_cancel_stops_a_later_run() {
    let temp = TempDir::new().expect("tempdir");
    let (paths, workspace, session_id) = seeded_session(&temp);
    let mut out = Vec::new();

    execute_control(
        &ControlCommands::Cancel {
            session_id: session_id.clone(),
        },
        &paths,
        &mut out,
    )
    .await
    .expect("cancel");
    let result = execute_control(&run_command(&session_id, workspace), &paths, &mut out).await;

    let message = result.expect_err("cancelled run").to_string();
    assert!(message.contains("cancelled"), "{message}");
}
