use std::fs;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use agent_core::{
    CompletionRequest, CoreError, LlmProvider, ProviderEventStream, StreamEvent, TokenUsage, Tool,
    ToolContext,
};
use agent_protocol::{ApprovalKind, ProviderKind, ToolOutputEnvelope};
use async_trait::async_trait;
use serde_json::{Value, json};

pub(crate) type TestResult = Result<(), Box<dyn std::error::Error>>;

pub(crate) struct WriteFileStub;

#[async_trait]
impl Tool for WriteFileStub {
    fn name(&self) -> &'static str {
        "write_file"
    }

    fn description(&self) -> &'static str {
        "Writes a file in workspace"
    }

    fn input_schema(&self) -> Value {
        json!({"type": "object", "properties": {"path": {"type": "string"}, "content": {"type": "string"}}})
    }

    fn approval_kind(&self) -> Option<ApprovalKind> {
        Some(ApprovalKind::FileWrite)
    }

    async fn execute(
        &self,
        input: Value,
        ctx: &ToolContext,
    ) -> Result<ToolOutputEnvelope, CoreError> {
        let rel = input.get("path").and_then(Value::as_str).unwrap_or("x.txt");
        let body = input
            .get("content")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let target = ctx.workspace_dir.join(rel);
        fs::write(&target, body)?;
        Ok(ToolOutputEnvelope::from_output(
            Some(0),
            1,
            format!("wrote {}", target.display()),
            String::new(),
        ))
    }
}

pub(crate) struct ConcurrencyTrackingProvider {
    pub in_flight: Arc<AtomicUsize>,
    pub peak: Arc<AtomicUsize>,
}

#[async_trait]
impl LlmProvider for ConcurrencyTrackingProvider {
    fn provider_kind(&self) -> ProviderKind {
        ProviderKind::Custom("tracking".to_owned())
    }

    async fn stream_completion(
        &self,
        _request: CompletionRequest,
    ) -> Result<ProviderEventStream, CoreError> {
        let current = self.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
        let _ = self.peak.fetch_max(current, Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(35)).await;
        self.in_flight.fetch_sub(1, Ordering::SeqCst);

        let events = vec![
            Ok(StreamEvent::TextDelta("scout finding".to_owned())),
            Ok(StreamEvent::Usage(TokenUsage {
                input_tokens: 10,
                output_tokens: 5,
                total_tokens: 15,
            })),
            Ok(StreamEvent::Finished {
                stop_reason: Some("stop".to_owned()),
            }),
        ];
        Ok(Box::pin(futures_util::stream::iter(events)))
    }
}
