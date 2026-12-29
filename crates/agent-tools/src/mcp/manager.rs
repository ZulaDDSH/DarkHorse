use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

use agent_core::auth::CredentialStore;
use agent_core::truncation::truncate_head_tail;
use agent_core::{CoreError, Tool, ToolContext, ToolRegistry};
use agent_protocol::{
    ApprovalKind, McpServerConfig, McpTransport, ProviderKind, ToolOutputEnvelope,
};
use async_trait::async_trait;
use reqwest::Client;
use serde_json::Value;

use crate::error::ToolsError;
use crate::fs::{DEFAULT_MAX_BYTES, DEFAULT_MAX_LINES};
use crate::mcp::client::{McpClient, McpToolInfo};

/// Configured header naming whose OAuth token a server uses; never sent.
pub const MCP_OAUTH_PROVIDER_HEADER: &str = "X-DarkHorse-OAuth-Provider";

fn take_oauth_provider(transport: &mut McpTransport) -> Option<ProviderKind> {
    let McpTransport::StreamableHttp { headers, .. } = transport else {
        return None;
    };
    let key = headers
        .keys()
        .find(|key| key.eq_ignore_ascii_case(MCP_OAUTH_PROVIDER_HEADER))?
        .clone();
    headers
        .remove(&key)
        .map(|name| ProviderKind::from_name(&name))
}

#[derive(Debug, Clone)]
pub struct McpToolAdapter {
    server_name: String,
    full_name: String,
    tool_info: McpToolInfo,
    client: Arc<McpClient>,
    max_bytes: usize,
    max_lines: usize,
}

impl McpToolAdapter {
    pub fn new(
        server_name: impl Into<String>,
        tool_info: McpToolInfo,
        client: Arc<McpClient>,
    ) -> Self {
        let server_name = server_name.into();
        let full_name = Self::namespaced_name(&server_name, &tool_info.name);
        Self {
            server_name,
            full_name,
            tool_info,
            client,
            max_bytes: DEFAULT_MAX_BYTES,
            max_lines: DEFAULT_MAX_LINES,
        }
    }

    pub fn namespaced_name(server_name: &str, tool_name: &str) -> String {
        format!("mcp__{server_name}__{tool_name}")
    }

    pub fn server_name(&self) -> &str {
        &self.server_name
    }

    pub fn remote_tool_name(&self) -> &str {
        &self.tool_info.name
    }
}

#[async_trait]
impl Tool for McpToolAdapter {
    fn name(&self) -> &str {
        &self.full_name
    }

    fn description(&self) -> &str {
        &self.tool_info.description
    }

    fn input_schema(&self) -> Value {
        self.tool_info.input_schema.clone()
    }

    fn approval_kind(&self) -> Option<ApprovalKind> {
        Some(ApprovalKind::McpTool)
    }

    async fn execute(
        &self,
        input: Value,
        _ctx: &ToolContext,
    ) -> Result<ToolOutputEnvelope, CoreError> {
        let started = Instant::now();
        let result = self
            .client
            .call_tool(&self.tool_info.name, input)
            .await
            .map_err(|err| err.into_core_error(self.name()))?;

        let rendered = result.render_text();
        let truncated = truncate_head_tail(&rendered, self.max_bytes, self.max_lines);
        let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);

        if result.is_error {
            Ok(ToolOutputEnvelope {
                exit_code: Some(1),
                duration_ms,
                truncated: truncated.truncated,
                total_bytes: truncated.total_bytes,
                total_lines: truncated.total_lines,
                stdout: String::new(),
                stderr: truncated.content,
            })
        } else {
            Ok(ToolOutputEnvelope {
                exit_code: Some(0),
                duration_ms,
                truncated: truncated.truncated,
                total_bytes: truncated.total_bytes,
                total_lines: truncated.total_lines,
                stdout: truncated.content,
                stderr: String::new(),
            })
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct McpManager {
    servers: BTreeMap<String, McpServerConfig>,
    credential_store: Option<CredentialStore>,
    cli_headers: BTreeMap<String, String>,
    http: Client,
}

impl McpManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_credential_store(mut self, store: CredentialStore) -> Self {
        self.credential_store = Some(store);
        self
    }

    pub fn with_cli_headers(mut self, headers: BTreeMap<String, String>) -> Self {
        self.cli_headers = headers;
        self
    }

    pub fn add_server(&mut self, config: McpServerConfig) {
        self.servers.insert(config.name.clone(), config);
    }

    pub fn remove_server(&mut self, name: &str) -> Option<McpServerConfig> {
        self.servers.remove(name)
    }

    pub fn get_server(&self, name: &str) -> Option<&McpServerConfig> {
        self.servers.get(name)
    }

    pub fn list_servers(&self) -> Vec<McpServerConfig> {
        self.servers.values().cloned().collect()
    }

    pub fn toggle_server(
        &mut self,
        name: &str,
        enabled: bool,
    ) -> Result<McpServerConfig, ToolsError> {
        let server = self
            .servers
            .get_mut(name)
            .ok_or_else(|| ToolsError::McpNotFound(name.to_owned()))?;
        server.enabled = enabled;
        Ok(server.clone())
    }

    pub fn client_for(&self, name: &str) -> Result<McpClient, ToolsError> {
        let mut config = self
            .servers
            .get(name)
            .cloned()
            .ok_or_else(|| ToolsError::McpNotFound(name.to_owned()))?;
        let oauth_provider = take_oauth_provider(&mut config.transport);
        let mut client = McpClient::new(config)
            .with_http_client(self.http.clone())
            .with_cli_headers(self.cli_headers.clone());
        if let Some(ref store) = self.credential_store {
            client = client.with_credential_store(store.clone());
        }
        if let Some(provider) = oauth_provider {
            client = client.with_oauth_provider(provider);
        }
        Ok(client)
    }

    pub async fn discover_and_register(
        &self,
        server_name: &str,
        registry: &mut ToolRegistry,
    ) -> Result<Vec<String>, ToolsError> {
        let client = Arc::new(self.client_for(server_name)?);
        let _ = client.initialize().await?;
        let tools = client.list_tools().await?;

        let mut registered = Vec::with_capacity(tools.len());
        for info in tools {
            let adapter = McpToolAdapter::new(server_name, info, Arc::clone(&client));
            registered.push(adapter.name().to_owned());
            registry.register(Arc::new(adapter));
        }

        Ok(registered)
    }

    pub async fn register_all_enabled(
        &self,
        registry: &mut ToolRegistry,
    ) -> Result<Vec<String>, ToolsError> {
        let enabled_names: Vec<String> = self
            .servers
            .values()
            .filter(|cfg| cfg.enabled)
            .map(|cfg| cfg.name.clone())
            .collect();

        let enabled_count = enabled_names.len();
        let mut all_registered = Vec::new();
        let mut failures = Vec::new();
        for name in enabled_names {
            match self.discover_and_register(&name, registry).await {
                Ok(mut tools) => all_registered.append(&mut tools),
                Err(err) => {
                    tracing::warn!(server = %name, error = %err, "MCP server discovery failed");
                    failures.push((name, err.to_string()));
                }
            }
        }
        if failures.is_empty() {
            return Ok(all_registered);
        }
        // Tools from the healthy servers stay registered; report every
        // failing server rather than only the first.
        let servers = failures
            .iter()
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let message = failures
            .iter()
            .map(|(name, err)| format!("{name}: {err}"))
            .collect::<Vec<_>>()
            .join("; ");
        Err(ToolsError::Mcp {
            server: servers,
            message: format!(
                "{} of {} enabled server(s) failed discovery ({} tool(s) registered from the rest): {message}",
                failures.len(),
                enabled_count,
                all_registered.len()
            ),
        })
    }
}

#[cfg(all(test, unix))]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod tests {
    use std::collections::BTreeMap;

    use agent_core::ToolRegistry;
    use agent_protocol::{McpServerConfig, McpTransport};

    use super::{McpManager, McpToolAdapter};
    use crate::mcp::client::stdio_tests::MOCK_SERVER;

    #[tokio::test]
    async fn register_all_enabled_keeps_going_after_a_failing_server() {
        let mut manager = McpManager::new();
        manager.add_server(McpServerConfig {
            name: "a_broken".to_owned(),
            enabled: true,
            transport: McpTransport::Stdio {
                command: "/nonexistent/mcp-server-binary".to_owned(),
                args: Vec::new(),
                env: BTreeMap::new(),
            },
        });
        manager.add_server(McpServerConfig {
            name: "b_working".to_owned(),
            enabled: true,
            transport: McpTransport::Stdio {
                command: "sh".to_owned(),
                args: vec!["-c".to_owned(), MOCK_SERVER.to_owned()],
                env: BTreeMap::new(),
            },
        });

        let mut registry = ToolRegistry::new();
        let err = manager
            .register_all_enabled(&mut registry)
            .await
            .expect_err("broken server is reported");
        assert!(err.to_string().contains("a_broken"), "{err}");
        assert!(
            registry
                .get(&McpToolAdapter::namespaced_name("b_working", "echo"))
                .is_some()
        );
    }
}
