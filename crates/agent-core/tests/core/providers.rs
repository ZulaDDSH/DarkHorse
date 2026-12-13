use agent_core::provider::{AnthropicSseParser, OpenAiSseParser};
use agent_core::{
    ChatMessage, CompletionRequest, LlmProvider, MockProvider, OpenAiCompatibleProvider,
    StreamEvent, TokenUsage, ToolCallRequest,
};
use futures_util::StreamExt as _;
use serde_json::json;

use crate::common::{TestResult, spawn_one_shot_http_server};

#[tokio::test]
async fn sse_parsers_and_providers_stream_events() -> TestResult {
    let mut anth = AnthropicSseParser::new();
    let anth_sse = concat!(
        "event: message_start\n",
        "data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":12}}}\n\n",
        "event: content_block_delta\n",
        "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"Hi \"}}\n\n",
        "event: content_block_start\n",
        "data: {\"type\":\"content_block_start\",\"content_block\":{\"type\":\"tool_use\",\"id\":\"tu_1\",\"name\":\"read_file\"}}\n\n",
        "event: content_block_delta\n",
        "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"path\\\":\\\"a.rs\\\"}\"}}\n\n",
        "event: content_block_stop\n",
        "data: {\"type\":\"content_block_stop\"}\n\n",
        "event: message_delta\n",
        "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\"},\"usage\":{\"output_tokens\":8}}\n\n"
    );
    let anth_events = anth.push_chunk(anth_sse)?;
    assert!(anth_events.contains(&StreamEvent::TextDelta("Hi ".to_owned())));
    assert!(
        anth_events.contains(&StreamEvent::ToolCall(ToolCallRequest {
            id: "tu_1".to_owned(),
            name: "read_file".to_owned(),
            arguments: json!({"path": "a.rs"}),
        }))
    );
    assert!(anth_events.contains(&StreamEvent::Usage(TokenUsage {
        input_tokens: 12,
        output_tokens: 8,
        total_tokens: 20,
    })));
    assert!(anth_events.contains(&StreamEvent::Finished {
        stop_reason: Some("tool_use".to_owned()),
    }));

    let mut oai = OpenAiSseParser::new();
    let oai_sse = concat!(
        "data: {\"choices\":[{\"delta\":{\"content\":\"Hello\"}}]}\n\n",
        "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"function\":{\"name\":\"ls\",\"arguments\":\"{\\\"dir\\\":\"}}]}}]}\n\n",
        "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"\\\".\\\"}\"}}]},\"finish_reason\":\"tool_calls\"}]}\n\n",
        "data: {\"usage\":{\"prompt_tokens\":10,\"completion_tokens\":5,\"total_tokens\":15}}\n\n",
        "data: [DONE]\n\n"
    );
    let oai_events = oai.push_chunk(oai_sse)?;
    assert!(oai_events.contains(&StreamEvent::TextDelta("Hello".to_owned())));
    assert!(oai_events.contains(&StreamEvent::ToolCall(ToolCallRequest {
        id: "call_1".to_owned(),
        name: "ls".to_owned(),
        arguments: json!({"dir": "."}),
    })));
    assert!(oai_events.contains(&StreamEvent::Usage(TokenUsage {
        input_tokens: 10,
        output_tokens: 5,
        total_tokens: 15,
    })));

    let (sse_port, _sse_srv) = spawn_one_shot_http_server(
        "data: {\"choices\":[{\"delta\":{\"content\":\"streamed\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n".to_owned(),
        "text/event-stream",
    )
    .await?;
    let compat = OpenAiCompatibleProvider::new(format!("http://127.0.0.1:{sse_port}"), "test-key");
    let mut stream = compat
        .stream_completion(CompletionRequest {
            model: "local-model".to_owned(),
            system: Some("sys".to_owned()),
            messages: vec![ChatMessage::user("hi")],
            tools: Vec::new(),
            max_tokens: Some(64),
            temperature: None,
        })
        .await?;
    let mut collected = Vec::new();
    while let Some(item) = stream.next().await {
        collected.push(item?);
    }
    assert!(collected.contains(&StreamEvent::TextDelta("streamed".to_owned())));

    let mock = MockProvider::new(vec![vec![
        Ok(StreamEvent::TextDelta("deterministic".to_owned())),
        Ok(StreamEvent::Finished {
            stop_reason: Some("stop".to_owned()),
        }),
    ]]);
    let mut mock_stream = mock
        .stream_completion(CompletionRequest {
            model: "mock".to_owned(),
            system: None,
            messages: vec![ChatMessage::user("ping")],
            tools: Vec::new(),
            max_tokens: None,
            temperature: None,
        })
        .await?;
    let first = mock_stream.next().await.transpose()?;
    assert_eq!(
        first,
        Some(StreamEvent::TextDelta("deterministic".to_owned()))
    );
    assert_eq!(mock.recorded_requests().await.len(), 1);

    Ok(())
}
