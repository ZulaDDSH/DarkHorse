use std::collections::VecDeque;
use std::time::Duration;

use agent_protocol::{AuthMode, ProviderKind};
use async_trait::async_trait;
use futures_util::StreamExt as _;
use reqwest::Client;
use serde_json::{Value, json};

use crate::error::CoreError;
use crate::provider::ollama::probe_context_window;
use crate::provider::sse::{AnthropicSseParser, OpenAiSseParser, Utf8ChunkDecoder};
use crate::provider::{CompletionRequest, LlmProvider, MessageRole, ProviderEventStream};

const HTTP_CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const HTTP_READ_TIMEOUT: Duration = Duration::from_secs(120);

fn provider_http_client() -> Client {
    Client::builder()
        .connect_timeout(HTTP_CONNECT_TIMEOUT)
        .read_timeout(HTTP_READ_TIMEOUT)
        .build()
        .unwrap_or_else(|_| Client::new())
}

#[derive(Debug, Clone)]
pub struct AnthropicProvider {
    base_url: String,
    secret: String,
    auth_mode: AuthMode,
    http: Client,
    extra_headers: Vec<(String, String)>,
}

impl AnthropicProvider {
    pub fn new(secret: impl Into<String>, auth_mode: AuthMode) -> Self {
        Self {
            base_url: "https://api.anthropic.com".to_owned(),
            secret: secret.into(),
            auth_mode,
            http: provider_http_client(),
            extra_headers: Vec::new(),
        }
    }

    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        base_url
            .into()
            .trim_end_matches('/')
            .clone_into(&mut self.base_url);
        self
    }

    #[must_use]
    pub fn with_header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.extra_headers.push((name.into(), value.into()));
        self
    }

    #[allow(clippy::too_many_lines)]
    fn build_request_body(request: &CompletionRequest) -> Value {
        let mut messages = Vec::new();
        for msg in &request.messages {
            match msg.role {
                MessageRole::System => {}
                MessageRole::User => {
                    messages.push(json!({ "role": "user", "content": msg.content }));
                }
                MessageRole::Assistant => {
                    if msg.tool_calls.is_empty() {
                        messages.push(json!({ "role": "assistant", "content": msg.content }));
                    } else {
                        let mut blocks = Vec::new();
                        if !msg.content.is_empty() {
                            blocks.push(json!({ "type": "text", "text": msg.content }));
                        }
                        for call in &msg.tool_calls {
                            blocks.push(json!({
                                "type": "tool_use",
                                "id": call.id,
                                "name": call.name,
                                "input": call.arguments,
                            }));
                        }
                        messages.push(json!({ "role": "assistant", "content": blocks }));
                    }
                }
                MessageRole::Tool => {
                    let block = json!({
                        "type": "tool_result",
                        "tool_use_id": msg.tool_call_id.as_deref().unwrap_or_default(),
                        "content": msg.content,
                    });
                    let merged = messages.last_mut().and_then(|last| {
                        let is_user = last.get("role").and_then(Value::as_str) == Some("user");
                        if !is_user {
                            return None;
                        }
                        let arr = last.get_mut("content").and_then(Value::as_array_mut)?;
                        let is_tool_results = arr
                            .first()
                            .and_then(|item| item.get("type"))
                            .and_then(Value::as_str)
                            == Some("tool_result");
                        if is_tool_results { Some(arr) } else { None }
                    });
                    if let Some(arr) = merged {
                        arr.push(block);
                    } else {
                        messages.push(json!({
                            "role": "user",
                            "content": [block],
                        }));
                    }
                }
            }
        }

        if let Some(last_user) = messages
            .iter_mut()
            .rev()
            .find(|m| m.get("role").and_then(Value::as_str) == Some("user"))
        {
            if let Some(text) = last_user
                .get("content")
                .and_then(Value::as_str)
                .map(str::to_owned)
                && !text.is_empty()
            {
                last_user["content"] = json!([{
                    "type": "text",
                    "text": text,
                    "cache_control": { "type": "ephemeral" },
                }]);
            } else if let Some(blocks) = last_user.get_mut("content").and_then(Value::as_array_mut)
                && let Some(last_block) = blocks.last_mut()
                && let Some(obj) = last_block.as_object_mut()
            {
                obj.insert("cache_control".to_owned(), json!({ "type": "ephemeral" }));
            }
        }

        let has_assistant_tool_history = request
            .messages
            .iter()
            .any(|msg| msg.role == MessageRole::Assistant && !msg.tool_calls.is_empty());
        let model_lower = request.model.trim().to_ascii_lowercase();
        let supports_fast_mode = !model_lower.contains("haiku");
        let effort = request
            .reasoning_effort
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_ascii_lowercase);
        let thinking_budget: Option<u32> = if has_assistant_tool_history {
            None
        } else {
            match effort.as_deref() {
                Some("low") => Some(2048),
                Some("medium") => Some(8192),
                Some("high") => Some(16384),
                Some("xhigh") => Some(24576),
                Some("max" | "ultracode" | "ultrathink") => Some(32000),
                _ => None,
            }
        };
        let min_max_tokens = thinking_budget.map_or(4096, |budget| budget.saturating_add(8192));
        let max_tokens = request
            .max_tokens
            .unwrap_or(min_max_tokens)
            .max(min_max_tokens);

        let mut body = json!({
            "model": request.model,
            "max_tokens": max_tokens,
            "stream": true,
            "messages": messages,
        });

        if effort.as_deref() == Some("fast") && supports_fast_mode {
            body["speed"] = json!("fast");
        } else if let Some(budget) = thinking_budget {
            body["thinking"] = json!({
                "type": "enabled",
                "budget_tokens": budget,
            });
        }

        let mut system_blocks: Vec<Value> = request
            .system
            .iter()
            .chain(
                request
                    .messages
                    .iter()
                    .filter(|msg| msg.role == MessageRole::System)
                    .map(|msg| &msg.content),
            )
            .filter(|text| !text.trim().is_empty())
            .map(|text| json!({ "type": "text", "text": text }))
            .collect();
        if let Some(obj) = system_blocks.last_mut().and_then(Value::as_object_mut) {
            obj.insert("cache_control".to_owned(), json!({ "type": "ephemeral" }));
        }
        if !system_blocks.is_empty() {
            body["system"] = json!(system_blocks);
        }
        if thinking_budget.is_none()
            && let Some(temp) = request.temperature
        {
            body["temperature"] = json!(temp);
        }
        if !request.tools.is_empty() {
            let mut tools: Vec<Value> = request
                .tools
                .iter()
                .map(|t| {
                    json!({
                        "name": t.name,
                        "description": t.description,
                        "input_schema": t.input_schema,
                    })
                })
                .collect();
            if let Some(last_tool) = tools.last_mut()
                && let Some(obj) = last_tool.as_object_mut()
            {
                obj.insert("cache_control".to_owned(), json!({ "type": "ephemeral" }));
            }
            body["tools"] = json!(tools);
        }
        body
    }
}

#[async_trait]
impl LlmProvider for AnthropicProvider {
    fn provider_kind(&self) -> ProviderKind {
        ProviderKind::Anthropic
    }

    async fn stream_completion(
        &self,
        request: CompletionRequest,
    ) -> Result<ProviderEventStream, CoreError> {
        let url = format!("{}/v1/messages", self.base_url);
        let body = Self::build_request_body(&request);

        let mut req = self
            .http
            .post(&url)
            .header("anthropic-version", "2023-06-01")
            .header("content-type", "application/json")
            .json(&body);

        req = match self.auth_mode {
            AuthMode::ApiKey | AuthMode::Cli => req.header("x-api-key", &self.secret),
            _ => req
                .bearer_auth(&self.secret)
                .header("anthropic-beta", "oauth-2025-04-20"),
        };
        for (name, value) in &self.extra_headers {
            req = req.header(name.as_str(), value.as_str());
        }

        let resp = req.send().await?;
        let status = resp.status();
        if !status.is_success() {
            let message = resp.text().await.unwrap_or_default();
            return Err(CoreError::ProviderApi {
                provider: "anthropic".to_owned(),
                status: status.as_u16(),
                message,
            });
        }

        let byte_stream = resp.bytes_stream();
        let event_stream = futures_util::stream::unfold(
            (
                byte_stream,
                AnthropicSseParser::new(),
                Utf8ChunkDecoder::new(),
                VecDeque::new(),
                false,
            ),
            |(mut bytes, mut parser, mut decoder, mut queue, mut eof)| async move {
                loop {
                    if let Some(item) = queue.pop_front() {
                        return Some((item, (bytes, parser, decoder, queue, eof)));
                    }
                    if eof {
                        return None;
                    }
                    match bytes.next().await {
                        Some(Ok(chunk)) => {
                            let text = decoder.decode(&chunk);
                            match parser.push_chunk(&text) {
                                Ok(events) => queue.extend(events.into_iter().map(Ok)),
                                Err(err) => queue.push_back(Err(err)),
                            }
                        }
                        Some(Err(err)) => {
                            queue.push_back(Err(CoreError::Http(err)));
                            eof = true;
                        }
                        None => {
                            eof = true;
                            let tail = decoder.finish();
                            if !tail.is_empty() {
                                match parser.push_chunk(&tail) {
                                    Ok(events) => queue.extend(events.into_iter().map(Ok)),
                                    Err(err) => queue.push_back(Err(err)),
                                }
                            }
                            match parser.finish() {
                                Ok(events) => queue.extend(events.into_iter().map(Ok)),
                                Err(err) => queue.push_back(Err(err)),
                            }
                        }
                    }
                }
            },
        );

        Ok(Box::pin(event_stream))
    }
}

#[derive(Debug, Clone)]
pub struct OpenAiProvider {
    base_url: String,
    secret: String,
    kind: ProviderKind,
    http: Client,
    extra_headers: Vec<(String, String)>,
}

impl OpenAiProvider {
    pub fn new(secret: impl Into<String>) -> Self {
        Self {
            base_url: "https://api.openai.com".to_owned(),
            secret: secret.into(),
            kind: ProviderKind::OpenAi,
            http: provider_http_client(),
            extra_headers: Vec::new(),
        }
    }

    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        base_url
            .into()
            .trim_end_matches('/')
            .clone_into(&mut self.base_url);
        self
    }

    #[must_use]
    pub fn with_header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.extra_headers.push((name.into(), value.into()));
        self
    }

    fn map_openai_reasoning_effort(model: &str, raw: Option<&str>) -> Option<&'static str> {
        let level = raw?.trim().to_ascii_lowercase();
        if level.is_empty() || level == "default" {
            return None;
        }
        let lower_model = model.trim().to_ascii_lowercase();
        let non_reasoning = lower_model.starts_with("gpt-4o")
            || lower_model.starts_with("gpt-4.1")
            || lower_model.starts_with("gpt-4-");
        if non_reasoning {
            return None;
        }
        match level.as_str() {
            "none" | "off" => Some("none"),
            "minimal" => Some("minimal"),
            "fast" | "low" => Some("low"),
            "medium" => Some("medium"),
            "high" => Some("high"),
            "xhigh" | "max" | "ultracode" | "ultrathink" => {
                if lower_model.starts_with("gpt-5") || lower_model.contains("codex") {
                    Some("xhigh")
                } else {
                    Some("high")
                }
            }
            _ => None,
        }
    }

    fn build_request_body(request: &CompletionRequest) -> Value {
        let mut messages = Vec::new();
        if let Some(system) = &request.system {
            messages.push(json!({ "role": "system", "content": system }));
        }
        for msg in &request.messages {
            let role = match msg.role {
                MessageRole::System => "system",
                MessageRole::User => "user",
                MessageRole::Assistant => "assistant",
                MessageRole::Tool => "tool",
            };
            let mut obj = json!({
                "role": role,
                "content": msg.content,
            });
            if !msg.tool_calls.is_empty() {
                let calls: Vec<Value> = msg
                    .tool_calls
                    .iter()
                    .map(|c| {
                        json!({
                            "id": c.id,
                            "type": "function",
                            "function": {
                                "name": c.name,
                                "arguments": c.arguments.to_string(),
                            }
                        })
                    })
                    .collect();
                obj["tool_calls"] = json!(calls);
            }
            if let Some(id) = &msg.tool_call_id {
                obj["tool_call_id"] = json!(id);
            }
            messages.push(obj);
        }

        let mut body = json!({
            "model": request.model,
            "stream": true,
            "stream_options": { "include_usage": true },
            "messages": messages,
        });
        if let Some(max_tokens) = request.max_tokens {
            body["max_tokens"] = json!(max_tokens);
        }
        if let Some(temp) = request.temperature {
            body["temperature"] = json!(temp);
        }
        if let Some(mapped_effort) =
            Self::map_openai_reasoning_effort(&request.model, request.reasoning_effort.as_deref())
        {
            body["reasoning_effort"] = json!(mapped_effort);
        }
        if !request.tools.is_empty() {
            let tools: Vec<Value> = request
                .tools
                .iter()
                .map(|t| {
                    json!({
                        "type": "function",
                        "function": {
                            "name": t.name,
                            "description": t.description,
                            "parameters": t.input_schema,
                        }
                    })
                })
                .collect();
            body["tools"] = json!(tools);
        }
        body
    }
}

#[async_trait]
impl LlmProvider for OpenAiProvider {
    fn provider_kind(&self) -> ProviderKind {
        self.kind.clone()
    }

    async fn stream_completion(
        &self,
        request: CompletionRequest,
    ) -> Result<ProviderEventStream, CoreError> {
        let url = format!("{}/v1/chat/completions", self.base_url);
        let body = Self::build_request_body(&request);

        let mut req = self
            .http
            .post(&url)
            .header("content-type", "application/json")
            .json(&body);

        if !self.secret.is_empty() {
            req = req.bearer_auth(&self.secret);
        }
        for (name, value) in &self.extra_headers {
            req = req.header(name.as_str(), value.as_str());
        }

        let resp = req.send().await?;
        let status = resp.status();
        if !status.is_success() {
            let message = resp.text().await.unwrap_or_default();
            return Err(CoreError::ProviderApi {
                provider: "openai".to_owned(),
                status: status.as_u16(),
                message,
            });
        }

        let byte_stream = resp.bytes_stream();
        let event_stream = futures_util::stream::unfold(
            (
                byte_stream,
                OpenAiSseParser::new(),
                Utf8ChunkDecoder::new(),
                VecDeque::new(),
                false,
            ),
            |(mut bytes, mut parser, mut decoder, mut queue, mut eof)| async move {
                loop {
                    if let Some(item) = queue.pop_front() {
                        return Some((item, (bytes, parser, decoder, queue, eof)));
                    }
                    if eof {
                        return None;
                    }
                    match bytes.next().await {
                        Some(Ok(chunk)) => {
                            let text = decoder.decode(&chunk);
                            match parser.push_chunk(&text) {
                                Ok(events) => queue.extend(events.into_iter().map(Ok)),
                                Err(err) => queue.push_back(Err(err)),
                            }
                        }
                        Some(Err(err)) => {
                            queue.push_back(Err(CoreError::Http(err)));
                            eof = true;
                        }
                        None => {
                            eof = true;
                            let tail = decoder.finish();
                            if !tail.is_empty() {
                                match parser.push_chunk(&tail) {
                                    Ok(events) => queue.extend(events.into_iter().map(Ok)),
                                    Err(err) => queue.push_back(Err(err)),
                                }
                            }
                            match parser.finish() {
                                Ok(events) => queue.extend(events.into_iter().map(Ok)),
                                Err(err) => queue.push_back(Err(err)),
                            }
                        }
                    }
                }
            },
        );

        Ok(Box::pin(event_stream))
    }
}

#[derive(Debug, Clone)]
pub struct OpenAiCompatibleProvider {
    inner: OpenAiProvider,
}

impl OpenAiCompatibleProvider {
    pub fn new(base_url: impl Into<String>, secret: impl Into<String>) -> Self {
        let base_url = base_url.into();
        let mut inner = OpenAiProvider::new(secret).with_base_url(without_v1(&base_url));
        inner.kind = ProviderKind::OpenAiCompatible;
        Self { inner }
    }

    #[must_use]
    pub fn with_header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.inner = self.inner.with_header(name, value);
        self
    }
}

#[async_trait]
impl LlmProvider for OpenAiCompatibleProvider {
    fn provider_kind(&self) -> ProviderKind {
        ProviderKind::OpenAiCompatible
    }

    async fn stream_completion(
        &self,
        request: CompletionRequest,
    ) -> Result<ProviderEventStream, CoreError> {
        self.inner.stream_completion(request).await
    }

    async fn context_window(&self, model: &str) -> Option<u64> {
        probe_context_window(
            &self.inner.http,
            &self.inner.base_url,
            &self.inner.secret,
            model,
        )
        .await
    }
}

/// Request paths append `/v1` themselves, so a base URL ending in it is trimmed.
fn without_v1(base_url: &str) -> &str {
    let trimmed = base_url.trim().trim_end_matches('/');
    trimmed
        .len()
        .checked_sub(3)
        .and_then(|at| trimmed.split_at_checked(at))
        .filter(|(_, tail)| tail.eq_ignore_ascii_case("/v1"))
        .map_or(trimmed, |(root, _)| root)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::ChatMessage;

    fn sample_request(model: &str, effort: Option<&str>) -> CompletionRequest {
        CompletionRequest {
            model: model.to_owned(),
            system: None,
            messages: vec![ChatMessage::user("hi")],
            tools: Vec::new(),
            max_tokens: None,
            temperature: Some(0.4),
            reasoning_effort: effort.map(str::to_owned),
            session_id: None,
            access_mode: None,
        }
    }

    #[test]
    fn anthropic_maps_fast_and_ultracode_levels() {
        let fast_body =
            AnthropicProvider::build_request_body(&sample_request("claude-opus-4-6", Some("fast")));
        assert_eq!(fast_body["speed"], json!("fast"));
        assert!(fast_body.get("thinking").is_none());

        let ultra_body = AnthropicProvider::build_request_body(&sample_request(
            "claude-opus-4-6",
            Some("ultracode"),
        ));
        assert_eq!(ultra_body["thinking"]["type"], json!("enabled"));
        assert_eq!(ultra_body["thinking"]["budget_tokens"], json!(32000));
        assert!(ultra_body.get("temperature").is_none());
    }

    #[test]
    fn openai_maps_reasoning_effort_and_skips_non_reasoning_models() {
        let codex_body =
            OpenAiProvider::build_request_body(&sample_request("gpt-5.3-codex", Some("xhigh")));
        assert_eq!(codex_body["reasoning_effort"], json!("xhigh"));

        let o3_body = OpenAiProvider::build_request_body(&sample_request("o3", Some("xhigh")));
        assert_eq!(o3_body["reasoning_effort"], json!("high"));

        let gpt4o_body =
            OpenAiProvider::build_request_body(&sample_request("gpt-4o", Some("high")));
        assert!(gpt4o_body.get("reasoning_effort").is_none());
    }

    #[test]
    fn anthropic_merges_consecutive_tool_results_into_single_user_message() {
        let mut req = sample_request("claude-sonnet-4-6", None);
        req.messages = vec![
            ChatMessage::user("check two files"),
            ChatMessage {
                role: MessageRole::Assistant,
                content: String::new(),
                name: None,
                tool_calls: vec![
                    crate::provider::ToolCallRequest {
                        id: "call_1".to_owned(),
                        name: "read_file".to_owned(),
                        arguments: json!({"path": "a.rs"}),
                    },
                    crate::provider::ToolCallRequest {
                        id: "call_2".to_owned(),
                        name: "read_file".to_owned(),
                        arguments: json!({"path": "b.rs"}),
                    },
                ],
                tool_call_id: None,
            },
            ChatMessage::tool_result("call_1", "read_file", "contents of a"),
            ChatMessage::tool_result("call_2", "read_file", "contents of b"),
        ];
        let body = AnthropicProvider::build_request_body(&req);
        let msgs = body["messages"].as_array();
        assert_eq!(msgs.map(Vec::len), Some(3));
        assert_eq!(body["messages"][2]["role"], json!("user"));
        let blocks = body["messages"][2]["content"].as_array();
        assert_eq!(blocks.map(Vec::len), Some(2));
        assert_eq!(
            body["messages"][2]["content"][0]["tool_use_id"],
            json!("call_1")
        );
        assert_eq!(
            body["messages"][2]["content"][1]["tool_use_id"],
            json!("call_2")
        );
    }

    #[test]
    fn anthropic_folds_system_role_messages_into_system_blocks() {
        let mut req = sample_request("claude-sonnet-4-6", None);
        req.system = Some("base prompt".to_owned());
        req.messages = vec![
            ChatMessage::system("Compacted 3 earlier messages:"),
            ChatMessage::user("next question"),
        ];
        let body = AnthropicProvider::build_request_body(&req);
        let system = body["system"].as_array();
        assert_eq!(system.map(Vec::len), Some(2));
        assert_eq!(body["system"][0]["text"], json!("base prompt"));
        assert!(body["system"][0].get("cache_control").is_none());
        assert_eq!(
            body["system"][1]["text"],
            json!("Compacted 3 earlier messages:")
        );
        assert_eq!(
            body["system"][1]["cache_control"]["type"],
            json!("ephemeral")
        );
        assert_eq!(body["messages"].as_array().map(Vec::len), Some(1));

        req.system = None;
        let body = AnthropicProvider::build_request_body(&req);
        assert_eq!(
            body["system"][0]["text"],
            json!("Compacted 3 earlier messages:")
        );
    }
}
