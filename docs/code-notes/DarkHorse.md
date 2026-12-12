# DarkHorse Code Notes

- `crates/agent-protocol/src/codec.rs:StdioCodec`: Enforces `max_line_bytes` incrementally during sync and async reads via `fill_buf`/`consume` so unterminated oversized frames fail with `ProtocolError::LineTooLong` without unbounded allocation.
- `crates/agent-protocol/src/jsonrpc.rs:RpcMessage`: Uses a deterministic custom `Deserialize` implementation that validates `jsonrpc == "2.0"` and dispatches requests, responses, and notifications without `#[serde(untagged)]` ambiguity.
- `crates/agent-protocol/src/ids.rs`: Defines newtype wrappers (`ThreadId`, `TurnId`, `ItemId`, `RequestId`, `ApprovalId`, `SubAgentId`) with `FromStr` validation rejecting empty/whitespace IDs.
- `crates/agent-core/src/auth.rs:AuthResolver`: Resolves provider credentials in strict order: CLI override -> stored OAuth token (auto-refreshing if expired) -> environment API key -> CLI binary connector -> `CoreError::Unauthenticated`.
- `crates/agent-core/src/provider.rs`: Provides streaming SSE parsers (`AnthropicSseParser`, `OpenAiSseParser`) and `LlmProvider` implementations (`AnthropicProvider`, `OpenAiProvider`, `OpenAiCompatibleProvider`, `MockProvider`) without holding locks across `.await`.
- `crates/agent-core/src/session.rs:JsonlSessionStore`: Appends one JSON frame per line per `ThreadId`; discards an incomplete trailing line on crash recovery while returning `CoreError::SessionCorrupted` on mid-file corruption.
- `crates/agent-core/src/truncation.rs:truncate_head_tail`: Deterministically preserves head and tail content with a middle omission marker while respecting byte, line, and UTF-8 character boundaries.
