use std::collections::BTreeMap;

use agent_protocol::{
    ApprovalDecision, ApprovalKind, AuthMode, ConnectorStatus, McpServerConfig, McpTransport,
    ProviderKind,
};
use serde::Serialize;
use serde::de::DeserializeOwned;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn round_trip<T>(value: &T) -> Result<T, Box<dyn std::error::Error>>
where
    T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug,
{
    let json = serde_json::to_string(value)?;
    let decoded: T = serde_json::from_str(&json)?;
    assert_eq!(&decoded, value);
    Ok(decoded)
}

#[test]
fn approval_and_connector_types_round_trip() -> TestResult {
    for kind in [
        ApprovalKind::FileWrite,
        ApprovalKind::ShellCommand,
        ApprovalKind::NetworkAccess,
        ApprovalKind::McpTool,
    ] {
        round_trip(&kind)?;
    }

    for decision in [
        ApprovalDecision::ApproveOnce,
        ApprovalDecision::ApproveForSession,
        ApprovalDecision::Deny { reason: None },
        ApprovalDecision::Deny {
            reason: Some("policy violation".to_owned()),
        },
    ] {
        round_trip(&decision)?;
    }

    let connectors = vec![
        ConnectorStatus {
            provider: ProviderKind::Anthropic,
            auth_mode: AuthMode::OAuth,
            connected: true,
            account_label: Some("personal".to_owned()),
            model: Some("claude-sonnet-4-6".to_owned()),
            error: None,
        },
        ConnectorStatus {
            provider: ProviderKind::OpenAi,
            auth_mode: AuthMode::ApiKey,
            connected: true,
            account_label: None,
            model: Some("gpt-5".to_owned()),
            error: None,
        },
        ConnectorStatus {
            provider: ProviderKind::OpenAiCompatible,
            auth_mode: AuthMode::ApiKey,
            connected: false,
            account_label: None,
            model: None,
            error: Some("missing base url".to_owned()),
        },
        ConnectorStatus {
            provider: ProviderKind::Custom("local-ollama".to_owned()),
            auth_mode: AuthMode::Cli,
            connected: true,
            account_label: None,
            model: Some("qwen2.5-coder".to_owned()),
            error: None,
        },
    ];
    for status in &connectors {
        round_trip(status)?;
    }

    let mut env = BTreeMap::new();
    env.insert("RUST_LOG".to_owned(), "info".to_owned());
    let stdio_mcp = McpServerConfig {
        name: "filesystem".to_owned(),
        enabled: true,
        transport: McpTransport::Stdio {
            command: "npx".to_owned(),
            args: vec![
                "-y".to_owned(),
                "@modelcontextprotocol/server-fs".to_owned(),
            ],
            env,
        },
    };
    round_trip(&stdio_mcp)?;

    let mut headers = BTreeMap::new();
    headers.insert("Authorization".to_owned(), "Bearer redacted".to_owned());
    let http_mcp = McpServerConfig {
        name: "linear".to_owned(),
        enabled: false,
        transport: McpTransport::StreamableHttp {
            url: "https://mcp.example.com/stream".to_owned(),
            headers,
        },
    };
    round_trip(&http_mcp)?;

    Ok(())
}
