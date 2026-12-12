# DarkHorse — Project Rules & Coding Standards

## Workspace Layout

This repository is a Cargo workspace (edition 2024, MSRV 1.85) with seven crates:

- `crates/agent-protocol`: Wire types, JSON-RPC 2.0 framing, newtype IDs, lifecycle events, approval types, tool envelopes, connector/MCP configs, and stdio codec.
- `crates/agent-core`: Core domain logic, configuration, thread/session state, and storage.
- `crates/agent-harness`: Execution loop, LLM provider integration, context compaction, and approval orchestration.
- `crates/agent-tools`: Built-in tool implementations (filesystem, shell, search, MCP bridge).
- `crates/agent-swarm`: Multi-agent coordination and parallel task execution.
- `crates/agent-cli`: Command-line interface and stdio/server entry points.
- `crates/agent-desktop`: Desktop UI host / bridge.

## Coding Standards

1. **No `unsafe` code**: Every crate must declare `#![forbid(unsafe_code)]` and inherit `[lints] workspace = true`.
2. **No panics in non-test code**: `.unwrap()`, `.expect()`, and `panic!()` are denied by workspace Clippy lints outside `#[cfg(test)]`. Return structured errors instead.
3. **Structured errors**: Library crates use `thiserror` for typed error enums; binary crates may use `anyhow` at the top level.
4. **API evolution**: Public enums in `agent-protocol` (and public cross-crate boundaries) must be marked `#[non_exhaustive]`.
5. **Formatting & lints**: All changes must pass:
   - `cargo fmt --check`
   - `cargo clippy --all-targets -- -D warnings`
   - `cargo test --workspace`
6. **Bounded I/O**: Wire codecs and tool outputs must enforce explicit byte/line bounds to prevent unbounded memory growth.
7. **Testing**: Every crate should include unit tests covering happy paths, error paths, and serialization round-trips where applicable.
