# DarkHorse

**DarkHorse** is a high-performance Rust AI coding and agent runtime that combines:

- **Modular Core (`agent-core`)** — OAuth 2.0 + PKCE and CLI connectors, streaming Anthropic & OpenAI/OpenAI-compatible providers, crash-resilient JSONL session persistence, deterministic head/tail truncation, and token-budget context compaction.
- **Bidirectional Harness & Sandbox (`agent-harness`)** — a single canonicalized `PolicyEngine` chokepoint, interactive `ApprovalBroker` interrupts, workspace rules injection (`AGENTS.md` / `CLAUDE.md`), and JSON-RPC 2.0 `stdio` + WebSocket (`/ws`) app-servers.
- **Repo, Shell & MCP Tools (`agent-tools`)** — workspace-confined file read/write/edit, `.gitignore`-aware glob & regex search, git status/diff/worktree helpers, bounded shell execution, and an MCP client/manager supporting both `stdio` and Streamable HTTP transports.
- **Bounded Multi-Agent Swarm (`agent-swarm`)** — parallel read-only `Explorer` scouts (`JoinSet` + `Semaphore`) feeding a single write-gated `Implementer` and optional `Verifier`, strictly narrowing parent sandbox policies and enforcing step, token, concurrency, and timeout budgets.
- **Hierarchy & Master Control (`agent-control`)** — a `Project -> Session -> Thread` state model with typed `TaskDag` planning, a single `MasterController` orchestration authority per session, isolated git worktree workers, and a verification gate (`cargo fmt`/`clippy`/`test`) before changes merge back.
- **Native Desktop Studio (`agent-desktop`)** — an `eframe`/`egui` desktop window (`darkhorse-studio`) connected to `agent-harness` over WebSocket: flat matte dark UI, `Project → Session → Thread` tree, streaming chat with collapsible tool envelopes, approval queue/modal, read-only Task DAG plus session budget, and connector/MCP status.

Track roadmap progress on the [DarkHorse Roadmap Kanban Board](https://github.com/orgs/ZulaDDSH/projects/1).

---

## Workspace Layout

| Crate | Purpose |
| --- | --- |
| `crates/agent-protocol` | Pure synchronous wire types: newtype IDs, bidirectional JSON-RPC 2.0 framing, `HarnessEvent` lifecycle events, approval types, `ToolOutputEnvelope`, connector/MCP wire types, `Project`/`Session`/`Thread` hierarchy state, RPC method payloads, and a bounded sync `StdioCodec` (zero async/runtime dependencies). |
| `crates/agent-core` | `CredentialStore`, OAuth 2.0 + PKCE (`S256`) loopback/device-code flows, `AuthResolver`, streaming `LlmProvider` clients (`AnthropicProvider`, `OpenAiProvider`, `OpenAiCompatibleProvider`, `MockProvider`), `Tool`/`ToolRegistry`, `SkillLoader`, `JsonlSessionStore`, `truncate_head_tail`, and `ContextCompactor`. |
| `crates/agent-harness` | Single `PolicyEngine` chokepoint (`SandboxPolicy`), `ApprovalBroker`, `HarnessRuntime` (`execute_tool_with_policy`, thread/turn lifecycle), and `StdioServer` / `WsServer`. |
| `crates/agent-tools` | Built-in `ReadFileTool`, `WriteFileTool`, `EditFileTool`, `GlobFilesTool`, `GrepSearchTool`, `GitStatusTool`, `GitDiffTool`, `GitWorktreeHelper`, `ShellExecTool`, and `McpClient`/`McpToolAdapter`/`McpManager`. |
| `crates/agent-swarm` | `SwarmCoordinator`, `derive_child_policy`, bounded parallel `Explorer` -> `Implementer` -> `Verifier` execution, and live `SwarmProgress` reporting. |
| `crates/agent-control` | `MasterController` (typed `TaskDag` planning, bounded worker dispatch, approval escalation, verification gate, worktree merge), `HeuristicPlanner`, `VerificationGate`, and `WorktreeManager`. |
| `crates/agent-cli` | `darkhorse` CLI binary (`run`, `chat`, `serve`, `auth`, `mcp`, `swarm`, `threads`, `project`, `session`, `thread`, `control`). |
| `crates/agent-desktop` | `darkhorse-desktop` native `eframe`/`egui` client (no HTTP server, no browser assets): hierarchy sidebar, streaming chat + tool envelopes, approval queue/modal, read-only Task DAG + session budget, connector/MCP status — all driven by the bridge to `agent-harness`. |

## Engineering Standards

- `#![forbid(unsafe_code)]` across every crate and `[lints] workspace = true`.
- Structured `thiserror` error enums (`#[non_exhaustive]`) in library crates; `anyhow` at binary entry points.
- Zero `.unwrap()`, `.expect()`, or `panic!()` in production code.
- No `std::sync::MutexGuard` held across `.await` points.
- Single `PolicyEngine` + `ApprovalBroker` chokepoint for both single-agent and swarm tool calls.
- Bounded I/O everywhere: line-length-capped NDJSON codecs, bounded buffers, bounded hierarchy listings, and deterministic `truncate_head_tail` output envelopes.
- `agent-protocol` stays pure and synchronous; async framing adapters live in `agent-core::codec` and are shared by the harness server and MCP clients.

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

### Project → Session → Thread & Master Control

The three-tier hierarchy persists under the OS config dir:
`<config>/projects/<project_id>/sessions/<session_id>/threads/<thread_id>.jsonl`.

```bash
# Create a project (records AGENTS.md / CLAUDE.md rules and the workspace root)
cargo run -p agent-cli -- project create darkhorse --workspace .
cargo run -p agent-cli -- project list

# Open a session inside that project
cargo run -p agent-cli -- session create <project-id> "runtime hardening"

# Plan a typed Task DAG (scout -> coder -> verifier, deterministic and bounded)
cargo run -p agent-cli -- control plan <session-id> "refactor crates/agent-core"

# Dispatch bounded workers, run the verification gate, then finalize the session
cargo run -p agent-cli -- control run <session-id> --provider mock --auto-approve --skip-gate

# Inspect session status, plan, threads, and budgets
cargo run -p agent-cli -- control status <session-id>
cargo run -p agent-cli -- thread list <session-id>
```

`control run` without `--auto-approve` denies gated tool calls (it never blocks on stdin);
add `--use-worktrees` to isolate coder workers in git worktrees that are only merged
back after the `cargo fmt`/`cargo clippy`/`cargo test` gate passes.

### Run the App-Server & Native Desktop Studio

Start the bidirectional JSON-RPC 2.0 WebSocket harness server in one terminal:

```bash
cargo run -p agent-cli -- serve --ws 127.0.0.1:7878 --workspace .
```

Open the native DarkHorse window in a second terminal (it reconnects automatically):

```bash
cargo run -p agent-desktop -- --harness-url ws://127.0.0.1:7878/ws
```

Pass `--spawn-harness` to let the window start a local `darkhorse serve` child process itself
(`--workspace <dir>` selects the workspace it serves).

---

## Install & Launch

`scripts/install.sh` builds the release binaries and installs them into `${PREFIX:-$HOME/.local/bin}`.

```bash
# Default prefix (~/.local/bin)
scripts/install.sh

# Custom prefix
scripts/install.sh --prefix /usr/local/bin

# Launch the native window (harness must be running, or add --spawn-harness)
darkhorse-studio --harness-url ws://127.0.0.1:7878/ws
```

On Linux the installer also writes `~/.local/share/applications/darkhorse.desktop`, so DarkHorse
launches straight from the application menu. `scripts/uninstall.sh [--prefix <dir>]` removes the
binaries and the launcher.

### Linux build dependencies

The native window needs X11/Wayland, xkbcommon, and OpenGL development packages:

```bash
# Debian / Ubuntu
sudo apt-get install -y build-essential pkg-config libx11-dev libxkbcommon-dev libwayland-dev libgl1-mesa-dev
# Fedora
sudo dnf install -y gcc pkgconf-pkg-config libX11-devel libxkbcommon-devel wayland-devel mesa-libGL-devel
# Arch
sudo pacman -S --needed base-devel pkgconf libx11 libxkbcommon wayland mesa
```

`scripts/install.sh` checks these with `pkg-config` and fails fast with the list above when one is
missing.

---

## Project Board

- GitHub Kanban Roadmap: <https://github.com/orgs/ZulaDDSH/projects/1>
