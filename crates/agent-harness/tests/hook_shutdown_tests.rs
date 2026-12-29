#![cfg(unix)]

use std::time::Duration;

use agent_harness::run_lifecycle_hooks;
use agent_protocol::{HookDefinition, HookEvent, HookFailurePolicy};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn termination_sweep_reaches_a_running_hook() -> Result<(), Box<dyn std::error::Error>> {
    let workspace = tempfile::tempdir()?;
    let started = workspace.path().join("started");
    let hooks = vec![HookDefinition {
        name: "slow".to_owned(),
        event: HookEvent::PostToolUse,
        tool_glob: "*".to_owned(),
        path_glob: None,
        command: "sh".to_owned(),
        args: vec!["-c".to_owned(), ": > started; sleep 60".to_owned()],
        timeout_ms: 60_000,
        on_failure: HookFailurePolicy::Warn,
        enabled: true,
    }];
    let root = workspace.path().to_path_buf();
    let run = tokio::spawn(async move {
        let args = serde_json::json!({});
        run_lifecycle_hooks(
            &hooks,
            HookEvent::PostToolUse,
            "shell_exec",
            &args,
            &root,
            None,
        )
        .await
    });

    tokio::time::timeout(Duration::from_secs(10), async {
        while !started.exists() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await?;
    agent_tools::kill_tracked_process_trees();

    let outcome = tokio::time::timeout(Duration::from_secs(20), run).await???;
    assert_eq!(outcome.records.len(), 1);
    Ok(())
}
