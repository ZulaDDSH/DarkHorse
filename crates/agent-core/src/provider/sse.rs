use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::error::CoreError;
use crate::provider::{StreamEvent, TokenUsage, ToolCallRequest, is_truncated_stop};

const MAX_SSE_BLOCK_BYTES: usize = 8 * 1024 * 1024;

fn oversized_sse_error() -> CoreError {
    CoreError::StreamParse(format!(
        "SSE event exceeded the {MAX_SSE_BLOCK_BYTES}-byte buffer limit"
    ))
}

fn drain_block(buffer: &mut String) -> Result<Option<String>, CoreError> {
    let Some(pos) = buffer.find("\n\n") else {
        if buffer.len() > MAX_SSE_BLOCK_BYTES {
            return Err(oversized_sse_error());
        }
        return Ok(None);
    };
    if pos > MAX_SSE_BLOCK_BYTES {
        return Err(oversized_sse_error());
    }
    let block = buffer[..pos].to_owned();
    buffer.drain(..pos + 2);
    Ok(Some(block))
}

/// Appends `chunk` to `buffer` with CRLF normalized to LF. A trailing `\r` is
/// held back in `pending_cr` so a `\r\n` split across two chunks still
/// normalizes.
fn push_normalized(buffer: &mut String, pending_cr: &mut bool, chunk: &str) {
    let mut joined = String::with_capacity(chunk.len() + 1);
    if std::mem::take(pending_cr) {
        joined.push('\r');
    }
    joined.push_str(chunk);
    if joined.ends_with('\r') {
        joined.pop();
        *pending_cr = true;
    }
    buffer.push_str(&joined.replace("\r\n", "\n"));
}

/// Incremental UTF-8 decoder for network byte chunks. Bytes of a multibyte
/// character split across chunks are carried over to the next chunk instead
/// of being replaced with U+FFFD; only genuinely invalid bytes are replaced.
#[derive(Debug, Default)]
pub(crate) struct Utf8ChunkDecoder {
    carry: Vec<u8>,
}

impl Utf8ChunkDecoder {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn decode(&mut self, chunk: &[u8]) -> String {
        self.carry.extend_from_slice(chunk);
        let mut out = String::with_capacity(self.carry.len());
        loop {
            match std::str::from_utf8(&self.carry) {
                Ok(text) => {
                    out.push_str(text);
                    self.carry.clear();
                    break;
                }
                Err(err) => {
                    let valid = err.valid_up_to();
                    out.push_str(&String::from_utf8_lossy(&self.carry[..valid]));
                    if let Some(bad_len) = err.error_len() {
                        out.push(char::REPLACEMENT_CHARACTER);
                        self.carry.drain(..valid + bad_len);
                    } else {
                        self.carry.drain(..valid);
                        break;
                    }
                }
            }
        }
        out
    }

    pub(crate) fn finish(&mut self) -> String {
        let rest = String::from_utf8_lossy(&self.carry).into_owned();
        self.carry.clear();
        rest
    }
}

#[derive(Debug, Default)]
pub struct AnthropicSseParser {
    buffer: String,
    pending_cr: bool,
    current_event: Option<String>,
    active_tool: Option<(String, String, String)>,
    input_tokens: u64,
    cache_read_input_tokens: u64,
    cache_creation_input_tokens: u64,
    finished: bool,
    /// Held until the stop reason shows whether the block was merely cut off.
    tool_error: Option<String>,
}

impl AnthropicSseParser {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push_chunk(&mut self, chunk: &str) -> Result<Vec<StreamEvent>, CoreError> {
        push_normalized(&mut self.buffer, &mut self.pending_cr, chunk);
        let mut out = Vec::new();

        while let Some(block) = drain_block(&mut self.buffer)? {
            self.parse_block(&block, &mut out)?;
        }

        Ok(out)
    }

    pub fn finish(&mut self) -> Result<Vec<StreamEvent>, CoreError> {
        let mut out = Vec::new();
        if std::mem::take(&mut self.pending_cr) {
            self.buffer.push('\r');
        }
        if self.buffer.len() > MAX_SSE_BLOCK_BYTES {
            return Err(oversized_sse_error());
        }
        if !self.buffer.trim().is_empty() {
            let block = std::mem::take(&mut self.buffer);
            self.parse_block(&block, &mut out)?;
        }
        if !self.finished {
            return Err(CoreError::StreamParse(
                self.tool_error
                    .take()
                    .unwrap_or_else(|| "stream ended before a stop reason".to_owned()),
            ));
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
                if let Some(cache_read) = payload
                    .pointer("/message/usage/cache_read_input_tokens")
                    .and_then(Value::as_u64)
                {
                    self.cache_read_input_tokens = cache_read;
                }
                if let Some(cache_create) = payload
                    .pointer("/message/usage/cache_creation_input_tokens")
                    .and_then(Value::as_u64)
                {
                    self.cache_creation_input_tokens = cache_create;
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
                    let parsed = if raw_args.trim().is_empty() {
                        Ok(json!({}))
                    } else {
                        serde_json::from_str(&raw_args)
                    };
                    match parsed {
                        Ok(arguments) => out.push(StreamEvent::ToolCall(ToolCallRequest {
                            id,
                            name,
                            arguments,
                        })),
                        Err(e) => {
                            self.tool_error = Some(format!("invalid tool_use JSON arguments: {e}"));
                        }
                    }
                }
            }
            "message_delta" => {
                if let Some(output_tokens) = payload
                    .pointer("/usage/output_tokens")
                    .and_then(Value::as_u64)
                {
                    let input_tokens = self.input_tokens;
                    let cache_read = payload
                        .pointer("/usage/cache_read_input_tokens")
                        .and_then(Value::as_u64)
                        .unwrap_or(self.cache_read_input_tokens);
                    let cache_create = payload
                        .pointer("/usage/cache_creation_input_tokens")
                        .and_then(Value::as_u64)
                        .unwrap_or(self.cache_creation_input_tokens);
                    let total_input = input_tokens
                        .saturating_add(cache_read)
                        .saturating_add(cache_create);
                    out.push(StreamEvent::Usage(TokenUsage {
                        input_tokens: total_input,
                        output_tokens,
                        total_tokens: total_input.saturating_add(output_tokens),
                        cache_read_input_tokens: cache_read,
                        cache_creation_input_tokens: cache_create,
                        cost_micro_usd: None,
                    }));
                }
                if let Some(reason) = payload
                    .pointer("/delta/stop_reason")
                    .and_then(Value::as_str)
                {
                    if let Some(error) = self.tool_error.take()
                        && !is_truncated_stop(reason)
                    {
                        return Err(CoreError::StreamParse(error));
                    }
                    self.finished = true;
                    out.push(StreamEvent::Finished {
                        stop_reason: Some(reason.to_owned()),
                    });
                }
            }
            "message_stop" => {
                if !self.finished {
                    if let Some(error) = self.tool_error.take() {
                        return Err(CoreError::StreamParse(error));
                    }
                    self.finished = true;
                    out.push(StreamEvent::Finished { stop_reason: None });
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
    pending_cr: bool,
    pending_tools: BTreeMap<usize, (String, String, String)>,
    /// Chat-completions usage is cumulative for the request and some
    /// compatible servers repeat it on several chunks; only the last report
    /// is emitted, when the stream ends.
    pending_usage: Option<TokenUsage>,
    finished_emitted: bool,
}

impl OpenAiSseParser {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push_chunk(&mut self, chunk: &str) -> Result<Vec<StreamEvent>, CoreError> {
        push_normalized(&mut self.buffer, &mut self.pending_cr, chunk);
        let mut out = Vec::new();

        while let Some(block) = drain_block(&mut self.buffer)? {
            self.parse_block(&block, &mut out)?;
        }

        Ok(out)
    }

    pub fn finish(&mut self) -> Result<Vec<StreamEvent>, CoreError> {
        let mut out = Vec::new();
        if std::mem::take(&mut self.pending_cr) {
            self.buffer.push('\r');
        }
        if self.buffer.len() > MAX_SSE_BLOCK_BYTES {
            return Err(oversized_sse_error());
        }
        if !self.buffer.trim().is_empty() {
            let block = std::mem::take(&mut self.buffer);
            self.parse_block(&block, &mut out)?;
        }
        if !self.finished_emitted {
            return Err(CoreError::StreamParse(
                "stream ended before a finish reason".to_owned(),
            ));
        }
        self.flush_pending_tools(&mut out)?;
        if let Some(usage) = self.pending_usage.take() {
            out.push(StreamEvent::Usage(usage));
        }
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
            if let Some(usage) = self.pending_usage.take() {
                out.push(StreamEvent::Usage(usage));
            }
            if !self.finished_emitted {
                self.finished_emitted = true;
                out.push(StreamEvent::Finished { stop_reason: None });
            }
            return Ok(());
        }

        let payload: Value = serde_json::from_str(&payload_str)
            .map_err(|e| CoreError::StreamParse(format!("invalid openai SSE JSON: {e}")))?;

        if let Some(error) = payload.get("error").filter(|v| !v.is_null()) {
            let msg = error
                .get("message")
                .and_then(Value::as_str)
                .or_else(|| error.as_str())
                .unwrap_or("provider stream error");
            return Err(CoreError::StreamParse(msg.to_owned()));
        }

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
                        let cached = usage
                            .pointer("/input_tokens_details/cached_tokens")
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
                            cache_read_input_tokens: cached,
                            cache_creation_input_tokens: 0,
                            cost_micro_usd: None,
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
            let cached = usage
                .pointer("/prompt_tokens_details/cached_tokens")
                .and_then(Value::as_u64)
                .or_else(|| usage.get("prompt_cache_hit_tokens").and_then(Value::as_u64))
                .unwrap_or(0);
            let total = usage
                .get("total_tokens")
                .and_then(Value::as_u64)
                .unwrap_or_else(|| input.saturating_add(output));
            self.pending_usage = Some(TokenUsage {
                input_tokens: input,
                output_tokens: output,
                total_tokens: total,
                cache_read_input_tokens: cached,
                cache_creation_input_tokens: 0,
                cost_micro_usd: None,
            });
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
                    if is_truncated_stop(reason) {
                        // A cut-off reply leaves half-written arguments behind.
                        let _ = self.flush_pending_tools(out);
                    } else {
                        self.flush_pending_tools(out)?;
                    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_decoder_carries_multibyte_char_split_across_chunks() {
        let text = "data: {\"t\":\"hi \u{1F600} there\"}\n\n";
        let bytes = text.as_bytes();
        let emoji_start = text.find('\u{1F600}').unwrap_or_default();
        let mut decoder = Utf8ChunkDecoder::new();
        let mut out = String::new();
        out.push_str(&decoder.decode(&bytes[..emoji_start + 2]));
        out.push_str(&decoder.decode(&bytes[emoji_start + 2..emoji_start + 3]));
        out.push_str(&decoder.decode(&bytes[emoji_start + 3..]));
        out.push_str(&decoder.finish());
        assert_eq!(out, text);
        assert!(!out.contains(char::REPLACEMENT_CHARACTER));
    }

    #[test]
    fn utf8_decoder_replaces_only_invalid_bytes() {
        let mut decoder = Utf8ChunkDecoder::new();
        let mut out = decoder.decode(b"a\xffb\xe2\x82");
        assert_eq!(out, "a\u{FFFD}b");
        out.push_str(&decoder.decode(b"\xac!"));
        assert_eq!(out, "a\u{FFFD}b\u{20AC}!");
        let mut truncated = Utf8ChunkDecoder::new();
        assert_eq!(truncated.decode(b"x\xe2\x82"), "x");
        assert_eq!(truncated.finish(), "\u{FFFD}");
    }

    #[test]
    fn anthropic_parser_keeps_emoji_split_across_network_chunks() {
        let stream = "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"ok \u{1F600}\"}}\n\n";
        let bytes = stream.as_bytes();
        let split = stream.find('\u{1F600}').unwrap_or_default() + 1;
        let mut decoder = Utf8ChunkDecoder::new();
        let mut parser = AnthropicSseParser::new();
        let mut events = parser
            .push_chunk(&decoder.decode(&bytes[..split]))
            .unwrap_or_default();
        events.extend(
            parser
                .push_chunk(&decoder.decode(&bytes[split..]))
                .unwrap_or_default(),
        );
        assert_eq!(
            events,
            vec![StreamEvent::TextDelta("ok \u{1F600}".to_owned())]
        );
    }

    #[test]
    fn crlf_split_across_chunks_still_terminates_events() {
        let mut parser = OpenAiSseParser::new();
        let mut events = parser
            .push_chunk("data: {\"choices\":[{\"delta\":{\"content\":\"a\"}}]}\r")
            .unwrap_or_default();
        events.extend(parser.push_chunk("\n\r").unwrap_or_default());
        events.extend(
            parser
                .push_chunk("\ndata: {\"choices\":[{\"delta\":{\"content\":\"b\"}}]}\r\n\r\n")
                .unwrap_or_default(),
        );
        assert_eq!(
            events,
            vec![
                StreamEvent::TextDelta("a".to_owned()),
                StreamEvent::TextDelta("b".to_owned()),
            ]
        );
    }

    #[test]
    fn openai_repeated_cumulative_usage_is_reported_once() {
        let mut parser = OpenAiSseParser::new();
        let mut events = parser
            .push_chunk(concat!(
                "data: {\"choices\":[{\"delta\":{\"content\":\"a\"}}],",
                "\"usage\":{\"prompt_tokens\":10,\"completion_tokens\":1,\"total_tokens\":11}}\n\n",
                "data: {\"choices\":[{\"delta\":{\"content\":\"b\"},\"finish_reason\":\"stop\"}],",
                "\"usage\":{\"prompt_tokens\":10,\"completion_tokens\":2,\"total_tokens\":12}}\n\n",
                "data: [DONE]\n\n",
            ))
            .unwrap_or_default();
        events.extend(parser.finish().unwrap_or_default());
        let usages: Vec<&TokenUsage> = events
            .iter()
            .filter_map(|event| match event {
                StreamEvent::Usage(usage) => Some(usage),
                _ => None,
            })
            .collect();
        assert_eq!(usages.len(), 1);
        assert_eq!(usages[0].output_tokens, 2);
        assert_eq!(usages[0].total_tokens, 12);
    }

    #[test]
    fn openai_usage_without_done_is_flushed_on_finish() {
        let mut parser = OpenAiSseParser::new();
        let mut events = parser
            .push_chunk(concat!(
                "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
                "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":3,\"completion_tokens\":4}}\n\n",
            ))
            .unwrap_or_default();
        assert_eq!(events, vec![finished("stop")]);
        events.extend(parser.finish().unwrap_or_default());
        assert!(matches!(
            events.as_slice(),
            [
                StreamEvent::Finished { .. },
                StreamEvent::Usage(TokenUsage {
                    input_tokens: 3,
                    output_tokens: 4,
                    ..
                })
            ]
        ));
    }

    fn finished(reason: &str) -> StreamEvent {
        StreamEvent::Finished {
            stop_reason: Some(reason.to_owned()),
        }
    }

    fn is_stream_error<T>(result: &Result<T, CoreError>, needle: &str) -> bool {
        matches!(result, Err(CoreError::StreamParse(msg)) if msg.contains(needle))
    }

    #[test]
    fn openai_error_payload_before_done_fails_the_stream() {
        let mut parser = OpenAiSseParser::new();
        let result = parser.push_chunk(concat!(
            "data: {\"error\":{\"message\":\"model runner crashed\"}}\n\n",
            "data: [DONE]\n\n",
        ));
        assert!(is_stream_error(&result, "model runner crashed"));
    }

    #[test]
    fn openai_stream_without_a_terminator_is_an_error() {
        for body in [
            "",
            "data: {\"choices\":[{\"delta\":{\"content\":\"partial\"}}]}\n\n",
        ] {
            let mut parser = OpenAiSseParser::new();
            assert!(parser.push_chunk(body).is_ok());
            assert!(is_stream_error(&parser.finish(), "before a finish reason"));
        }
    }

    #[test]
    fn openai_length_cutoff_drops_the_half_written_tool_call() {
        let mut parser = OpenAiSseParser::new();
        let events = parser.push_chunk(concat!(
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"c1\",",
            "\"function\":{\"name\":\"ls\",\"arguments\":\"{\\\"dir\\\":\"}}]},",
            "\"finish_reason\":\"length\"}]}\n\n",
        ));
        assert_eq!(events.ok(), Some(vec![finished("length")]));
        assert_eq!(parser.finish().ok(), Some(Vec::new()));
    }

    const CUT_TOOL_USE: &str = concat!(
        "data: {\"type\":\"content_block_start\",\"content_block\":",
        "{\"type\":\"tool_use\",\"id\":\"t1\",\"name\":\"ls\"}}\n\n",
        "data: {\"type\":\"content_block_delta\",\"delta\":",
        "{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"dir\\\":\"}}\n\n",
        "data: {\"type\":\"content_block_stop\"}\n\n",
    );

    #[test]
    fn anthropic_max_tokens_inside_tool_use_reports_the_stop_reason() {
        let mut parser = AnthropicSseParser::new();
        assert_eq!(parser.push_chunk(CUT_TOOL_USE).ok(), Some(Vec::new()));
        let events = parser.push_chunk(
            "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"max_tokens\"}}\n\n",
        );
        assert_eq!(events.ok(), Some(vec![finished("max_tokens")]));
        assert_eq!(parser.finish().ok(), Some(Vec::new()));
    }

    #[test]
    fn anthropic_bad_tool_json_still_fails_a_complete_reply() {
        let mut parser = AnthropicSseParser::new();
        assert!(parser.push_chunk(CUT_TOOL_USE).is_ok());
        let result = parser.push_chunk(
            "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\"}}\n\n",
        );
        assert!(is_stream_error(&result, "invalid tool_use JSON"));
    }

    #[test]
    fn anthropic_stream_without_a_stop_reason_is_an_error() {
        let mut parser = AnthropicSseParser::new();
        assert!(
            parser
                .push_chunk("data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"a\"}}\n\n")
                .is_ok()
        );
        assert!(is_stream_error(&parser.finish(), "before a stop reason"));
    }

    #[test]
    fn oversized_sse_events_are_rejected() {
        let huge = format!("data: {}", "x".repeat(MAX_SSE_BLOCK_BYTES + 1));
        let mut anthropic = AnthropicSseParser::new();
        assert!(is_stream_error(
            &anthropic.push_chunk(&huge),
            "buffer limit"
        ));
        let mut openai = OpenAiSseParser::new();
        assert!(is_stream_error(&openai.push_chunk(&huge), "buffer limit"));
    }
}
