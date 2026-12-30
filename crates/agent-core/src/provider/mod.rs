pub mod cli;
mod clients;
mod ollama;
mod sse;

use std::collections::VecDeque;
use std::pin::Pin;
use std::sync::Arc;

use agent_protocol::{AccessMode, ProviderKind};
use async_trait::async_trait;
use futures_util::Stream;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::Mutex;

use crate::error::CoreError;

pub use cli::{CliProvider, CliStreamFormat};
pub use clients::{AnthropicProvider, OpenAiCompatibleProvider, OpenAiProvider};
pub use sse::{AnthropicSseParser, OpenAiSseParser};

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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_effort: Option<String>,
    #[serde(skip)]
    pub session_id: Option<String>,
    #[serde(skip)]
    pub access_mode: Option<AccessMode>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenUsage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub total_tokens: u64,
    #[serde(default)]
    pub cache_read_input_tokens: u64,
    #[serde(default)]
    pub cache_creation_input_tokens: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_micro_usd: Option<u64>,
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

/// Whether a stop reason means the reply was cut off or failed.
pub fn is_truncated_stop(reason: &str) -> bool {
    matches!(
        reason,
        "length" | "max_tokens" | "model_context_window_exceeded" | "error"
    )
}

#[async_trait]
pub trait LlmProvider: Send + Sync {
    fn provider_kind(&self) -> ProviderKind;

    async fn stream_completion(
        &self,
        request: CompletionRequest,
    ) -> Result<ProviderEventStream, CoreError>;

    /// Context window the server serves `model` with, when it can report one.
    async fn context_window(&self, model: &str) -> Option<u64> {
        let _ = model;
        None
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
