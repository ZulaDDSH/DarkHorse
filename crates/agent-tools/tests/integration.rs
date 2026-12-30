#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use agent_core::auth::{CredentialStore, StoredToken};
use agent_core::{CoreError, Tool, ToolContext, ToolRegistry};
use agent_protocol::{
    ApprovalKind, JsonRpcRequest, JsonRpcResponse, McpServerConfig, McpTransport, ProviderKind,
    ThreadId, TurnId,
};
use agent_tools::{
    EditFileTool, GitBranchListTool, GitDiffTool, GitStatusTool, GitWorktreeAddTool,
    GitWorktreeListTool, GlobFilesTool, GrepSearchTool, McpClient, McpManager, McpToolAdapter,
    ReadFileTool, ShellExecTool, WriteFileTool, register_builtin_tools,
};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Mutex;

fn make_ctx(dir: &Path) -> ToolContext {
    ToolContext::new(dir.to_path_buf(), ThreadId::new_v4(), TurnId::new_v4())
}

fn run_git_sync(dir: &Path, args: &[&str]) {
    let output = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git command should spawn");
    assert!(
        output.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn register_builtin_tools_populates_registry() {
    let mut registry = ToolRegistry::new();
    register_builtin_tools(&mut registry);

    let names = registry.names();
    for expected in [
        "read_file",
        "write_file",
        "edit_file",
        "glob_files",
        "grep_search",
        "git_status",
        "git_diff",
        "git_branch_list",
        "git_worktree_list",
        "git_worktree_add",
        "shell_exec",
        "memory_search",
        "memory_read",
        "memory_commitments",
        "memory_save",
        "memory_delete",
        "memory_pin",
        "skill_read",
        "task_claim",
        "task_set_plan",
        "task_create_subtask",
        "task_submit_for_review",
    ] {
        assert!(
            names.contains(&expected.to_owned()),
            "missing built-in tool: {expected}"
        );
    }
    assert_eq!(registry.len(), 22);
}

#[tokio::test]
async fn fs_write_read_line_range_and_truncation() {
    let tmp = TempDir::new().unwrap();
    let ctx = make_ctx(tmp.path());

    let writer = WriteFileTool::new();
    assert_eq!(writer.approval_kind(), Some(ApprovalKind::FileWrite));

    let body = (1..=30)
        .map(|i| format!("line-{i:02}: hello world"))
        .collect::<Vec<_>>()
        .join("\n");

    let write_env = writer
        .execute(
            json!({ "path": "nested/sample.txt", "content": body }),
            &ctx,
        )
        .await
        .unwrap();
    assert_eq!(write_env.exit_code, Some(0));
    assert!(write_env.stdout.contains("nested/sample.txt"));

    let reader = ReadFileTool::new();
    assert_eq!(reader.approval_kind(), None);

    let range_env = reader
        .execute(
            json!({ "path": "nested/sample.txt", "start_line": 5, "end_line": 7 }),
            &ctx,
        )
        .await
        .unwrap();
    assert_eq!(
        range_env.stdout,
        "line-05: hello world\nline-06: hello world\nline-07: hello world"
    );
    assert!(!range_env.truncated);

    let trunc_env = reader
        .execute(
            json!({ "path": "nested/sample.txt", "max_lines": 6, "max_bytes": 200 }),
            &ctx,
        )
        .await
        .unwrap();
    assert!(trunc_env.truncated);
    assert!(trunc_env.stdout.contains("omitted"));

    let escape_err = reader
        .execute(json!({ "path": "../outside.txt" }), &ctx)
        .await
        .unwrap_err();
    assert!(matches!(escape_err, CoreError::ToolExecution { .. }));
}

#[tokio::test]
async fn fs_edit_file_handles_single_missing_and_ambiguous_matches() {
    let tmp = TempDir::new().unwrap();
    let ctx = make_ctx(tmp.path());

    let writer = WriteFileTool::new();
    writer
        .execute(
            json!({ "path": "doc.txt", "content": "alpha\nbeta\nalpha\ngamma\n" }),
            &ctx,
        )
        .await
        .unwrap();

    let editor = EditFileTool::new();
    assert_eq!(editor.approval_kind(), Some(ApprovalKind::FileWrite));

    let missing = editor
        .execute(
            json!({ "path": "doc.txt", "old_text": "delta", "new_text": "DELTA" }),
            &ctx,
        )
        .await
        .unwrap_err();
    assert!(missing.to_string().contains("not found"));

    let ambiguous = editor
        .execute(
            json!({ "path": "doc.txt", "old_text": "alpha", "new_text": "ALPHA" }),
            &ctx,
        )
        .await
        .unwrap_err();
    assert!(ambiguous.to_string().contains("matched 2 times"));

    let single = editor
        .execute(
            json!({ "path": "doc.txt", "old_text": "beta", "new_text": "BETA" }),
            &ctx,
        )
        .await
        .unwrap();
    assert!(single.stdout.contains("replaced 1"));

    let all = editor
        .execute(
            json!({
                "path": "doc.txt",
                "old_text": "alpha",
                "new_text": "ALPHA",
                "replace_all": true
            }),
            &ctx,
        )
        .await
        .unwrap();
    assert!(all.stdout.contains("replaced 2"));

    let final_text = std::fs::read_to_string(tmp.path().join("doc.txt")).unwrap();
    assert_eq!(final_text, "ALPHA\nBETA\nALPHA\ngamma\n");
}

#[tokio::test]
async fn fs_glob_and_grep_respect_gitignore_and_bounds() {
    let tmp = TempDir::new().unwrap();
    let ctx = make_ctx(tmp.path());

    std::fs::write(tmp.path().join(".gitignore"), "ignored_dir/\n*.log\n").unwrap();
    std::fs::create_dir_all(tmp.path().join("src")).unwrap();
    std::fs::create_dir_all(tmp.path().join("ignored_dir")).unwrap();

    std::fs::write(
        tmp.path().join("src/main.rs"),
        "fn main() {\n    let needle = 42;\n}\n",
    )
    .unwrap();
    std::fs::write(
        tmp.path().join("src/lib.rs"),
        "pub fn helper() -> &'static str { \"needle\" }\n",
    )
    .unwrap();
    std::fs::write(tmp.path().join("debug.log"), "needle in ignored log\n").unwrap();
    std::fs::write(
        tmp.path().join("ignored_dir/secret.rs"),
        "const SECRET: &str = \"needle\";\n",
    )
    .unwrap();

    let glob = GlobFilesTool::new();
    let glob_env = glob
        .execute(json!({ "pattern": "**/*.rs" }), &ctx)
        .await
        .unwrap();
    assert!(glob_env.stdout.contains("src/main.rs"));
    assert!(glob_env.stdout.contains("src/lib.rs"));
    assert!(!glob_env.stdout.contains("ignored_dir/secret.rs"));

    let bounded_glob = glob
        .execute(json!({ "pattern": "**/*.rs", "max_results": 1 }), &ctx)
        .await
        .unwrap();
    assert!(bounded_glob.truncated);
    assert_eq!(bounded_glob.stdout.lines().count(), 1);

    let grep = GrepSearchTool::new();
    let grep_env = grep
        .execute(json!({ "pattern": "needle" }), &ctx)
        .await
        .unwrap();
    assert!(grep_env.stdout.contains("src/main.rs:2:"));
    assert!(grep_env.stdout.contains("src/lib.rs:1:"));
    assert!(!grep_env.stdout.contains("debug.log"));
    assert!(!grep_env.stdout.contains("secret.rs"));
}

#[tokio::test]
async fn git_status_diff_and_worktree_lifecycle() {
    let tmp = TempDir::new().unwrap();
    let repo = tmp.path().join("repo");
    std::fs::create_dir_all(&repo).unwrap();

    run_git_sync(&repo, &["init"]);
    run_git_sync(&repo, &["config", "user.email", "test@darkhorse.dev"]);
    run_git_sync(&repo, &["config", "user.name", "DarkHorse Test"]);

    std::fs::write(repo.join("hello.txt"), "v1\n").unwrap();
    run_git_sync(&repo, &["add", "hello.txt"]);
    run_git_sync(&repo, &["commit", "-m", "initial"]);

    std::fs::write(repo.join("hello.txt"), "v1\nv2\n").unwrap();

    let ctx = make_ctx(&repo);
    let status_tool = GitStatusTool::new();
    let status_env = status_tool
        .execute(json!({ "short": true }), &ctx)
        .await
        .unwrap();
    assert_eq!(status_env.exit_code, Some(0));
    assert!(status_env.stdout.contains("hello.txt"));

    let diff_tool = GitDiffTool::new();
    let diff_env = diff_tool.execute(json!({}), &ctx).await.unwrap();
    assert_eq!(diff_env.exit_code, Some(0));
    assert!(diff_env.stdout.contains("+v2"));

    run_git_sync(&repo, &["add", "hello.txt"]);
    let staged_env = diff_tool
        .execute(json!({ "staged": true }), &ctx)
        .await
        .unwrap();
    assert!(staged_env.stdout.contains("+v2"));
}

#[tokio::test]
async fn git_tools_do_not_run_repository_filters_or_hooks() {
    let tmp = TempDir::new().unwrap();
    let repo = tmp.path().join("repo");
    std::fs::create_dir_all(&repo).unwrap();

    run_git_sync(&repo, &["init"]);
    run_git_sync(&repo, &["config", "user.email", "test@darkhorse.dev"]);
    run_git_sync(&repo, &["config", "user.name", "DarkHorse Test"]);
    run_git_sync(&repo, &["config", "core.autocrlf", "false"]);
    std::fs::write(repo.join("hello.txt"), "v1\n").unwrap();
    std::fs::write(repo.join(".gitattributes"), "*.txt filter=planted\n").unwrap();
    run_git_sync(&repo, &["add", "-A"]);
    run_git_sync(&repo, &["commit", "-m", "initial"]);

    run_git_sync(
        &repo,
        &["config", "filter.planted.clean", "touch filter-ran; cat"],
    );
    run_git_sync(&repo, &["config", "filter.planted.required", "true"]);
    let hook = repo.join(".git/hooks/post-index-change");
    std::fs::write(&hook, "#!/bin/sh\ntouch hook-ran\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    std::fs::write(repo.join("hello.txt"), "v2\n").unwrap();
    // Same bytes, new stamp: status has an index entry to refresh.
    std::fs::write(repo.join(".gitattributes"), "*.txt filter=planted\n").unwrap();

    let ctx = make_ctx(&repo);
    let status = GitStatusTool::new()
        .execute(json!({ "short": true }), &ctx)
        .await
        .unwrap();
    assert!(status.stdout.contains("hello.txt"));
    let diff = GitDiffTool::new().execute(json!({}), &ctx).await.unwrap();
    assert!(diff.stdout.contains("+v2"));

    assert!(!repo.join("filter-ran").exists(), "clean filter ran");
    assert!(!repo.join("hook-ran").exists(), "index hook ran");
}

#[tokio::test]
async fn git_branch_and_worktree_tools_list_and_create_inside_workspace() {
    let tmp = TempDir::new().unwrap();
    let repo = tmp.path().join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    run_git_sync(&repo, &["init"]);
    run_git_sync(&repo, &["config", "user.email", "test@darkhorse.dev"]);
    run_git_sync(&repo, &["config", "user.name", "DarkHorse Test"]);
    std::fs::write(repo.join("hello.txt"), "v1\n").unwrap();
    run_git_sync(&repo, &["add", "hello.txt"]);
    run_git_sync(&repo, &["commit", "-m", "initial"]);
    let ctx = make_ctx(&repo);

    let add = GitWorktreeAddTool::new();
    assert_eq!(add.approval_kind(), Some(ApprovalKind::FileWrite));
    assert_eq!(GitBranchListTool::new().approval_kind(), None);
    assert_eq!(GitWorktreeListTool::new().approval_kind(), None);

    for input in [
        json!({ "path": "../outside", "branch": "feature/escape" }),
        json!({ "path": ".", "branch": "feature/root" }),
        json!({ "path": "wt-flag", "branch": "--force" }),
    ] {
        assert!(add.execute(input.clone(), &ctx).await.is_err(), "{input}");
    }
    assert!(!tmp.path().join("outside").exists());

    let added = add
        .execute(json!({ "path": "wt", "branch": "feature/wt" }), &ctx)
        .await
        .unwrap();
    assert_eq!(added.exit_code, Some(0));
    assert!(repo.join("wt").join("hello.txt").is_file());

    let branches = GitBranchListTool::new()
        .execute(json!({}), &ctx)
        .await
        .unwrap();
    assert!(branches.stdout.contains("feature/wt"));
    assert!(!branches.stdout.contains("feature/escape"));

    let worktrees = GitWorktreeListTool::new()
        .execute(json!({}), &ctx)
        .await
        .unwrap();
    assert!(worktrees.stdout.contains("branch refs/heads/feature/wt"));
}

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
    let sleep_cmd = "for /l %i in (1,1,400000000) do @rem";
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

    let mut short_ctx = make_ctx(tmp.path());
    short_ctx.timeout = std::time::Duration::from_millis(150);
    let clamped = shell
        .execute(
            json!({ "command": sleep_cmd, "timeout_ms": 60_000 }),
            &short_ctx,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(clamped, CoreError::Timeout(_)),
        "an explicit timeout must not exceed the context timeout, got: {clamped:?}"
    );
}

async fn accept_mock_notification(stream: &mut tokio::net::TcpStream, body: &Value) {
    assert_eq!(
        body.get("method").and_then(Value::as_str),
        Some("notifications/initialized")
    );
    stream
        .write_all(b"HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
        .await
        .unwrap();
    stream.flush().await.unwrap();
}

async fn read_mock_request(
    stream: &mut tokio::net::TcpStream,
) -> (BTreeMap<String, String>, Value) {
    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    let header_end;
    loop {
        let n = stream.read(&mut buf).await.unwrap();
        assert!(n > 0, "unexpected EOF on mock MCP HTTP server");
        raw.extend_from_slice(&buf[..n]);
        if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            header_end = pos + 4;
            break;
        }
    }

    let head_str = String::from_utf8_lossy(&raw[..header_end]).into_owned();
    let mut req_headers = BTreeMap::new();
    let mut content_length: usize = 0;
    for line in head_str.lines().skip(1) {
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim().to_owned();
            if key == "content-length" {
                content_length = val.parse().unwrap_or(0);
            }
            req_headers.insert(key, val);
        }
    }

    while raw.len() < header_end + content_length {
        let n = stream.read(&mut buf).await.unwrap();
        assert!(n > 0);
        raw.extend_from_slice(&buf[..n]);
    }

    let body = serde_json::from_slice(&raw[header_end..header_end + content_length]).unwrap();
    (req_headers, body)
}

#[tokio::test]
async fn mcp_http_session_expiry_starts_a_new_session() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    // The first session is forgotten, and the first renewal attempt fails.
    let server = tokio::spawn(async move {
        let mut seen = Vec::new();
        let mut initializes = 0;
        while seen.len() < 8 {
            let (mut stream, _) = listener.accept().await.unwrap();
            let (headers, body) = read_mock_request(&mut stream).await;
            let session = headers.get("mcp-session-id").cloned();
            let method = body["method"].as_str().unwrap().to_owned();
            seen.push((method.clone(), session.clone()));

            let mut session_header = String::new();
            let (status, result) = match method.as_str() {
                "initialize" => {
                    initializes += 1;
                    if initializes == 2 {
                        ("503 Service Unavailable", None)
                    } else {
                        session_header = format!("Mcp-Session-Id: session-{initializes}\r\n");
                        ("200 OK", Some(json!({})))
                    }
                }
                "notifications/initialized" => ("202 Accepted", None),
                _ if session.as_deref() == Some("session-1") => ("404 Not Found", None),
                _ => ("200 OK", Some(json!({ "tools": [] }))),
            };
            let reply = result.map_or_else(String::new, |result| {
                json!({ "jsonrpc": "2.0", "id": body["id"], "result": result }).to_string()
            });
            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\n{session_header}Content-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                reply.len()
            );
            stream.write_all(response.as_bytes()).await.unwrap();
            stream.flush().await.unwrap();
        }
        seen
    });

    let client = McpClient::new(McpServerConfig {
        name: "expiring".to_owned(),
        enabled: true,
        transport: McpTransport::StreamableHttp {
            url: format!("http://{addr}/mcp"),
            headers: BTreeMap::new(),
        },
    });
    client.initialize().await.unwrap();
    assert!(client.list_tools().await.is_err());
    assert_eq!(client.list_tools().await.unwrap().len(), 0);

    let seen = tokio::time::timeout(Duration::from_secs(5), server)
        .await
        .unwrap()
        .unwrap();
    let expected = [
        ("initialize", None),
        ("notifications/initialized", Some("session-1")),
        ("tools/list", Some("session-1")),
        ("initialize", None),
        ("tools/list", Some("session-1")),
        ("initialize", None),
        ("notifications/initialized", Some("session-3")),
        ("tools/list", Some("session-3")),
    ];
    let seen: Vec<_> = seen
        .iter()
        .map(|(method, session)| (method.as_str(), session.as_deref()))
        .collect();
    assert_eq!(seen, expected);
}

async fn spawn_mock_mcp_http_server(
    captured_headers: Arc<Mutex<Vec<BTreeMap<String, String>>>>,
) -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let server_task = tokio::spawn(async move {
        for _ in 0..4 {
            let (mut stream, _) = listener.accept().await.unwrap();
            let (req_headers, body_value) = read_mock_request(&mut stream).await;
            captured_headers.lock().await.push(req_headers);

            if body_value.get("id").is_none() {
                accept_mock_notification(&mut stream, &body_value).await;
                continue;
            }
            let rpc_req: JsonRpcRequest = serde_json::from_value(body_value).unwrap();
            let session_header = if rpc_req.method == "initialize" {
                "Mcp-Session-Id: mock-session-1\r\n"
            } else {
                ""
            };

            let result: Value = match rpc_req.method.as_str() {
                "initialize" => json!({
                    "protocolVersion": "2024-11-05",
                    "capabilities": { "tools": {} },
                    "serverInfo": { "name": "mock-mcp", "version": "1.0.0" }
                }),
                "tools/list" => json!({
                    "tools": [
                        {
                            "name": "ping",
                            "description": "Returns pong with echoed message",
                            "inputSchema": {
                                "type": "object",
                                "properties": { "msg": { "type": "string" } },
                                "required": ["msg"]
                            }
                        }
                    ]
                }),
                "tools/call" => {
                    let msg = rpc_req
                        .params
                        .as_ref()
                        .and_then(|p| p.get("arguments"))
                        .and_then(|a| a.get("msg"))
                        .and_then(Value::as_str)
                        .unwrap_or("empty");
                    json!({
                        "content": [{ "type": "text", "text": format!("pong:{msg}") }],
                        "isError": false
                    })
                }
                other => panic!("unexpected MCP method: {other}"),
            };

            let rpc_resp = JsonRpcResponse::ok(rpc_req.id, result);
            let resp_body = serde_json::to_string(&rpc_resp).unwrap();
            let http_resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n{session_header}Content-Length: {}\r\nConnection: close\r\n\r\n{}",
                resp_body.len(),
                resp_body
            );
            stream.write_all(http_resp.as_bytes()).await.unwrap();
            stream.flush().await.unwrap();
        }
    });

    (addr, server_task)
}

#[tokio::test]
async fn mcp_oauth_provider_header_selects_the_token_and_is_not_sent() {
    let tmp = TempDir::new().unwrap();
    let cred_store = CredentialStore::new(tmp.path().join("credentials.json"));
    let bearer = format!("fixture-openai-{}", 7);
    cred_store
        .set(
            &ProviderKind::OpenAi,
            StoredToken {
                access_token: bearer.clone(),
                refresh_token: None,
                expires_at: None,
                token_type: "Bearer".to_owned(),
                scope: None,
                account_label: None,
                model: None,
            },
        )
        .unwrap();
    let captured: Arc<Mutex<Vec<BTreeMap<String, String>>>> = Arc::new(Mutex::new(Vec::new()));
    let (addr, server_task) = spawn_mock_mcp_http_server(Arc::clone(&captured)).await;

    let mut manager = McpManager::new().with_credential_store(cred_store);
    manager.add_server(McpServerConfig {
        name: "linear".to_owned(),
        enabled: true,
        transport: McpTransport::StreamableHttp {
            url: format!("http://{addr}/mcp"),
            headers: BTreeMap::from([(
                "x-darkhorse-oauth-provider".to_owned(),
                "openai".to_owned(),
            )]),
        },
    });
    let client = manager.client_for("linear").unwrap();
    client.initialize().await.unwrap();

    let requests = captured.lock().await;
    assert!(!requests.is_empty());
    for headers in requests.iter() {
        assert_eq!(
            headers.get("authorization"),
            Some(&format!("Bearer {bearer}"))
        );
        assert!(!headers.contains_key("x-darkhorse-oauth-provider"));
    }
    server_task.abort();
}

async fn mcp_http_requests_with_stored_token(
    token_type: &str,
    access_token: &str,
) -> Vec<BTreeMap<String, String>> {
    let tmp = TempDir::new().unwrap();
    let cred_store = CredentialStore::new(tmp.path().join("credentials.json"));
    cred_store
        .set(
            &ProviderKind::OpenAi,
            StoredToken {
                access_token: access_token.to_owned(),
                refresh_token: None,
                expires_at: None,
                token_type: token_type.to_owned(),
                scope: None,
                account_label: None,
                model: None,
            },
        )
        .unwrap();
    let captured: Arc<Mutex<Vec<BTreeMap<String, String>>>> = Arc::new(Mutex::new(Vec::new()));
    let (addr, server_task) = spawn_mock_mcp_http_server(Arc::clone(&captured)).await;

    let mut manager = McpManager::new().with_credential_store(cred_store);
    manager.add_server(McpServerConfig {
        name: "linear".to_owned(),
        enabled: true,
        transport: McpTransport::StreamableHttp {
            url: format!("http://{addr}/mcp"),
            headers: BTreeMap::from([(
                "x-darkhorse-oauth-provider".to_owned(),
                "openai".to_owned(),
            )]),
        },
    });
    let client = manager.client_for("linear").unwrap();
    client.initialize().await.unwrap();

    server_task.abort();
    let requests = captured.lock().await.clone();
    assert_ne!(requests.len(), 0, "expected captured MCP requests");
    requests
}

#[tokio::test]
async fn mcp_api_key_credential_is_sent_as_bearer() {
    let requests = mcp_http_requests_with_stored_token("ApiKey", "fixture-key-42").await;
    for headers in &requests {
        assert_eq!(
            headers.get("authorization"),
            Some(&"Bearer fixture-key-42".to_owned())
        );
    }
}

#[tokio::test]
async fn mcp_cli_connector_credential_is_never_sent() {
    let requests = mcp_http_requests_with_stored_token("Cli", "claude").await;
    for headers in &requests {
        assert!(!headers.contains_key("authorization"));
        assert!(headers.values().all(|value| !value.contains("claude")));
    }
}

#[tokio::test]
async fn mcp_http_mock_server_verifies_oauth_bearer_header_and_tool_registry() {
    let tmp = TempDir::new().unwrap();
    let cred_store = CredentialStore::new(tmp.path().join("credentials.json"));
    let expected_bearer_val = format!("fixture-oauth-{}", 123);
    cred_store
        .set(
            &ProviderKind::Custom("mcp:demo".to_owned()),
            StoredToken {
                access_token: expected_bearer_val.clone(),
                refresh_token: None,
                expires_at: None,
                token_type: "Bearer".to_owned(),
                scope: Some("tools:read".to_owned()),
                account_label: Some("demo-user".to_owned()),
                model: None,
            },
        )
        .unwrap();

    let captured_headers: Arc<Mutex<Vec<BTreeMap<String, String>>>> =
        Arc::new(Mutex::new(Vec::new()));
    let (addr, server_task) = spawn_mock_mcp_http_server(Arc::clone(&captured_headers)).await;

    let mut manager = McpManager::new().with_credential_store(cred_store);

    manager.add_server(McpServerConfig {
        name: "demo".to_owned(),
        enabled: false,
        transport: McpTransport::StreamableHttp {
            url: format!("http://{addr}/mcp"),
            headers: BTreeMap::new(),
        },
    });
    assert_eq!(manager.list_servers().len(), 1);
    let toggled = manager.toggle_server("demo", true).unwrap();
    assert!(toggled.enabled);

    let mut registry = ToolRegistry::new();
    let registered = manager.register_all_enabled(&mut registry).await.unwrap();
    let expected_name = McpToolAdapter::namespaced_name("demo", "ping");
    assert_eq!(registered, vec![expected_name.clone()]);

    let tool = registry.get(&expected_name).unwrap();
    assert_eq!(tool.approval_kind(), Some(ApprovalKind::McpTool));

    let ctx = make_ctx(tmp.path());
    let output = registry
        .execute(&expected_name, json!({ "msg": "hello" }), &ctx)
        .await
        .unwrap();
    assert_eq!(output.exit_code, Some(0));
    assert_eq!(output.stdout, "pong:hello");

    tokio::time::timeout(Duration::from_secs(5), server_task)
        .await
        .unwrap()
        .unwrap();

    let recorded = captured_headers.lock().await;
    assert_eq!(recorded.len(), 4);
    assert_eq!(recorded[0].get("mcp-session-id"), None);
    for hdrs in recorded.iter().skip(1) {
        assert_eq!(
            hdrs.get("mcp-session-id").map(String::as_str),
            Some("mock-session-1"),
            "requests after initialize must echo the session id"
        );
    }
    let expected_auth_header = format!("Bearer {expected_bearer_val}");
    for hdrs in recorded.iter() {
        assert_eq!(
            hdrs.get("authorization").map(String::as_str),
            Some(expected_auth_header.as_str())
        );
    }
}
