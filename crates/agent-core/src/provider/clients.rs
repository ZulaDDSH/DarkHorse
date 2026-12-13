use std::collections::VecDeque;

use agent_protocol::{AuthMode, ProviderKind};
use async_trait::async_trait;
use futures_util::StreamExt as _;
use reqwest::Client;
use serde_json::{Value, json};

use crate::error::CoreError;
use crate::provider::sse::{AnthropicSseParser, OpenAiSseParser};
use crate::provider::{CompletionRequest, LlmProvider, MessageRole, ProviderEventStream};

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
            http: Client::new(),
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
                    messages.push(json!({
                        "role": "user",
                        "content": [{
                            "type": "tool_result",
                            "tool_use_id": msg.tool_call_id.as_deref().unwrap_or_default(),
                            "content": msg.content,
                        }],
                    }));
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

        let mut body = json!({
            "model": request.model,
            "max_tokens": request.max_tokens.unwrap_or(4096),
            "stream": true,
            "messages": messages,
        });

        if let Some(system) = &request.system
            && !system.trim().is_empty()
        {
            body["system"] = json!([{
                "type": "text",
                "text": system,
                "cache_control": { "type": "ephemeral" },
            }]);
        }
        if let Some(temp) = request.temperature {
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
                VecDeque::new(),
                false,
            ),
            |(mut bytes, mut parser, mut queue, mut eof)| async move {
                loop {
                    if let Some(item) = queue.pop_front() {
                        return Some((item, (bytes, parser, queue, eof)));
                    }
                    if eof {
                        return None;
                    }
                    match bytes.next().await {
                        Some(Ok(chunk)) => {
                            let text = String::from_utf8_lossy(&chunk);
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
            http: Client::new(),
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
            (byte_stream, OpenAiSseParser::new(), VecDeque::new(), false),
            |(mut bytes, mut parser, mut queue, mut eof)| async move {
                loop {
                    if let Some(item) = queue.pop_front() {
                        return Some((item, (bytes, parser, queue, eof)));
                    }
                    if eof {
                        return None;
                    }
                    match bytes.next().await {
                        Some(Ok(chunk)) => {
                            let text = String::from_utf8_lossy(&chunk);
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
        let mut inner = OpenAiProvider::new(secret).with_base_url(base_url);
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
}
