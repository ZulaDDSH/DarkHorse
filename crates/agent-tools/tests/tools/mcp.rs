use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use agent_core::ToolRegistry;
use agent_core::auth::{CredentialStore, StoredToken};
use agent_protocol::{
    ApprovalKind, JsonRpcRequest, JsonRpcResponse, McpServerConfig, McpTransport, ProviderKind,
};
use agent_tools::{McpManager, McpToolAdapter};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Mutex;

use crate::common::make_ctx;

async fn spawn_mock_mcp_http_server(
    captured_headers: Arc<Mutex<Vec<BTreeMap<String, String>>>>,
) -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let server_task = tokio::spawn(async move {
        for _ in 0..3 {
            let (mut stream, _) = listener.accept().await.unwrap();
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

            captured_headers.lock().await.push(req_headers);

            let body_bytes = &raw[header_end..header_end + content_length];
            let rpc_req: JsonRpcRequest = serde_json::from_slice(body_bytes).unwrap();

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
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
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

    let mut cli_headers = BTreeMap::new();
    cli_headers.insert("X-DarkHorse-Cli".to_owned(), "enabled".to_owned());

    let mut manager = McpManager::new()
        .with_credential_store(cred_store)
        .with_cli_headers(cli_headers);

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
    assert_eq!(recorded.len(), 3);
    let expected_auth_header = format!("Bearer {expected_bearer_val}");
    for hdrs in recorded.iter() {
        assert_eq!(
            hdrs.get("authorization").map(String::as_str),
            Some(expected_auth_header.as_str())
        );
        assert_eq!(
            hdrs.get("x-darkhorse-cli").map(String::as_str),
            Some("enabled")
        );
    }
}
