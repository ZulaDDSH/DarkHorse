# DarkHorse — Project Rules & Coding Standards

## Workspace Layout

This repository is a Cargo workspace (edition 2024, MSRV 1.85) with eight crates:

- `crates/agent-protocol`: Pure synchronous wire types, JSON-RPC 2.0 framing, newtype IDs, lifecycle events, approval types, tool envelopes, connector/MCP configs, hierarchy state, and bounded sync line framing (zero async/runtime dependencies).
- `crates/agent-core`: Core domain logic, auth/OAuth connectors, streaming LLM providers, tool/skill traits, JSONL session storage, head/tail truncation, and context compaction.
- `crates/agent-tools`: Built-in tool implementations (filesystem, search, git, shell) and MCP client/manager bridge.
- `crates/agent-harness`: Single policy chokepoint, approval broker, thread/turn runtime loop, and bidirectional JSON-RPC 2.0 stdio/WebSocket app-servers.
- `crates/agent-swarm`: Bounded multi-agent coordination (Explorer -> Implementer -> Verifier) with strict policy narrowing and budget enforcement.
- `crates/agent-control`: `MasterController`, the single orchestration authority for a session (task DAG planning, bounded worker dispatch, verification gate, worktree merge).
- `crates/agent-cli`: Command-line interface (`darkhorse`) wiring core, tools, harness, swarm, and control.
- `crates/agent-desktop`: Thin **Tauri v2** desktop studio (`darkhorse-desktop`) with React + Tailwind frontend under `crates/agent-desktop/frontend/`, communicating with `agent-harness` over WebSocket.

## Coding Standards

1. **No `unsafe` code**: Every crate must declare `#![forbid(unsafe_code)]` and inherit `[lints] workspace = true`.
2. **No panics in non-test code**: `.unwrap()`, `.expect()`, and `panic!()` are denied by workspace Clippy lints outside `#[cfg(test)]`. Return structured errors instead.
3. **Structured errors**: Library crates use `thiserror` for typed error enums; binary crates may use `anyhow` at the top level.
4. **API evolution**: Public enums in `agent-protocol` (and public cross-crate boundaries) must be marked `#[non_exhaustive]`.
5. **Async safety**: Never hold a `std::sync::MutexGuard` across an `.await` point.
6. **Bounded I/O**: Wire codecs, buffers, and tool outputs must enforce explicit byte/line bounds to prevent unbounded memory growth.
7. **Testing**: Every crate must include unit/integration tests covering happy paths, error paths, and serialization round-trips where applicable.

## Repository & Architecture Hygiene Rules

### 1. Zero Loose Files

- Organize all Rust source code inside structured domain subdirectories under each crate's `src/` (e.g. `src/auth/`, `src/provider/`, `src/session/`, `src/policy/`, `src/approval/`, `src/runtime/`, `src/server/`, `src/coordinator/`, `src/error/`).
- Keep `src/lib.rs` and `src/main.rs` thin: module declarations, `pub use` re-exports, and top-level entry wiring only.
- Keep integration tests cleanly organized under each crate's `tests/` directory.
- Never leave stray scratch scripts, dumps, or temporary artifacts at the repository root.

### 2. Strict Crate & Module DAG

Dependencies must form a strict acyclic DAG with zero cycles:

- `agent-protocol` -> *(no workspace dependencies)*
- `agent-core` -> `agent-protocol`
- `agent-tools` -> `agent-core`, `agent-protocol`
- `agent-harness` -> `agent-core`, `agent-protocol` (optionally `agent-tools`)
- `agent-swarm` -> `agent-harness`, `agent-core`, `agent-protocol`
- `agent-control` -> `agent-swarm`, `agent-harness`, `agent-core`, `agent-protocol`
- `agent-cli` -> `agent-control`, `agent-swarm`, `agent-harness`, `agent-tools`, `agent-core`, `agent-protocol`
- `agent-desktop` -> `agent-control`, `agent-swarm`, `agent-harness`, `agent-tools`, `agent-core`, `agent-protocol` + Tauri v2/async crates (`tauri`, `tokio`, `tokio-tungstenite`) with React + Tailwind frontend under `crates/agent-desktop/frontend/` *(embedded by default: in-process `agent-harness` runtime with built-in tools, zero local servers / zero TCP ports; `--harness-url ws://...` remains an optional remote-WS mode; thin frontend only: zero business logic, sandboxing, or LLM provider calls)*

Module hygiene:
- Never create catch-all `utils.rs`, `helpers.rs`, or `common.rs` dumping grounds.
- Avoid `super::super::` import tangles; use explicit `crate::` paths instead.

### 3. Cleanliness & Verification

- Keep source files cohesive and focused (target 150–600 LOC per file; split large domains into focused submodules).
- Every change must pass before merge:
  - `cargo fmt --all -- --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test --workspace`

### 4. Mandatory Project / Session / Chat Hierarchy & Master Control Layer

- **Three-Tier State Model (`agent-core` & `agent-protocol`)**:
  - `Project`: Owns workspace root, `AGENTS.md` / `CLAUDE.md` rules, MCP server registry, and baseline `SandboxPolicy`.
  - `Session`: Owns an active workstream within a `Project`, including the typed Task DAG, git worktree mappings, and shared token/step/concurrency budgets.
  - `Thread` (Chat): Append-only JSONL event log within a `Session` with independent context compaction and crash-resilient replay, explicitly typed as `ThreadRole::Master` or `ThreadRole::Worker`.
- **Master Control Coordinator (`agent-control`)**:
  - `MasterController` is the single orchestration authority for a `Session`.
  - All user prompts enter through `MasterController`, which plans typed Task DAGs, dispatches bounded worker threads, runs verification gates, and routes all sandbox/permission escalations through `agent-protocol` (`PolicyEngine` + `ApprovalBroker`).
  - Workers must never spawn unbounded sub-workers or mutate the primary workspace directly outside their assigned git worktrees/scopes.

### 5. UI Layout Rule — Full-Width Board & Workspace Views

- All board, graph, diff, approval, and connector/MCP views in `agent-desktop` must use the full available viewport width (`w-full`) with responsive multi-column grids rather than constraining content into a narrow centered middle column (`max-w-3xl` / `max-w-4xl mx-auto`).
