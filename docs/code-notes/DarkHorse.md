# DarkHorse Code Notes

- `crates/agent-protocol/src/codec.rs:StdioCodec`: Enforces `max_line_bytes` incrementally during sync and async reads via `fill_buf`/`consume` so unterminated oversized frames fail with `ProtocolError::LineTooLong` without unbounded allocation.
- `crates/agent-protocol/src/jsonrpc.rs:RpcMessage`: Uses a deterministic custom `Deserialize` implementation that validates `jsonrpc == "2.0"` and dispatches requests, responses, and notifications without `#[serde(untagged)]` ambiguity.
- `crates/agent-protocol/src/ids.rs`: Defines newtype wrappers (`ThreadId`, `TurnId`, `ItemId`, `RequestId`, `ApprovalId`, `SubAgentId`) with `FromStr` validation rejecting empty/whitespace IDs.
