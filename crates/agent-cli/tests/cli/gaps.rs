use std::process::{Command, Output, Stdio};

use agent_cli::commands::{execute_profile, execute_run};
use agent_cli::{Cli, CliPaths, Commands, ProfileCommands};
use agent_core::{ProfileConfig, ProfileManager};
use clap::Parser;
use tempfile::TempDir;

/// Runs a subcommand that fails before doing any work: `--mode api-key` with no key.
fn failing_auth_login(temp: &TempDir, format: Option<&str>) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_darkhorse"));
    cmd.arg("--config-dir").arg(temp.path().join("config"));
    if let Some(format) = format {
        cmd.args(["--output-format", format]);
    }
    cmd.args(["auth", "login", "openai", "--mode", "api-key"])
        .env_remove("DARKHORSE_PROFILE")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("run darkhorse")
}

#[test]
fn json_output_reports_a_command_failure_as_one_object() {
    let temp = TempDir::new().expect("tempdir");
    let output = failing_auth_login(&temp, Some("json"));

    assert_eq!(output.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&output.stdout);
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("json error object");
    assert_eq!(value["status"].as_str(), Some("failed"));
    assert_eq!(value["exit_code"].as_i64(), Some(1));
    assert_eq!(value["error"]["kind"].as_str(), Some("runtime"));
    let message = value["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains("--api-key is required"), "{message}");
}

#[test]
fn stream_json_output_reports_a_command_failure_on_one_line() {
    let temp = TempDir::new().expect("tempdir");
    let output = failing_auth_login(&temp, Some("stream-json"));

    assert_eq!(output.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&output.stdout);
    let lines: Vec<&str> = stdout
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    assert_eq!(lines.len(), 1, "{stdout}");
    let value: serde_json::Value = serde_json::from_str(lines[0]).expect("ndjson error line");
    assert_eq!(value["status"].as_str(), Some("failed"));
}

#[test]
fn text_output_keeps_command_failures_on_stderr() {
    let temp = TempDir::new().expect("tempdir");
    let output = failing_auth_login(&temp, None);

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(output.stdout.len(), 0);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("error:"), "{stderr}");
}

#[tokio::test]
async fn profile_flag_sends_run_threads_to_the_named_profile() {
    let temp = TempDir::new().expect("tempdir");
    let paths = CliPaths::resolve(Some(temp.path().join("config"))).expect("paths");
    let workspace = temp.path().join("ws");
    std::fs::create_dir_all(&workspace).expect("workspace");
    let workspace_arg = workspace.to_str().expect("utf-8 workspace path");
    let mut out = Vec::new();
    execute_profile(
        &ProfileCommands::Create {
            name: "work".to_owned(),
        },
        &paths,
        &mut out,
    )
    .expect("create profile");

    let cli = Cli::try_parse_from([
        "darkhorse",
        "--profile",
        "work",
        "run",
        "profile check",
        "--workspace",
        workspace_arg,
        "--provider",
        "mock",
        "--auto-approve",
    ])
    .expect("parse run");
    let Some(Commands::Run(run_args)) = cli.command else {
        panic!("expected a run command");
    };
    execute_run(&run_args, &paths, cli.profile.as_deref(), &mut out)
        .await
        .expect("run in profile");

    let mgr = ProfileManager::new(paths.config_dir().to_path_buf());
    let work = mgr.resolve_profile(Some("work")).expect("work profile");
    let saved = std::fs::read_dir(work.sessions_dir())
        .expect("work sessions dir")
        .count();
    assert!(
        saved > 0,
        "the run did not save a thread in the work profile"
    );
}

#[tokio::test]
async fn profile_flag_applies_default_provider_and_model_to_run() {
    let temp = TempDir::new().expect("tempdir");
    let paths = CliPaths::resolve(Some(temp.path().join("config"))).expect("paths");
    let workspace = temp.path().join("ws");
    std::fs::create_dir_all(&workspace).expect("workspace");
    let workspace_arg = workspace.to_str().expect("utf-8 workspace path");
    let mut out = Vec::new();
    execute_profile(
        &ProfileCommands::Create {
            name: "work".to_owned(),
        },
        &paths,
        &mut out,
    )
    .expect("create profile");

    let mgr = ProfileManager::new(paths.config_dir().to_path_buf());
    let work = mgr.resolve_profile(Some("work")).expect("work profile");
    work.save_config(&ProfileConfig {
        default_provider: Some("mock".to_owned()),
        default_model: Some("profile-model".to_owned()),
        ..ProfileConfig::default()
    })
    .expect("save profile config");

    let cli = Cli::try_parse_from([
        "darkhorse",
        "--profile",
        "work",
        "run",
        "profile defaults",
        "--workspace",
        workspace_arg,
        "--auto-approve",
    ])
    .expect("parse run");
    let Some(Commands::Run(run_args)) = cli.command else {
        panic!("expected a run command");
    };
    let reply = execute_run(&run_args, &paths, cli.profile.as_deref(), &mut out)
        .await
        .expect("run in profile");
    assert!(reply.contains("mock response"), "{reply}");
}
