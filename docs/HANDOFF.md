# DarkHorse — Session Handoff

## 1. What Is Built & Verified

All 7 workspace crates in `e:\AI APP` (Cargo workspace, edition 2024, MSRV 1.85, `#![forbid(unsafe_code)]`, `[lints] workspace = true`, zero `.unwrap()`/`.expect()` in production code, zero `std::sync::MutexGuard` across `.await`) are implemented, refactored into domain subdirectories, and verified:

| Crate | Highlights |
| --- | --- |
| `crates/agent-protocol` | Newtype IDs (`ThreadId`, `TurnId`, `ItemId`, `RequestId`, `ApprovalId`, `SubAgentId`), bidirectional JSON-RPC 2.0 wire types (`RpcMessage`), all 11 `HarnessEvent` variants, `ApprovalRequest`/`ApprovalKind`/`ApprovalDecision`, `ToolOutputEnvelope`, connector/MCP wire types (`AuthMode`, `ProviderKind`, `ConnectorStatus`, `McpServerConfig`, `McpTransport`), 10 RPC method constants/payloads, and bounded sync/async `StdioCodec`. |
| `crates/agent-core` | `CredentialStore` (OS config dir, restrictive permissions), real OAuth 2.0 + PKCE (`S256`) with loopback callback server (`127.0.0.1:<port>/callback`), token exchange/refresh + Device Code flow, `AuthOverrides` + `AuthResolver` precedence (`CLI override -> OAuth -> Env -> CLI binary -> Unauthenticated`), streaming `AnthropicProvider` / `OpenAiProvider` / `OpenAiCompatibleProvider` / `MockProvider` + SSE parsers, `Tool`/`ToolRegistry`, `SkillLoader` (`SKILL.md`, `AGENTS.md`, `CLAUDE.md`), crash-resilient `JsonlSessionStore`, deterministic `truncate_head_tail`, and `ContextCompactor`. |
| `crates/agent-tools` | Workspace-confined `ReadFileTool`, `WriteFileTool`, `EditFileTool`, `.gitignore`-aware `GlobFilesTool` & `GrepSearchTool`, `GitStatusTool`, `GitDiffTool`, `GitWorktreeHelper`, bounded `ShellExecTool` (`timeout_ms` + `truncate_head_tail`), and `McpClient` (`Stdio` + `StreamableHttp` with OAuth Bearer injection & CLI headers) + `McpToolAdapter` + `McpManager`. |
| `crates/agent-harness` | Single `PolicyEngine` chokepoint (`SandboxPolicy` with strict path canonicalization and read-only enforcement), bidirectional `ApprovalBroker` (oneshot pause/resume, `ApproveForSession` cache, timeout), `HarnessRuntime` (`execute_tool_with_policy`, thread/turn loop, rules injection, JSONL persistence), and `StdioServer` + `WsServer` (`/ws`, `/health`). |
| `crates/agent-swarm` | `derive_child_policy` (strict narrowing, read-only Explorers, no scope widening), `SwarmCoordinator` routing every sub-agent tool call through `PolicyEngine` + `ApprovalBroker`, parallel `JoinSet` + `Semaphore` concurrency cap, hard `timeout_ms` abort, step/token budget enforcement, and Explorer -> Implementer -> Verifier pipeline emitting `HarnessEvent::SwarmProgress`. |
| `crates/agent-cli` | `darkhorse` CLI (`run`, `chat` REPL with non-blocking stdin, `serve --stdio|--ws`, `auth login|status|logout` with OAuth PKCE / Device Code / API Key / CLI options, `mcp list|add|remove|toggle|test`, `swarm run`, `threads list`). |
| `crates/agent-desktop` | Thin `darkhorse-desktop` studio server + embedded dark-mode UI (`Overview`, `Board`, `Members`, `Graph`, `Chat & Threads`, `Diffs`, `Approvals`, `Connectors & MCP`) communicating with `agent-harness` over WebSocket (`agent-protocol` only; zero business logic or provider calls). |

## 2. Build, Test, and Run

Prepend Cargo to `PATH` on Windows PowerShell 5.1 (`$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"`):

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Run the CLI:

```powershell
# Single-turn mock run
cargo run -p agent-cli -- run "Summarize the workspace" --workspace . --provider mock --auto-approve

# Interactive REPL
cargo run -p agent-cli -- chat --workspace .

# Bounded swarm run
cargo run -p agent-cli -- swarm run "Inspect crates" --provider mock --max-concurrency 2

# Bidirectional WebSocket harness server
cargo run -p agent-cli -- serve --ws 127.0.0.1:7878 --workspace .
```

Run the Desktop Studio UI (in a second terminal):

```powershell
cargo run -p agent-desktop -- --harness-url ws://127.0.0.1:7878/ws --open
```

## 3. GitHub Kanban Board & Issues

- **Kanban Board**: <https://github.com/orgs/ZulaDDSH/projects/1>
- **Issues**:
  - `#1` Wave 1: Workspace bootstrap, CI, & `agent-protocol` (**Done**)
  - `#2` Wave 2: `agent-core` (**Done**)
  - `#3` Wave 2: `agent-desktop` (**Done**)
  - `#4` Wave 3: `agent-tools` (**Done**)
  - `#5` Wave 3: `agent-harness` (**Done**)
  - `#6` Wave 4: `agent-swarm` (**Done**)
  - `#7` Wave 4: `agent-cli` (**Done**)
  - `#8` Wave 5: End-to-end integration tests, verification, & release docs (**In Progress**)
  - `#9` Wave 5: `Project -> Session -> Thread` hierarchy & `MasterController` (`agent-control`) (**In Progress**)

## 4. Remaining Backlog for Next Session

1. **Pure Sync `agent-protocol`**: Remove the `tokio` dependency from `crates/agent-protocol` so it is 100% pure synchronous wire types, and organize `crates/agent-protocol/src/` into structured domain subfolders (`src/ids/`, `src/jsonrpc/`, `src/events/`, `src/approval/`, `src/connector/`, `src/methods/`, `src/codec/`, `src/error/`).
2. **Issue `#9` — `Project -> Session -> Thread` & `agent-control`**:
   - Implement the three-tier `Project -> Session -> Thread` (`ThreadRole::Master` vs `ThreadRole::Worker`) state model in `agent-protocol` and `agent-core`.
   - Create `crates/agent-control` with `MasterController` (typed Task DAG, Scout/Coder/Verifier supervision, approval escalation via `agent-protocol`, and verification merge gate).
   - Wire `MasterController` into `agent-cli` and `agent-desktop`.
3. **Issue `#8` — Live E2E Integration & Push**:
   - Add a live end-to-end integration test exercising `agent-harness` WS server <-> `agent-desktop` Studio bridge.
   - Push `main` to `origin` (`https://github.com/ZulaDDSH/DarkHorse.git`) once Nomad gives the go-ahead.
