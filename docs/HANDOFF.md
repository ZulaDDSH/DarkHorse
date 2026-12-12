# DarkHorse — Session Handoff

## 1. Current State (verified in this session)

Workspace root: `e:\AI APP` (Cargo workspace, edition 2024, MSRV 1.85, eight crates,
`#![forbid(unsafe_code)]`, `[lints] workspace = true`, zero `.unwrap()`/`.expect()` in
production code, zero `std::sync::MutexGuard` across `.await`).

Mandatory gate — all green:

```bash
cargo fmt --all -- --check          # pass
cargo clippy --workspace --all-targets -- -D warnings   # pass
cargo test --workspace              # pass
```

| Crate | Highlights |
| --- | --- |
| `crates/agent-protocol` | **Pure synchronous** wire crate: zero async/runtime dependencies (`tokio` removed). Domain subfolders `ids/`, `rpc/` (`jsonrpc` + `methods`), `events/`, `approval/`, `connectors/`, `codec/`, `hierarchy/`, `error/`. Adds `ProjectId`/`SessionId`/`TaskNodeId`, `Project`/`Session`/`ThreadInfo`/`ThreadRole`, `TaskDag` (cycle detection, readiness, node bound) with `HierarchyError`, new hierarchy/control RPC payloads, and `HarnessEvent::SessionUpdated`. |
| `crates/agent-core` | `agent_core::codec` now owns the async NDJSON framing adapters (used by the harness server and MCP client). Adds `HierarchyStore` + `ThreadRecord` persisting `<root>/projects/<project>/sessions/<session>/threads/<thread>.jsonl` with bounded frames, crash-resilient trailing-frame discard, and atomic JSON writes. Existing auth/OAuth, providers, sessions, truncation, compaction unchanged. |
| `crates/agent-tools` | Unchanged apart from switching the MCP client to `agent_core::codec` framing. |
| `crates/agent-harness` | Adds `HierarchyService` (project/session/thread reads, bounded `hierarchy/snapshot`) and the matching JSON-RPC dispatch arms (`project/create`, `project/list`, `session/create`, `session/list`, `control/status`, `thread/info`, `hierarchy/snapshot`); `HarnessRuntime::with_hierarchy_store`. |
| `crates/agent-swarm` | Unchanged; still the policy/approval chokepoint for worker tool calls. |
| `crates/agent-control` | **New.** `MasterController` (plan → dispatch → gate → finalize), `HeuristicPlanner` (deterministic Scout → Coder → Verifier DAG), `VerificationGate` (`cargo fmt`/`clippy`/`test`, bounded/timeout-guarded), `WorktreeManager` (git worktree create/commit/merge/remove), `ControlError`. Retries, per-node budgets, session budget accounting, master + worker thread logs. |
| `crates/agent-cli` | Adds `project create|list`, `session create|list`, `thread list`, `control plan|run|status` (`--auto-approve`, `--skip-gate`, `--use-worktrees`). |
| `crates/agent-desktop` | **Native `eframe`/`egui` client** (HTTP server + browser bundle removed). `src/ui/` holds `app.rs` (shell, tabs, tokio action dispatch, repaint pump), `theme.rs` (flat matte dark tokens), `selection.rs`, `snapshot.rs` (`SnapshotCache` + broadcast event pump), and `panels/{sidebar,chat,approvals,hierarchy,connectors,widgets}.rs`. `src/state/store.rs` is split into `threads`/`tasks`/`events`/`connectors`/`board`/`metrics` slices. `src/harness/` spawns a local `darkhorse serve` child for `--spawn-harness`. |

## 2. Tests Added

- `agent-protocol`: codec sync framing, hierarchy/thread/budget semantics, `TaskDag` ordering, cycle/unknown-dependency/self-dependency detection, node bound, skip semantics.
- `agent-core`: hierarchy persistence round-trip, thread replay, trailing partial frame discard, missing project/session/thread errors.
- `agent-control`: planner determinism/shape/budget, gate failure semantics, worktree branch naming, plus integration tests for plan → dispatch → complete, gate failure blocking completion, budget exhaustion skipping nodes, plan persistence, project reuse.
- `agent-harness`: async NDJSON framing round-trip and bounds (moved from `agent-protocol`); hierarchy service snapshot nesting.
- `agent-cli`: project/session/thread/control lifecycle through the CLI command layer.
- `agent-desktop`: **end-to-end** test — real `agent-harness` WebSocket server + real Studio bridge + `MockProvider`: thread creation, turn streaming, approval interrupt (`approval/respond` resume), tool output in the thread view, hierarchy snapshot/status, connector status, MCP list/toggle errors. Headless integration tests (no display server) cover the disconnected-harness error, typed RPC round-trips against a `tokio-tungstenite` mock harness, the `SnapshotCache` event pump, and bounded store projection.

## 3. Build, Test, and Run

On Windows prepend Cargo: `$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"` (PowerShell)
or `export PATH="/c/Users/<you>/.cargo/bin:$PATH"` (Git Bash).

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

```bash
# Hierarchy + master control
cargo run -p agent-cli -- project create darkhorse --workspace .
cargo run -p agent-cli -- session create <project-id> "runtime hardening"
cargo run -p agent-cli -- control plan <session-id> "refactor crates/agent-core"
cargo run -p agent-cli -- control run <session-id> --provider mock --auto-approve --skip-gate
cargo run -p agent-cli -- control status <session-id>

# Harness + native Studio window
cargo run -p agent-cli -- serve --ws 127.0.0.1:7878 --workspace .
cargo run -p agent-desktop -- --harness-url ws://127.0.0.1:7878/ws
cargo run -p agent-desktop -- --spawn-harness --workspace .

# Install / uninstall the release binaries
scripts/install.sh --prefix ~/.local/bin
scripts/uninstall.sh --prefix ~/.local/bin
```

The GUI needs Linux windowing headers (`libx11-dev`, `libxkbcommon-dev`, `libwayland-dev`,
`libgl1-mesa-dev` on Debian/Ubuntu); CI installs them before clippy/tests, and
`scripts/install.sh` fails fast when they are missing.

## 4. Open Items / Next Session

1. **PR #10 vs PR #11** — PR #10 (`feat/darkhorse-runtime-v1` -> `main`) is still red: its branch
   predates the `assert_is_empty` fix. PR #11 (`feat/hierarchy-agent-control` -> `main`) contains
   every PR #10 commit plus the hierarchy/control work and passes CI, so merging #11 lands the whole
   runtime and makes #10 redundant. Merging either one needs Nomad's explicit go-ahead.
2. **Control over RPC** — `MasterController` runs through the CLI (`darkhorse control run`). The
   harness intentionally does not depend on `agent-control` (strict crate DAG), so `control/run`
   is not a harness RPC: the Studio renders hierarchy/DAG state read-only and live, and starting
   a controlled run stays a CLI action. Lifting that needs a controller host (an app-server crate
   that depends on `agent-control`), not a wider harness DAG.
3. **`swarm/run` capability boundary** — `agent-harness` does not depend on `agent-swarm`, so the
   RPC is answered with an explicit JSON-RPC `-32601` error carrying
   `{ supported: false, cli: "darkhorse swarm run <goal>" }`; the Studio's Swarm row copies that
   command instead of firing a request that cannot succeed, and still streams `swarm/progress`
   events from CLI-started runs.
4. **Worktree mode** — end-to-end covered by `crates/agent-control/tests/worktree/` against a real
   throwaway git repository: worktree creation and edit isolation, commit, merge after a passing
   gate, worktree removal, plus the failing-gate case where the target branch stays clean and
   unmoved.
5. **Native GUI** — `crates/agent-desktop` no longer serves HTML or HTTP: the only surfaces are
   the `eframe`/`egui` window and the WebSocket bridge to `agent-harness`. UI changes are verified
   by compilation plus the headless bridge/state tests; nobody has visually inspected the window
   on a workstation yet, so do a manual pass (palette, spacing, approval modal) before release.
