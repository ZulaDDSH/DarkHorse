use std::collections::BTreeMap;
use std::fs;
use std::sync::Arc;

use agent_core::{ContextCompactor, JsonlSessionStore, MockProvider, ToolRegistry};
use agent_harness::{ApprovalBroker, HarnessConfig, HarnessRuntime, PolicyEngine, SandboxPolicy};
use agent_protocol::methods::names;
use agent_protocol::{JsonRpcRequest, RequestId};
use serde_json::json;
use tempfile::tempdir;

use crate::common::TestResult;

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn connector_and_mcp_management_rpcs_persist_and_validate() -> TestResult {
    let dir = tempdir()?;
    let workspace = dir.path().join("ws");
    fs::create_dir_all(&workspace)?;

    let cred_store = agent_core::CredentialStore::new(dir.path().join("credentials.json"));
    let resolver = Arc::new(
        agent_core::AuthResolver::new(cred_store.clone(), agent_core::AuthOverrides::default())
            .with_env_override(BTreeMap::new()),
    );
    let policy = Arc::new(PolicyEngine::new(SandboxPolicy::workspace_default(
        workspace.clone(),
    ))?);
    let runtime = Arc::new(
        HarnessRuntime::new(
            Arc::new(MockProvider::new(Vec::new())),
            Arc::new(ToolRegistry::new()),
            policy,
            Arc::new(ApprovalBroker::default()),
            JsonlSessionStore::new(dir.path().join("sessions")),
            ContextCompactor::new(64_000, 4),
            HarnessConfig::new(workspace, "mock-model"),
        )
        .with_auth_resolver(resolver),
    );

    let fixture_val = format!("fixture-key-{}", 77);
    let cfg_req = JsonRpcRequest::new(
        RequestId::new("c1"),
        names::CONNECTOR_CONFIGURE,
        Some(json!({
            "provider": { "kind": "anthropic" },
            "auth_mode": "api_key",
            "api_key": fixture_val
        })),
    );
    let cfg_resp = agent_harness::dispatch_request(&runtime, cfg_req);
    assert!(!cfg_resp.is_error());
    assert!(
        cred_store
            .get(&agent_protocol::ProviderKind::Anthropic)?
            .is_some()
    );

    let logout_req = JsonRpcRequest::new(
        RequestId::new("c2"),
        names::CONNECTOR_LOGOUT,
        Some(json!({ "provider": { "kind": "anthropic" } })),
    );
    let logout_resp = agent_harness::dispatch_request(&runtime, logout_req);
    assert!(!logout_resp.is_error());
    assert!(
        cred_store
            .get(&agent_protocol::ProviderKind::Anthropic)?
            .is_none()
    );

    let oauth_missing = JsonRpcRequest::new(
        RequestId::new("c3"),
        names::CONNECTOR_OAUTH_START,
        Some(json!({ "provider": { "kind": "open_ai" } })),
    );
    let oauth_err = agent_harness::dispatch_request(&runtime, oauth_missing);
    assert!(oauth_err.is_error());

    let oauth_ok = JsonRpcRequest::new(
        RequestId::new("c4"),
        names::CONNECTOR_OAUTH_START,
        Some(json!({
            "provider": { "kind": "open_ai" },
            "client_id": "dh-desktop",
            "auth_url": "https://auth.example.com/authorize",
            "token_url": "https://auth.example.com/token",
            "scopes": ["openid"]
        })),
    );
    let oauth_resp = agent_harness::dispatch_request(&runtime, oauth_ok);
    assert!(!oauth_resp.is_error());
    let oauth_res: agent_protocol::ConnectorOAuthStartResult =
        serde_json::from_value(oauth_resp.result.ok_or("missing oauth result")?)?;
    assert!(oauth_res.auth_url.contains("code_challenge_method=S256"));
    assert_ne!(oauth_res.state, "");

    let add_req = JsonRpcRequest::new(
        RequestId::new("m1"),
        names::MCP_ADD,
        Some(json!({
            "config": {
                "name": "github",
                "enabled": true,
                "transport": {
                    "transport": "streamable_http",
                    "url": "https://mcp.example.com/gh",
                    "headers": {}
                }
            }
        })),
    );
    let add_resp = agent_harness::dispatch_request(&runtime, add_req);
    assert!(!add_resp.is_error());
    assert_eq!(runtime.list_mcp_servers(true).len(), 1);
    assert!(dir.path().join("mcp_servers.json").is_file());

    let rem_req = JsonRpcRequest::new(
        RequestId::new("m2"),
        names::MCP_REMOVE,
        Some(json!({ "name": "github" })),
    );
    let rem_resp = agent_harness::dispatch_request(&runtime, rem_req);
    assert!(!rem_resp.is_error());
    assert_eq!(runtime.list_mcp_servers(true).len(), 0);

    Ok(())
}
