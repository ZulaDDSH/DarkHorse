use std::sync::{Arc, Mutex};

use agent_cli::commands::{
    EXIT_SUCCESS, HeadlessOptions, execute_headless, execute_profile, execute_schedule,
    execute_setup,
};
use agent_cli::{
    ApprovalModeArg, Cli, CliPaths, OutputFormatArg, ProfileCommands, ProviderArg,
    ScheduleCommands, ScheduleTargetArg, SetupArgs,
};
use agent_core::{CronSchedule, ProfileManager};
use chrono::{TimeZone, Utc};
use clap::Parser;

#[tokio::test]
async fn headless_cli_supports_text_json_and_stream_json_outputs()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let paths = CliPaths::resolve(Some(dir.path().join("cfg")))?;
    let ws = dir.path().join("ws");
    std::fs::create_dir_all(&ws)?;

    let cli = Cli::try_parse_from([
        "darkhorse",
        "-p",
        "say hi",
        "--project",
        ws.to_str().ok_or("bad path")?,
        "--provider",
        "mock",
        "--output-format",
        "stream-json",
        "--approval-mode",
        "auto-read-only",
    ])?;
    assert_eq!(cli.prompt.as_deref(), Some("say hi"));
    assert_eq!(cli.output_format, OutputFormatArg::StreamJson);
    assert_eq!(cli.approval_mode, ApprovalModeArg::AutoReadOnly);

    for format in [
        OutputFormatArg::Text,
        OutputFormatArg::Json,
        OutputFormatArg::StreamJson,
    ] {
        let buf = Arc::new(Mutex::new(Vec::<u8>::new()));
        let opts = HeadlessOptions {
            prompt: "hello headless".to_owned(),
            project: ws.clone(),
            profile: None,
            provider: Some(ProviderArg::Mock),
            model: Some("mock-v1".to_owned()),
            output_format: format,
            max_turns: Some(4),
            approval_mode: ApprovalModeArg::Fail,
        };
        let code = execute_headless(&opts, &paths, Arc::clone(&buf)).await?;
        assert_eq!(code, EXIT_SUCCESS);
        let text = String::from_utf8(buf.lock().map_err(|_| "lock")?.clone())?;
        match format {
            OutputFormatArg::Text => assert_ne!(text.trim(), ""),
            OutputFormatArg::Json => {
                let parsed: serde_json::Value = serde_json::from_str(&text)?;
                assert_eq!(
                    parsed.get("status").and_then(|v| v.as_str()),
                    Some("completed")
                );
                assert!(parsed.get("thread_id").is_some());
                assert!(parsed.get("usage").is_some());
            }
            OutputFormatArg::StreamJson => {
                let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
                assert_ne!(lines.len(), 0);
                for line in lines {
                    let _: serde_json::Value = serde_json::from_str(line)?;
                }
            }
        }
    }

    Ok(())
}

#[tokio::test]
async fn profiles_setup_wizard_and_cron_schedules_are_isolated()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let paths = CliPaths::resolve(Some(dir.path().join("cfg")))?;
    let mut out = Vec::new();

    execute_profile(
        &ProfileCommands::Create {
            name: "work".to_owned(),
        },
        &paths,
        &mut out,
    )?;
    execute_profile(
        &ProfileCommands::Use {
            name: "work".to_owned(),
        },
        &paths,
        &mut out,
    )?;

    execute_setup(
        &SetupArgs {
            profile: Some("work".to_owned()),
            non_interactive: true,
            provider: Some("anthropic".to_owned()),
            api_key: Some("sk-ant-test-secret".to_owned()),
            base_url: None,
            default_model: Some("claude-sonnet-4-20250514".to_owned()),
            fast_model: Some("claude-3-5-haiku-latest".to_owned()),
            daily_max_tokens: Some(100_000),
            daily_max_usd: Some(5.0),
            skip_smoke_check: false,
        },
        &paths,
        &mut out,
    )
    .await?;

    let mgr = ProfileManager::new(paths.config_dir().to_path_buf());
    let work = mgr.resolve_profile(Some("work"))?;
    let cfg_raw = std::fs::read_to_string(work.config_toml())?;
    assert!(!cfg_raw.contains("sk-ant-test-secret"));
    let secrets = work.load_env_secrets()?;
    assert_eq!(
        secrets.get("ANTHROPIC_API_KEY").map(String::as_str),
        Some("sk-ant-test-secret")
    );

    let cron = CronSchedule::parse("*/15 9 * * 1-5")?;
    let base = Utc
        .with_ymd_and_hms(2026, 12, 14, 9, 0, 0)
        .single()
        .ok_or("dt")?;
    let next = cron.next_fire_after(base).ok_or("no next fire")?;
    assert_eq!(
        next.format("%Y-%m-%d %H:%M").to_string(),
        "2026-12-14 09:15"
    );
    assert!(CronSchedule::parse("bad cron").is_err());

    execute_schedule(
        &ScheduleCommands::Add {
            name: "morning-audit".to_owned(),
            cron: "0 9 * * 1-5".to_owned(),
            prompt: "Summarize overnight changes".to_owned(),
            project: None,
            target: ScheduleTargetArg::Thread,
        },
        Some("work"),
        &paths,
        &mut out,
    )
    .await?;

    let mut list_out = Vec::new();
    execute_schedule(
        &ScheduleCommands::List { project: None },
        Some("work"),
        &paths,
        &mut list_out,
    )
    .await?;
    assert!(String::from_utf8(list_out)?.contains("morning-audit"));

    Ok(())
}
