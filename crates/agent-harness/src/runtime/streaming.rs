use agent_core::{ChatMessage, CompletionRequest, StreamEvent, ToolCallRequest};
use agent_protocol::{HarnessEvent, ItemId, ThreadId, TurnId};
use futures_util::StreamExt as _;
use tokio::sync::watch;

use crate::error::HarnessError;
use crate::runtime::HarnessRuntime;

pub(crate) struct StreamedCompletion {
    pub(crate) assistant_text: String,
    pub(crate) tool_calls: Vec<ToolCallRequest>,
}

impl HarnessRuntime {
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn stream_completion_for_turn(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        model: &str,
        system_prompt: Option<String>,
        messages: &[ChatMessage],
        tool_specs: &[agent_core::ToolSpec],
        cancel_rx: &watch::Receiver<bool>,
    ) -> Result<StreamedCompletion, HarnessError> {
        let req = CompletionRequest {
            model: model.to_owned(),
            system: system_prompt.clone(),
            messages: messages.to_vec(),
            tools: tool_specs.to_vec(),
            max_tokens: None,
            temperature: None,
        };

        let mut stream = self.provider.stream_completion(req).await?;
        let text_item_id = ItemId::new_v4();
        let mut assistant_text = String::new();
        let mut tool_calls: Vec<ToolCallRequest> = Vec::new();

        while let Some(item) = stream.next().await {
            if *cancel_rx.borrow() {
                return Err(HarnessError::TurnCancelled {
                    turn_id: turn_id.clone(),
                });
            }
            match item? {
                StreamEvent::TextDelta(delta) => {
                    assistant_text.push_str(&delta);
                    let _ = self.event_tx.send(HarnessEvent::TextDelta {
                        thread_id: thread_id.clone(),
                        turn_id: turn_id.clone(),
                        item_id: text_item_id.clone(),
                        delta,
                    });
                }
                StreamEvent::ToolCall(call) => {
                    tool_calls.push(call);
                }
                StreamEvent::Usage(_) | StreamEvent::Finished { .. } | _ => {}
            }
        }

        Ok(StreamedCompletion {
            assistant_text,
            tool_calls,
        })
    }
}
