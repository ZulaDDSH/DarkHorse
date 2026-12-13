use agent_core::{CoreError, Tool};
use agent_protocol::ApprovalKind;
use agent_tools::ShellExecTool;
use serde_json::json;
use tempfile::TempDir;

use crate::common::make_ctx;

#[tokio::test]
async fn shell_exec_captures_output_truncates_and_enforces_timeout() {
    let tmp = TempDir::new().unwrap();
    let ctx = make_ctx(tmp.path());
    let shell = ShellExecTool::new();
    assert_eq!(shell.approval_kind(), Some(ApprovalKind::ShellCommand));

    let env = shell
        .execute(json!({ "command": "echo darkhorse-ok" }), &ctx)
        .await
        .unwrap();
    assert_eq!(env.exit_code, Some(0));
    assert!(env.stdout.contains("darkhorse-ok"));
    assert!(!env.truncated);

    #[cfg(windows)]
    let big_cmd = "for /L %i in (1,1,60) do @echo line-%i-payload-data";
    #[cfg(not(windows))]
    let big_cmd = "for i in $(seq 1 60); do echo line-$i-payload-data; done";

    let trunc_env = shell
        .execute(
            json!({
                "command": big_cmd,
                "max_lines": 6,
                "max_bytes": 180
            }),
            &ctx,
        )
        .await
        .unwrap();
    assert_eq!(trunc_env.exit_code, Some(0));
    assert!(trunc_env.truncated);
    assert!(trunc_env.stdout.contains("omitted"));

    #[cfg(windows)]
    let sleep_cmd = "ping -n 6 127.0.0.1 >nul";
    #[cfg(not(windows))]
    let sleep_cmd = "sleep 5";

    let err = shell
        .execute(json!({ "command": sleep_cmd, "timeout_ms": 150 }), &ctx)
        .await
        .unwrap_err();
    assert!(
        matches!(err, CoreError::Timeout(_)),
        "expected CoreError::Timeout, got: {err:?}"
    );
}
