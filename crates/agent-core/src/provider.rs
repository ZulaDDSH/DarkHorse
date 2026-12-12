use std::collections::{BTreeMap, VecDeque};
use std::pin::Pin;
use std::sync::Arc;

use agent_protocol::{AuthMode, ProviderKind};
use async_trait::async_trait;
use futures_util::{Stream, StreamExt as _};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::Mutex;

use crate::error::CoreError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum MessageRole {
    System,
    User,
    Assistant,
    Tool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolCallRequest {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: MessageRole,
    pub content: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_calls: Vec<ToolCallRequest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

impl ChatMessage {
    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: MessageRole::System,
            content: content.into(),
            tool_calls: Vec::new(),
            tool_call_id: None,
            name: None,
        }
    }

    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: MessageRole::User,
            content: content.into(),
            tool_calls: Vec::new(),
            tool_call_id: None,
            name: None,
        }
    }

    pub fn assistant(content: impl Into<String>) -> Self {
        Self {
            role: MessageRole::Assistant,
            content: content.into(),
            tool_calls: Vec::new(),
            tool_call_id: None,
            name: None,
        }
    }

    pub fn tool_result(
        tool_call_id: impl Into<String>,
        name: impl Into<String>,
        content: impl Into<String>,
    ) -> Self {
        Self {
            role: MessageRole::Tool,
            content: content.into(),
            tool_calls: Vec::new(),
            tool_call_id: Some(tool_call_id.into()),
            name: Some(name.into()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompletionRequest {
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system: Option<String>,
    pub messages: Vec<ChatMessage>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<ToolSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f32>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenUsage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub total_tokens: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum StreamEvent {
    TextDelta(String),
    ToolCall(ToolCallRequest),
    Usage(TokenUsage),
    Finished { stop_reason: Option<String> },
}

pub type ProviderEventStream = Pin<Box<dyn Stream<Item = Result<StreamEvent, CoreError>> + Send>>;

#[async_trait]
pub trait LlmProvider: Send + Sync {
    fn provider_kind(&self) -> ProviderKind;

    async fn stream_completion(
        &self,
        request: CompletionRequest,
    ) -> Result<ProviderEventStream, CoreError>;
}

#[derive(Debug, Default)]
pub struct AnthropicSseParser {
    buffer: String,
    current_event: Option<String>,
    active_tool: Option<(String, String, String)>,
    input_tokens: u64,
}

impl AnthropicSseParser {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push_chunk(&mut self, chunk: &str) -> Result<Vec<StreamEvent>, CoreError> {
        self.buffer.push_str(&chunk.replace("\r\n", "\n"));
        let mut out = Vec::new();

        while let Some(pos) = self.buffer.find("\n\n") {
            let block = self.buffer[..pos].to_owned();
            self.buffer.drain(..pos + 2);
            self.parse_block(&block, &mut out)?;
        }

        Ok(out)
    }

    pub fn finish(&mut self) -> Result<Vec<StreamEvent>, CoreError> {
        let mut out = Vec::new();
        if !self.buffer.trim().is_empty() {
            let block = std::mem::take(&mut self.buffer);
            self.parse_block(&block, &mut out)?;
        }
        Ok(out)
    }

    #[allow(clippy::too_many_lines)]
    fn parse_block(&mut self, block: &str, out: &mut Vec<StreamEvent>) -> Result<(), CoreError> {
        let mut event_name = None;
        let mut data_lines = Vec::new();

        for line in block.lines() {
            if let Some(ev) = line.strip_prefix("event:") {
                event_name = Some(ev.trim().to_owned());
            } else if let Some(data) = line.strip_prefix("data:") {
                data_lines.push(data.trim_start());
            }
        }

        if event_name.is_some() {
            self.current_event = event_name;
        }
        if data_lines.is_empty() {
            return Ok(());
        }

        let payload_str = data_lines.join("\n");
        let payload: Value = serde_json::from_str(&payload_str)
            .map_err(|e| CoreError::StreamParse(format!("invalid anthropic SSE JSON: {e}")))?;

        let event_type = payload
            .get("type")
            .and_then(Value::as_str)
            .or(self.current_event.as_deref())
            .unwrap_or_default();

        match event_type {
            "message_start" => {
                if let Some(input) = payload
                    .pointer("/message/usage/input_tokens")
                    .and_then(Value::as_u64)
                {
                    self.input_tokens = input;
                }
            }
            "content_block_start" => {
                if payload
                    .pointer("/content_block/type")
                    .and_then(Value::as_str)
                    == Some("tool_use")
                {
                    let id = payload
                        .pointer("/content_block/id")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned();
                    let name = payload
                        .pointer("/content_block/name")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned();
                    self.active_tool = Some((id, name, String::new()));
                }
            }
            "content_block_delta" => {
                let delta_type = payload.pointer("/delta/type").and_then(Value::as_str);
                match delta_type {
                    Some("text_delta") => {
                        if let Some(text) = payload.pointer("/delta/text").and_then(Value::as_str) {
                            out.push(StreamEvent::TextDelta(text.to_owned()));
                        }
                    }
                    Some("input_json_delta") => {
                        if let (Some(partial), Some((_, _, args_buf))) = (
                            payload
                                .pointer("/delta/partial_json")
                                .and_then(Value::as_str),
                            self.active_tool.as_mut(),
                        ) {
                            args_buf.push_str(partial);
                        }
                    }
                    _ => {}
                }
            }
            "content_block_stop" => {
                if let Some((id, name, raw_args)) = self.active_tool.take() {
                    let arguments = if raw_args.trim().is_empty() {
                        json!({})
                    } else {
                        serde_json::from_str(&raw_args).map_err(|e| {
                            CoreError::StreamParse(format!("invalid tool_use JSON arguments: {e}"))
                        })?
                    };
                    out.push(StreamEvent::ToolCall(ToolCallRequest {
                        id,
                        name,
                        arguments,
                    }));
                }
            }
            "message_delta" => {
                if let Some(output_tokens) = payload
                    .pointer("/usage/output_tokens")
                    .and_then(Value::as_u64)
                {
                    let input_tokens = self.input_tokens;
                    out.push(StreamEvent::Usage(TokenUsage {
                        input_tokens,
                        output_tokens,
                        total_tokens: input_tokens.saturating_add(output_tokens),
                    }));
                }
                if let Some(reason) = payload
                    .pointer("/delta/stop_reason")
                    .and_then(Value::as_str)
                {
                    out.push(StreamEvent::Finished {
                        stop_reason: Some(reason.to_owned()),
                    });
                }
            }
            "error" => {
                let msg = payload
                    .pointer("/error/message")
                    .and_then(Value::as_str)
                    .unwrap_or("anthropic stream error");
                return Err(CoreError::StreamParse(msg.to_owned()));
            }
            _ => {}
        }

        Ok(())
    }
}

#[derive(Debug, Default)]
pub struct OpenAiSseParser {
    buffer: String,
    pending_tools: BTreeMap<usize, (String, String, String)>,
    finished_emitted: bool,
}

impl OpenAiSseParser {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push_chunk(&mut self, chunk: &str) -> Result<Vec<StreamEvent>, CoreError> {
        self.buffer.push_str(&chunk.replace("\r\n", "\n"));
        let mut out = Vec::new();

        while let Some(pos) = self.buffer.find("\n\n") {
            let block = self.buffer[..pos].to_owned();
            self.buffer.drain(..pos + 2);
            self.parse_block(&block, &mut out)?;
        }

        Ok(out)
    }

    pub fn finish(&mut self) -> Result<Vec<StreamEvent>, CoreError> {
        let mut out = Vec::new();
        if !self.buffer.trim().is_empty() {
            let block = std::mem::take(&mut self.buffer);
            self.parse_block(&block, &mut out)?;
        }
        self.flush_pending_tools(&mut out)?;
        Ok(out)
    }

    fn flush_pending_tools(&mut self, out: &mut Vec<StreamEvent>) -> Result<(), CoreError> {
        let pending = std::mem::take(&mut self.pending_tools);
        for (_, (id, name, raw_args)) in pending {
            let arguments = if raw_args.trim().is_empty() {
                json!({})
            } else {
                serde_json::from_str(&raw_args).map_err(|e| {
                    CoreError::StreamParse(format!("invalid openai tool call JSON: {e}"))
                })?
            };
            out.push(StreamEvent::ToolCall(ToolCallRequest {
                id,
                name,
                arguments,
            }));
        }
        Ok(())
    }

    #[allow(clippy::too_many_lines)]
    fn parse_block(&mut self, block: &str, out: &mut Vec<StreamEvent>) -> Result<(), CoreError> {
        let mut data_lines = Vec::new();
        for line in block.lines() {
            if let Some(data) = line.strip_prefix("data:") {
                data_lines.push(data.trim_start());
            }
        }
        if data_lines.is_empty() {
            return Ok(());
        }

        let payload_str = data_lines.join("\n");
        if payload_str.trim() == "[DONE]" {
            self.flush_pending_tools(out)?;
            if !self.finished_emitted {
                self.finished_emitted = true;
                out.push(StreamEvent::Finished { stop_reason: None });
            }
            return Ok(());
        }

        let payload: Value = serde_json::from_str(&payload_str)
            .map_err(|e| CoreError::StreamParse(format!("invalid openai SSE JSON: {e}")))?;

        if let Some(event_type) = payload.get("type").and_then(Value::as_str) {
            match event_type {
                "response.output_text.delta" => {
                    if let Some(delta) = payload.get("delta").and_then(Value::as_str) {
                        out.push(StreamEvent::TextDelta(delta.to_owned()));
                    }
                    return Ok(());
                }
                "response.completed" => {
                    if let Some(usage) = payload.pointer("/response/usage") {
                        let input = usage
                            .get("input_tokens")
                            .and_then(Value::as_u64)
                            .unwrap_or(0);
                        let output = usage
                            .get("output_tokens")
                            .and_then(Value::as_u64)
                            .unwrap_or(0);
                        let total = usage
                            .get("total_tokens")
                            .and_then(Value::as_u64)
                            .unwrap_or_else(|| input.saturating_add(output));
                        out.push(StreamEvent::Usage(TokenUsage {
                            input_tokens: input,
                            output_tokens: output,
                            total_tokens: total,
                        }));
                    }
                    self.finished_emitted = true;
                    out.push(StreamEvent::Finished {
                        stop_reason: Some("completed".to_owned()),
                    });
                    return Ok(());
                }
                _ => {}
            }
        }

        if let Some(usage) = payload.get("usage").filter(|v| !v.is_null()) {
            let input = usage
                .get("prompt_tokens")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let output = usage
                .get("completion_tokens")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let total = usage
                .get("total_tokens")
                .and_then(Value::as_u64)
                .unwrap_or_else(|| input.saturating_add(output));
            out.push(StreamEvent::Usage(TokenUsage {
                input_tokens: input,
                output_tokens: output,
                total_tokens: total,
            }));
        }

        if let Some(choices) = payload.get("choices").and_then(Value::as_array) {
            for choice in choices {
                if let Some(content) = choice
                    .pointer("/delta/content")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    out.push(StreamEvent::TextDelta(content.to_owned()));
                }

                if let Some(tool_calls) = choice
                    .pointer("/delta/tool_calls")
                    .and_then(Value::as_array)
                {
                    for tc in tool_calls {
                        let idx = tc
                            .get("index")
                            .and_then(Value::as_u64)
                            .and_then(|v| usize::try_from(v).ok())
                            .unwrap_or(0);
                        let entry = self.pending_tools.entry(idx).or_default();
                        if let Some(id) = tc.get("id").and_then(Value::as_str) {
                            id.clone_into(&mut entry.0);
                        }
                        if let Some(name) = tc.pointer("/function/name").and_then(Value::as_str) {
                            name.clone_into(&mut entry.1);
                        }
                        if let Some(args) =
                            tc.pointer("/function/arguments").and_then(Value::as_str)
                        {
                            entry.2.push_str(args);
                        }
                    }
                }

                if let Some(reason) = choice.get("finish_reason").and_then(Value::as_str) {
                    self.flush_pending_tools(out)?;
                    self.finished_emitted = true;
                    out.push(StreamEvent::Finished {
                        stop_reason: Some(reason.to_owned()),
                    });
                }
            }
        }

        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct AnthropicProvider {
    base_url: String,
    secret: String,
    auth_mode: AuthMode,
    http: Client,
}

impl AnthropicProvider {
    pub fn new(secret: impl Into<String>, auth_mode: AuthMode) -> Self {
        Self {
            base_url: "https://api.anthropic.com".to_owned(),
            secret: secret.into(),
            auth_mode,
            http: Client::new(),
        }
    }

    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        base_url
            .into()
            .trim_end_matches('/')
            .clone_into(&mut self.base_url);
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

        let mut body = json!({
            "model": request.model,
            "max_tokens": request.max_tokens.unwrap_or(4096),
            "stream": true,
            "messages": messages,
        });

        if let Some(system) = &request.system {
            body["system"] = json!(system);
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
                        "name": t.name,
                        "description": t.description,
                        "input_schema": t.input_schema,
                    })
                })
                .collect();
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
            _ => req.bearer_auth(&self.secret),
        };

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
}

impl OpenAiProvider {
    pub fn new(secret: impl Into<String>) -> Self {
        Self {
            base_url: "https://api.openai.com".to_owned(),
            secret: secret.into(),
            kind: ProviderKind::OpenAi,
            http: Client::new(),
        }
    }

    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        base_url
            .into()
            .trim_end_matches('/')
            .clone_into(&mut self.base_url);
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

type ScriptedTurn = Vec<Result<StreamEvent, CoreError>>;

#[derive(Debug, Clone)]
pub struct MockProvider {
    turns: Arc<Mutex<VecDeque<ScriptedTurn>>>,
    recorded_requests: Arc<Mutex<Vec<CompletionRequest>>>,
}

impl MockProvider {
    pub fn new(turns: Vec<Vec<Result<StreamEvent, CoreError>>>) -> Self {
        Self {
            turns: Arc::new(Mutex::new(turns.into_iter().collect())),
            recorded_requests: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub async fn recorded_requests(&self) -> Vec<CompletionRequest> {
        self.recorded_requests.lock().await.clone()
    }
}

#[async_trait]
impl LlmProvider for MockProvider {
    fn provider_kind(&self) -> ProviderKind {
        ProviderKind::Custom("mock".to_owned())
    }

    async fn stream_completion(
        &self,
        request: CompletionRequest,
    ) -> Result<ProviderEventStream, CoreError> {
        self.recorded_requests.lock().await.push(request);
        let events = {
            let mut guard = self.turns.lock().await;
            guard.pop_front().ok_or_else(|| {
                CoreError::InvalidConfig("mock provider has no remaining scripted turns".to_owned())
            })?
        };
        Ok(Box::pin(futures_util::stream::iter(events)))
    }
}
