use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use agent_tools::{ContainerBackend, ExecutionBackend, ShellExecRequest, SshBackend, ToolsError};

#[tokio::test]
async fn container_backend_builds_hardened_args_and_fails_explicitly_when_missing() {
    let backend = ContainerBackend::new("nonexistent-container-runtime-xyz", "alpine:3.20", false);
    let req = ShellExecRequest {
        command: "echo hi".to_owned(),
        workspace_dir: PathBuf::from("/tmp/ws"),
        cwd: PathBuf::from("/tmp/ws"),
        env: BTreeMap::new(),
        timeout: Duration::from_secs(5),
    };
    let args = backend.build_args(&req);
    assert!(args.contains(&"--read-only".to_owned()));
    assert!(args.contains(&"--cap-drop=ALL".to_owned()));
    assert!(args.contains(&"--pids-limit".to_owned()));
    assert!(args.contains(&"256".to_owned()));
    assert!(args.contains(&"none".to_owned()));

    let res = backend.execute(&req).await;
    assert!(matches!(res, Err(ToolsError::BackendUnavailable { .. })));
}

#[test]
fn ssh_backend_validates_configuration_and_builds_command_args()
-> Result<(), Box<dyn std::error::Error>> {
    let empty_host = SshBackend::new("", None, None, None, "/ws");
    assert!(matches!(
        empty_host,
        Err(ToolsError::BackendUnavailable { .. })
    ));

    let backend = SshBackend::new(
        "build.example.internal",
        Some("ci".to_owned()),
        Some(2222),
        Some("/home/ci/.ssh/id_ed25519".to_owned()),
        "/srv/repo",
    )?;
    let req = ShellExecRequest {
        command: "cargo test".to_owned(),
        workspace_dir: PathBuf::from("/tmp/ws"),
        cwd: PathBuf::from("/tmp/ws"),
        env: BTreeMap::new(),
        timeout: Duration::from_secs(5),
    };
    let args = backend.build_args(&req);
    assert!(args.contains(&"BatchMode=yes".to_owned()));
    assert!(args.contains(&"2222".to_owned()));
    assert!(args.contains(&"ci@build.example.internal".to_owned()));
    assert!(
        args.iter()
            .any(|a| a.contains("cd '/srv/repo' && cargo test"))
    );
    Ok(())
}
