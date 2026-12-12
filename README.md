# DarkHorse

**DarkHorse** is a high-performance Rust AI coding and agent runtime that combines:

- **Modular Core (`agent-core`)** — OAuth 2.0 + PKCE and CLI connectors, streaming Anthropic & OpenAI/OpenAI-compatible providers, crash-resilient JSONL session persistence, deterministic head/tail truncation, and token-budget context compaction.
- **Bidirectional Harness & Sandbox (`agent-harness`)** — a single canonicalized `PolicyEngine` chokepoint, interactive `ApprovalBroker` interrupts, workspace rules injection (`AGENTS.md` / `CLAUDE.md`), and JSON-RPC 2.0 `stdio` + WebSocket (`/ws`) app-servers.
- **Repo, Shell & MCP Tools (`agent-tools`)** — workspace-confined file read/write/edit, `.gitignore`-aware glob & regex search, git status/diff/worktree helpers, bounded shell execution, and an MCP client/manager supporting both `stdio` and Streamable HTTP transports.
- **Bounded Multi-Agent Swarm (`agent-swarm`)** — parallel read-only `Explorer` scouts (`JoinSet` + `Semaphore`) feeding a single write-gated `Implementer` and optional `Verifier`, strictly narrowing parent sandbox policies and enforcing step, token, concurrency, and timeout budgets.
- **Desktop Studio & Swarm Board (`agent-desktop`)** — an embedded dark-mode studio UI (`darkhorse-desktop`) connected to `agent-harness` over WebSocket with live Overview, Swarm Board, Members, Dependency Graph, Chat & Threads, Diffs, Approvals, and Connectors & MCP tabs.

Track roadmap progress on the [DarkHorse Roadmap Kanban Board](https://github.com/orgs/ZulaDDSH/projects/1).

---

## Workspace Layout

| Crate | Purpose |
| --- | --- |
| `crates/agent-protocol` | Newtype IDs, bidirectional JSON-RPC 2.0 framing, `HarnessEvent` lifecycle events, approval types, `ToolOutputEnvelope`, connector/MCP wire types, RPC method constants/payloads, and bounded sync/async `StdioCodec`. |
| `crates/agent-core` | `CredentialStore`, OAuth 2.0 + PKCE (`S256`) loopback/device-code flows, `AuthResolver`, streaming `LlmProvider` clients (`AnthropicProvider`, `OpenAiProvider`, `OpenAiCompatibleProvider`, `MockProvider`), `Tool`/`ToolRegistry`, `SkillLoader`, `JsonlSessionStore`, `truncate_head_tail`, and `ContextCompactor`. |
| `crates/agent-harness` | Single `PolicyEngine` chokepoint (`SandboxPolicy`), `ApprovalBroker`, `HarnessRuntime` (`execute_tool_with_policy`, thread/turn lifecycle), and `StdioServer` / `WsServer`. |
| `crates/agent-tools` | Built-in `ReadFileTool`, `WriteFileTool`, `EditFileTool`, `GlobFilesTool`, `GrepSearchTool`, `GitStatusTool`, `GitDiffTool`, `GitWorktreeHelper`, `ShellExecTool`, and `McpClient`/`McpToolAdapter`/`McpManager`. |
| `crates/agent-swarm` | `SwarmCoordinator`, `derive_child_policy`, bounded parallel `Explorer` -> `Implementer` -> `Verifier` execution, and live `SwarmProgress` reporting. |
| `crates/agent-cli` | `darkhorse` CLI binary (`run`, `chat`, `serve`, `auth`, `mcp`, `swarm`, `threads`). |
| `crates/agent-desktop` | `darkhorse-desktop` studio server + embedded dark-mode web UI bridging to `agent-harness`. |

## Engineering Standards

- `#![forbid(unsafe_code)]` across every crate and `[lints] workspace = true`.
- Structured `thiserror` error enums (`#[non_exhaustive]`) in library crates; `anyhow` at binary entry points.
- Zero `.unwrap()`, `.expect()`, or `panic!()` in production code.
- No `std::sync::MutexGuard` held across `.await` points.
- Single `PolicyEngine` + `ApprovalBroker` chokepoint for both single-agent and swarm tool calls.
- Bounded I/O everywhere: line-length-capped NDJSON codecs, bounded buffers, and deterministic `truncate_head_tail` output envelopes.

---

## Connectors: OAuth 2.0 + PKCE (Preferred) & CLI Options

DarkHorse resolves credentials in strict precedence order:

1. Explicit CLI overrides (`--api-key`, `--auth-mode`, `--cli-binary`)
2. Stored OAuth 2.0 token in `CredentialStore` (automatically refreshed when expired)
3. Provider environment variables (`ANTHROPIC_API_KEY`, `OPENAI_API_KEY`, `DARKHORSE_API_KEY`)
4. CLI-backed connector (`--cli-binary` / `DARKHORSE_CLI_BINARY`)
5. Explicit `Unauthenticated` error (never a silent no-op)

```bash
# Preferred: OAuth 2.0 + PKCE (S256) with local loopback callback
darkhorse auth login anthropic --mode oauth \
  --client-id <client-id> \
  --auth-url <authorize-url> \
  --token-url <token-url>

# Device Code OAuth flow (headless / remote environments)
darkhorse auth login openai --mode oauth --device-code \
  --client-id <client-id> \
  --token-url <token-url>

# API key or CLI-backed connector registration
darkhorse auth login anthropic --mode api-key --api-key <key>
darkhorse auth login anthropic --mode cli --cli-binary claude

# Inspect connector status or remove stored credentials
darkhorse auth status
darkhorse auth logout anthropic
```

MCP servers support both local `stdio` and remote Streamable HTTP with OAuth Bearer injection from `CredentialStore` or custom headers:

```bash
darkhorse mcp add fs --stdio "npx -y @modelcontextprotocol/server-filesystem ."
darkhorse mcp add linear --http https://mcp.linear.app/sse --oauth-provider openai
darkhorse mcp list
darkhorse mcp toggle linear --enabled true
darkhorse mcp test fs
```

---

## Quickstart

### Build, Lint, and Test

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

### Run the CLI & Swarm

```bash
# Single-turn coding run (interactive approvals by default; pass --auto-approve to skip prompts)
cargo run -p agent-cli -- run "Summarize the workspace crates" --workspace . --provider mock

# Interactive terminal REPL with JSONL persistence (/threads, /resume <id>, /status, /exit)
cargo run -p agent-cli -- chat --workspace .

# Bounded multi-agent swarm run (Explorer -> Implementer -> Verifier)
cargo run -p agent-cli -- swarm run "Audit error handling across crates" \
  --max-concurrency 4 --max-steps 8 --max-tokens 120000 --timeout-ms 120000

# List persisted threads
cargo run -p agent-cli -- threads list
```

### Run the App-Server & Desktop Studio UI

Start the bidirectional JSON-RPC 2.0 WebSocket harness server in one terminal:

```bash
cargo run -p agent-cli -- serve --ws 127.0.0.1:7878 --workspace .
```

Start the DarkHorse Desktop Studio UI in a second terminal and open it in your browser:

```bash
cargo run -p agent-desktop -- --harness-url ws://127.0.0.1:7878/ws --open
```

---

## Project Board

- GitHub Kanban Roadmap: <https://github.com/orgs/ZulaDDSH/projects/1>
