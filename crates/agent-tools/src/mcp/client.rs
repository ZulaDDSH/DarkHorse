use std::collections::BTreeMap;
use std::process::Stdio;
use std::time::{Duration, Instant};

use agent_core::auth::{AuthOverrides, AuthResolver, CredentialStore, StoredToken};
use agent_core::codec::{read_message_async, write_message_async};
use agent_protocol::{
    JsonRpcNotification, JsonRpcRequest, JsonRpcResponse, McpServerConfig, McpTransport,
    ProtocolError, ProviderKind, RequestId, RpcMessage, StdioCodec,
};
use reqwest::Client;
use reqwest::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::io::BufReader;
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::Mutex;
use tokio::time::timeout;

use crate::error::ToolsError;
use crate::mcp::auth_header::authorization_value;
use crate::process::ProcessTreeGuard;

const MCP_PROTOCOL_VERSION: &str = "2024-11-05";
const DEFAULT_MCP_TIMEOUT: Duration = Duration::from_secs(30);
pub const DEFAULT_MCP_IDLE_TIMEOUT: Duration = Duration::from_mins(5);
const MCP_SESSION_ID_HEADER: &str = "mcp-session-id";
const MAX_HTTP_BODY_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpToolInfo {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_object_schema", rename = "inputSchema")]
    pub input_schema: Value,
}

fn default_object_schema() -> Value {
    json!({ "type": "object" })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpContentBlock {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpCallResult {
    #[serde(default)]
    pub content: Vec<McpContentBlock>,
    #[serde(default, rename = "isError")]
    pub is_error: bool,
    #[serde(skip)]
    pub raw: Value,
}

impl McpCallResult {
    pub fn render_text(&self) -> String {
        let mut parts = Vec::new();
        for block in &self.content {
            if let Some(ref text) = block.text {
                parts.push(text.clone());
            } else {
                parts.push(format!("[{}]", block.kind));
            }
        }
        if parts.is_empty() && !self.raw.is_null() {
            return self.raw.to_string();
        }
        parts.join("\n")
    }
}

#[derive(Debug)]
struct StdioSession {
    // Declared before `_child`: the tree is killed while its parent is alive.
    _tree: ProcessTreeGuard,
    _child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    last_used_at: Instant,
}

#[derive(Debug)]
pub struct McpClient {
    config: McpServerConfig,
    http: Client,
    codec: StdioCodec,
    timeout: Duration,
    credential_store: Option<CredentialStore>,
    oauth_provider: ProviderKind,
    stdio_session: Mutex<Option<StdioSession>>,
    http_session_id: Mutex<Option<String>>,
    http_renewal: Mutex<()>,
}

impl McpClient {
    pub fn new(config: McpServerConfig) -> Self {
        let oauth_provider = ProviderKind::Custom(format!("mcp:{}", config.name));
        Self {
            config,
            http: Client::new(),
            codec: StdioCodec::default(),
            timeout: DEFAULT_MCP_TIMEOUT,
            credential_store: None,
            oauth_provider,
            stdio_session: Mutex::new(None),
            http_session_id: Mutex::new(None),
            http_renewal: Mutex::new(()),
        }
    }

    pub fn with_http_client(mut self, http: Client) -> Self {
        self.http = http;
        self
    }

    pub fn with_credential_store(mut self, store: CredentialStore) -> Self {
        self.credential_store = Some(store);
        self
    }

    pub fn with_oauth_provider(mut self, provider: ProviderKind) -> Self {
        self.oauth_provider = provider;
        self
    }

    pub const fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub fn config(&self) -> &McpServerConfig {
        &self.config
    }

    pub async fn reap_if_idle(&self, max_idle: Duration) -> bool {
        let mut guard = self.stdio_session.lock().await;
        let is_idle = guard
            .as_ref()
            .is_some_and(|session| session.last_used_at.elapsed() >= max_idle);
        if is_idle {
            *guard = None;
            return true;
        }
        false
    }

    fn initialize_params() -> Value {
        json!({
            "protocolVersion": MCP_PROTOCOL_VERSION,
            "capabilities": {},
            "clientInfo": {
                "name": "darkhorse",
                "version": env!("CARGO_PKG_VERSION"),
            }
        })
    }

    pub async fn initialize(&self) -> Result<Value, ToolsError> {
        let result = self
            .rpc_request("initialize", Some(Self::initialize_params()))
            .await?;

        let notif = JsonRpcNotification::new("notifications/initialized", Some(json!({})));
        match &self.config.transport {
            McpTransport::Stdio { .. } => self.send_stdio_notification(&notif).await?,
            McpTransport::StreamableHttp { url, headers } => {
                // Servers that predate the notification may reject it; that
                // must not fail an otherwise successful initialize.
                if let Err(err) = self.send_http_notification(url, headers, &notif).await {
                    tracing::warn!(
                        server = %self.config.name,
                        error = %err,
                        "MCP server rejected notifications/initialized"
                    );
                }
            }
            _ => {}
        }

        Ok(result)
    }

    pub async fn list_tools(&self) -> Result<Vec<McpToolInfo>, ToolsError> {
        let result = self.rpc_request("tools/list", Some(json!({}))).await?;
        let tools_val = result.get("tools").cloned().unwrap_or_else(|| json!([]));
        let tools: Vec<McpToolInfo> =
            serde_json::from_value(tools_val).map_err(|err| ToolsError::Mcp {
                server: self.config.name.clone(),
                message: format!("invalid tools/list response: {err}"),
            })?;
        Ok(tools)
    }

    pub async fn call_tool(
        &self,
        name: &str,
        arguments: Value,
    ) -> Result<McpCallResult, ToolsError> {
        let params = json!({
            "name": name,
            "arguments": arguments,
        });
        let raw = self.rpc_request("tools/call", Some(params)).await?;
        let mut parsed: McpCallResult =
            serde_json::from_value(raw.clone()).map_err(|err| ToolsError::Mcp {
                server: self.config.name.clone(),
                message: format!("invalid tools/call response: {err}"),
            })?;
        parsed.raw = raw;
        Ok(parsed)
    }

    async fn rpc_request(&self, method: &str, params: Option<Value>) -> Result<Value, ToolsError> {
        let request = JsonRpcRequest::new(RequestId::new_v4(), method, params);
        let response = match &self.config.transport {
            McpTransport::Stdio { command, args, env } => {
                self.send_stdio_request(command, args, env, &request)
                    .await?
            }
            McpTransport::StreamableHttp { url, headers } => {
                self.send_http_request(url, headers, &request).await?
            }
            _ => {
                return Err(ToolsError::Mcp {
                    server: self.config.name.clone(),
                    message: "unsupported MCP transport variant".to_owned(),
                });
            }
        };

        if let Some(err) = response.error {
            return Err(ToolsError::Mcp {
                server: self.config.name.clone(),
                message: format!("JSON-RPC error {}: {}", err.code, err.message),
            });
        }

        Ok(response.result.unwrap_or(Value::Null))
    }

    fn ensure_stdio_session<'a>(
        &'a self,
        command: &str,
        args: &[String],
        env: &BTreeMap<String, String>,
        guard: &'a mut Option<StdioSession>,
    ) -> Result<&'a mut StdioSession, ToolsError> {
        if guard.is_none() {
            let mut cmd = Command::new(command);
            #[cfg(windows)]
            cmd.creation_flags(0x0800_0000);
            #[cfg(unix)]
            cmd.process_group(0);
            cmd.args(args)
                .envs(env)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .kill_on_drop(true);

            let mut child = cmd.spawn().map_err(|err| ToolsError::Mcp {
                server: self.config.name.clone(),
                message: format!("failed to spawn stdio server `{command}`: {err}"),
            })?;

            let stdin = child.stdin.take().ok_or_else(|| ToolsError::Mcp {
                server: self.config.name.clone(),
                message: "stdio server child missing stdin pipe".to_owned(),
            })?;
            let stdout = child.stdout.take().ok_or_else(|| ToolsError::Mcp {
                server: self.config.name.clone(),
                message: "stdio server child missing stdout pipe".to_owned(),
            })?;

            *guard = Some(StdioSession {
                _tree: ProcessTreeGuard::new(child.id(), None),
                _child: child,
                stdin,
                stdout: BufReader::new(stdout),
                last_used_at: Instant::now(),
            });
        }

        guard.as_mut().ok_or_else(|| ToolsError::Mcp {
            server: self.config.name.clone(),
            message: "stdio session unavailable".to_owned(),
        })
    }

    async fn send_stdio_notification(
        &self,
        notification: &JsonRpcNotification,
    ) -> Result<(), ToolsError> {
        let mut guard = self.stdio_session.lock().await;
        if let Some(session) = guard.as_mut() {
            session.last_used_at = Instant::now();
            write_message_async(&self.codec, &mut session.stdin, notification).await?;
        }
        Ok(())
    }

    async fn send_stdio_request(
        &self,
        command: &str,
        args: &[String],
        env: &BTreeMap<String, String>,
        request: &JsonRpcRequest,
    ) -> Result<JsonRpcResponse, ToolsError> {
        let mut guard = self.stdio_session.lock().await;
        let result = async {
            if guard.is_none() {
                // Published only once initialized: a cancelled caller drops it.
                let mut starting = None;
                let session = self.ensure_stdio_session(command, args, env, &mut starting)?;
                if request.method == "initialize" {
                    let response = self.stdio_exchange(session, request).await?;
                    *guard = starting;
                    return Ok(response);
                }
                self.stdio_handshake(session).await?;
                *guard = starting;
            }
            let session = self.ensure_stdio_session(command, args, env, &mut guard)?;
            session.last_used_at = Instant::now();
            self.stdio_exchange(session, request).await
        }
        .await;
        if result.is_err() {
            // An i/o error, timeout or unreadable frame leaves the child dead
            // or the stream out of sync; drop it so the next call respawns
            // and re-initializes.
            *guard = None;
        }
        result
    }

    /// Re-runs the initialize handshake on a session that was (re)spawned
    /// outside of an explicit `initialize` call.
    async fn stdio_handshake(&self, session: &mut StdioSession) -> Result<(), ToolsError> {
        let init = JsonRpcRequest::new(
            RequestId::new_v4(),
            "initialize",
            Some(Self::initialize_params()),
        );
        let resp = self.stdio_exchange(session, &init).await?;
        if let Some(err) = resp.error {
            return Err(ToolsError::Mcp {
                server: self.config.name.clone(),
                message: format!(
                    "JSON-RPC error {} during re-initialize: {}",
                    err.code, err.message
                ),
            });
        }
        let notif = JsonRpcNotification::new("notifications/initialized", Some(json!({})));
        write_message_async(&self.codec, &mut session.stdin, &notif).await?;
        Ok(())
    }

    async fn stdio_exchange(
        &self,
        session: &mut StdioSession,
        request: &JsonRpcRequest,
    ) -> Result<JsonRpcResponse, ToolsError> {
        write_message_async(&self.codec, &mut session.stdin, request).await?;

        let expected_id = request.id.clone();
        let read_fut = async {
            loop {
                let maybe_msg: Option<RpcMessage> =
                    match read_message_async(&self.codec, &mut session.stdout).await {
                        Ok(msg) => msg,
                        // Servers sometimes log to stdout or send frames we
                        // cannot model; skip them instead of failing the call.
                        Err(
                            ProtocolError::Json(_)
                            | ProtocolError::EmptyFrame
                            | ProtocolError::InvalidUtf8(_)
                            | ProtocolError::InvalidJsonRpcVersion { .. },
                        ) => continue,
                        Err(err) => return Err(err.into()),
                    };
                let Some(msg) = maybe_msg else {
                    return Err(ToolsError::Mcp {
                        server: self.config.name.clone(),
                        message: "stdio server closed stdout before responding".to_owned(),
                    });
                };
                if let RpcMessage::Response(resp) = msg
                    && resp.id.as_ref() == Some(&expected_id)
                {
                    return Ok(resp);
                }
            }
        };

        timeout(self.timeout, read_fut)
            .await
            .map_err(|_| ToolsError::Timeout {
                command: format!("mcp:{}:{}", self.config.name, request.method),
                timeout_ms: u64::try_from(self.timeout.as_millis()).unwrap_or(u64::MAX),
            })?
    }

    async fn send_http_request(
        &self,
        url: &str,
        transport_headers: &BTreeMap<String, String>,
        request: &JsonRpcRequest,
    ) -> Result<JsonRpcResponse, ToolsError> {
        let session = self.http_session_id.lock().await.clone();
        let mut reply = self
            .post_http(url, transport_headers, request, &request.method)
            .await?;
        if reply.0 == reqwest::StatusCode::NOT_FOUND
            && request.method != "initialize"
            && let Some(stale) = session
        {
            self.renew_http_session(url, transport_headers, &stale)
                .await?;
            reply = self
                .post_http(url, transport_headers, request, &request.method)
                .await?;
        }

        let (status, content_type, body) = reply;
        self.parse_http_response(status, &content_type, &body, &request.id)
    }

    /// Replaces the session the server no longer knows. `stale` stays stored
    /// until an initialize succeeds, so a failed renewal is retried.
    async fn renew_http_session(
        &self,
        url: &str,
        transport_headers: &BTreeMap<String, String>,
        stale: &str,
    ) -> Result<(), ToolsError> {
        let _renewal = self.http_renewal.lock().await;
        if self.http_session_id.lock().await.as_deref() != Some(stale) {
            return Ok(());
        }

        let init = JsonRpcRequest::new(
            RequestId::new_v4(),
            "initialize",
            Some(Self::initialize_params()),
        );
        let (status, content_type, body) = self
            .post_http(url, transport_headers, &init, &init.method)
            .await?;
        let response = self.parse_http_response(status, &content_type, &body, &init.id)?;
        if let Some(err) = response.error {
            return Err(ToolsError::Mcp {
                server: self.config.name.clone(),
                message: format!(
                    "JSON-RPC error {} during re-initialize: {}",
                    err.code, err.message
                ),
            });
        }

        let notif = JsonRpcNotification::new("notifications/initialized", Some(json!({})));
        if let Err(err) = self
            .send_http_notification(url, transport_headers, &notif)
            .await
        {
            tracing::warn!(
                server = %self.config.name,
                error = %err,
                "MCP server rejected notifications/initialized"
            );
        }
        Ok(())
    }

    fn parse_http_response(
        &self,
        status: reqwest::StatusCode,
        content_type: &str,
        body: &str,
        expected_id: &RequestId,
    ) -> Result<JsonRpcResponse, ToolsError> {
        if !status.is_success() {
            return Err(ToolsError::Mcp {
                server: self.config.name.clone(),
                message: format!("HTTP {}: {}", status.as_u16(), body.trim()),
            });
        }

        if content_type.contains("text/event-stream") {
            return parse_sse_jsonrpc(&self.config.name, body, expected_id);
        }

        let parsed: JsonRpcResponse =
            serde_json::from_str(body).map_err(|err| ToolsError::Mcp {
                server: self.config.name.clone(),
                message: format!("failed to parse JSON-RPC response: {err}"),
            })?;
        Ok(parsed)
    }

    async fn send_http_notification(
        &self,
        url: &str,
        transport_headers: &BTreeMap<String, String>,
        notification: &JsonRpcNotification,
    ) -> Result<(), ToolsError> {
        let (status, _content_type, body) = self
            .post_http(url, transport_headers, notification, &notification.method)
            .await?;
        if !status.is_success() {
            return Err(ToolsError::Mcp {
                server: self.config.name.clone(),
                message: format!("HTTP {}: {}", status.as_u16(), body.trim()),
            });
        }
        Ok(())
    }

    /// POSTs one JSON-RPC message, echoing and recording `Mcp-Session-Id`.
    /// Sending and reading the (size-capped) body share one timeout.
    async fn post_http<T: Serialize + Sync>(
        &self,
        url: &str,
        transport_headers: &BTreeMap<String, String>,
        message: &T,
        method: &str,
    ) -> Result<(reqwest::StatusCode, String, String), ToolsError> {
        let mut header_map = self.build_http_headers(transport_headers).await?;
        if let Some(session_id) = self.http_session_id.lock().await.clone()
            && let Ok(value) = HeaderValue::from_str(&session_id)
        {
            header_map.insert(MCP_SESSION_ID_HEADER, value);
        }
        // A new session is requested without the previous id.
        if method == "initialize" {
            header_map.remove(MCP_SESSION_ID_HEADER);
        }

        let exchange = async {
            let mut resp = self
                .http
                .post(url)
                .headers(header_map)
                .json(message)
                .send()
                .await?;
            let status = resp.status();
            let content_type = resp
                .headers()
                .get(CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_owned();
            let session_id = resp
                .headers()
                .get(MCP_SESSION_ID_HEADER)
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned);

            let mut body = Vec::new();
            while let Some(chunk) = resp.chunk().await? {
                if body.len().saturating_add(chunk.len()) > MAX_HTTP_BODY_BYTES {
                    return Err(ToolsError::Mcp {
                        server: self.config.name.clone(),
                        message: format!("HTTP response body exceeds {MAX_HTTP_BODY_BYTES} bytes"),
                    });
                }
                body.extend_from_slice(&chunk);
            }
            Ok((status, content_type, session_id, body))
        };

        let (status, content_type, session_id, body) = timeout(self.timeout, exchange)
            .await
            .map_err(|_| ToolsError::Timeout {
                command: format!("mcp:{}:{method}", self.config.name),
                timeout_ms: u64::try_from(self.timeout.as_millis()).unwrap_or(u64::MAX),
            })??;

        if session_id.is_some() || (method == "initialize" && status.is_success()) {
            *self.http_session_id.lock().await = session_id;
        }

        Ok((
            status,
            content_type,
            String::from_utf8_lossy(&body).into_owned(),
        ))
    }

    async fn build_http_headers(
        &self,
        transport_headers: &BTreeMap<String, String>,
    ) -> Result<HeaderMap, ToolsError> {
        let mut headers = HeaderMap::new();
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        headers.insert(
            ACCEPT,
            HeaderValue::from_static("application/json, text/event-stream"),
        );

        let mut has_authorization = false;

        for (key, value) in transport_headers {
            let name = HeaderName::from_bytes(key.as_bytes()).map_err(|err| ToolsError::Mcp {
                server: self.config.name.clone(),
                message: format!("invalid header name `{key}`: {err}"),
            })?;
            let val = HeaderValue::from_str(value).map_err(|err| ToolsError::Mcp {
                server: self.config.name.clone(),
                message: format!("invalid header value for `{key}`: {err}"),
            })?;
            if name == AUTHORIZATION {
                has_authorization = true;
            }
            headers.insert(name, val);
        }

        if !has_authorization && let Some(token) = self.oauth_token().await {
            if let Some(auth_value) = authorization_value(&token) {
                let header_val =
                    HeaderValue::from_str(&auth_value).map_err(|err| ToolsError::Mcp {
                        server: self.config.name.clone(),
                        message: format!("invalid OAuth token header: {err}"),
                    })?;
                headers.insert(AUTHORIZATION, header_val);
            } else {
                tracing::warn!(
                    server = %self.config.name,
                    "MCP credential is a CLI connector; request sent without Authorization"
                );
            }
        }

        Ok(headers)
    }

    // Without a usable token the request goes unauthenticated, not failed.
    async fn oauth_token(&self) -> Option<StoredToken> {
        let store = self.credential_store.clone()?;
        AuthResolver::new(store, AuthOverrides::default())
            .usable_token(&self.oauth_provider)
            .await
            .inspect_err(|err| tracing::warn!(error = %err, "MCP OAuth token unavailable"))
            .ok()
            .flatten()
    }
}

fn parse_sse_jsonrpc(
    server: &str,
    body: &str,
    expected_id: &RequestId,
) -> Result<JsonRpcResponse, ToolsError> {
    let mut data_lines: Vec<String> = Vec::new();
    let mut last_response: Option<JsonRpcResponse> = None;
    for line in body.lines() {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if let Some(payload) = line.strip_prefix("data:") {
            let payload = payload.strip_prefix(' ').unwrap_or(payload);
            if payload.trim() != "[DONE]" {
                data_lines.push(payload.to_owned());
            }
        } else if line.is_empty()
            && let Some(response) = parse_sse_event(server, &mut data_lines)?
        {
            if response.id.as_ref() == Some(expected_id) {
                return Ok(response);
            }
            last_response = Some(response);
        }
    }
    if let Some(response) = parse_sse_event(server, &mut data_lines)? {
        if response.id.as_ref() == Some(expected_id) {
            return Ok(response);
        }
        last_response = Some(response);
    }

    last_response.ok_or_else(|| ToolsError::Mcp {
        server: server.to_owned(),
        message: "empty SSE stream from MCP server".to_owned(),
    })
}

fn parse_sse_event(
    server: &str,
    event: &mut Vec<String>,
) -> Result<Option<JsonRpcResponse>, ToolsError> {
    if event.is_empty() {
        return Ok(None);
    }
    let raw = event.join("\n");
    event.clear();
    if raw.trim().is_empty() || raw.trim() == "[DONE]" {
        return Ok(None);
    }
    serde_json::from_str(&raw)
        .map(Some)
        .map_err(|err| ToolsError::Mcp {
            server: server.to_owned(),
            message: format!("invalid SSE JSON-RPC frame: {err}"),
        })
}

#[cfg(test)]
mod sse_tests {
    use agent_protocol::RequestId;

    use super::parse_sse_jsonrpc;

    #[test]
    fn joins_multiline_data_and_matches_request_id() -> Result<(), crate::error::ToolsError> {
        let body = "data: {\"jsonrpc\":\"2.0\",\"id\":\"other\",\ndata: \"result\":{}}\n\ndata: {\"jsonrpc\":\"2.0\",\"id\":\"1\",\ndata: \"result\":{\"ok\":true}}\n\n";
        let response = parse_sse_jsonrpc("srv", body, &RequestId::new("1"))?;
        assert_eq!(
            response
                .result
                .and_then(|value| value.get("ok").and_then(serde_json::Value::as_bool)),
            Some(true)
        );
        Ok(())
    }
}

#[cfg(all(test, unix))]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
pub(crate) mod stdio_tests {
    use std::collections::BTreeMap;
    use std::time::Duration;

    use agent_protocol::{McpServerConfig, McpTransport};
    use serde_json::json;

    use super::McpClient;

    // Answers only after a full initialize handshake, prints a non-JSON log
    // line before every response, and exits without answering `die`.
    pub(crate) const MOCK_SERVER: &str = r#"
inited=0
stall_once() {
  [ -n "$MOCK_STALL_ONCE" ] && [ ! -e "$MOCK_STALL_ONCE" ] || return 0
  : > "$MOCK_STALL_ONCE"
  sleep 30
}
while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":"\([^"]*\)".*/\1/p')
  method=$(printf '%s' "$line" | sed -n 's/.*"method":"\([^"]*\)".*/\1/p')
  case "$method" in
    notifications/initialized) inited=1; continue ;;
  esac
  [ -z "$id" ] && continue
  echo "log: handling $method"
  case "$method" in
    initialize)
      stall_once
      printf '{"jsonrpc":"2.0","id":"%s","result":{"protocolVersion":"2024-11-05","capabilities":{}}}\n' "$id" ;;
    tools/list)
      printf '{"jsonrpc":"2.0","id":"%s","result":{"tools":[{"name":"echo","description":"","inputSchema":{"type":"object"}}]}}\n' "$id" ;;
    tools/call)
      case "$line" in
        *'"name":"die"'*) exit 0 ;;
      esac
      if [ "$inited" = 1 ]; then
        printf '{"jsonrpc":"2.0","id":"%s","result":{"content":[{"type":"text","text":"ok"}]}}\n' "$id"
      else
        printf '{"jsonrpc":"2.0","id":"%s","error":{"code":-32002,"message":"not initialized"}}\n' "$id"
      fi ;;
  esac
done
"#;

    fn client() -> McpClient {
        client_with_env(BTreeMap::new())
    }

    fn client_with_env(env: BTreeMap<String, String>) -> McpClient {
        McpClient::new(McpServerConfig {
            name: "mock".to_owned(),
            enabled: true,
            transport: McpTransport::Stdio {
                command: "sh".to_owned(),
                args: vec!["-c".to_owned(), MOCK_SERVER.to_owned()],
                env,
            },
        })
        .with_timeout(Duration::from_secs(10))
    }

    #[tokio::test]
    async fn stdio_session_respawns_and_reinitializes_after_child_exit() {
        let client = client();
        client.initialize().await.expect("initialize");

        let first = client
            .call_tool("echo", json!({}))
            .await
            .expect("first call");
        assert_eq!(first.render_text(), "ok");

        assert!(client.call_tool("die", json!({})).await.is_err());

        let after = client
            .call_tool("echo", json!({}))
            .await
            .expect("call after respawn");
        assert_eq!(after.render_text(), "ok");
    }

    #[tokio::test]
    async fn cancelled_stdio_handshake_drops_the_half_started_session() {
        let dir = tempfile::tempdir().expect("tempdir");
        let marker = dir.path().join("stalled");
        let client = client_with_env(BTreeMap::from([(
            "MOCK_STALL_ONCE".to_owned(),
            marker.display().to_string(),
        )]));

        let stalled = async {
            while !marker.exists() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        tokio::select! {
            result = client.call_tool("echo", json!({})) => panic!("handshake finished: {result:?}"),
            () = stalled => {}
        }

        let after = client
            .call_tool("echo", json!({}))
            .await
            .expect("call after cancelled handshake");
        assert_eq!(after.render_text(), "ok");
    }
}
