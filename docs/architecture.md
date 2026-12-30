# Architecture

## Crates

Dependencies form an acyclic graph:

| Crate | Depends on |
| --- | --- |
| `agent-protocol` | no workspace crates |
| `agent-core` | protocol |
| `agent-tools` | core, protocol |
| `agent-harness` | core, protocol |
| `agent-swarm` | harness, core, protocol |
| `agent-control` | swarm, harness, core, protocol |
| `agent-cli` | control, swarm, harness, tools, core, protocol |
| `agent-desktop` | control, swarm, harness, tools, core, protocol |

`agent-protocol` is synchronous and has no async runtime. Library crates return typed errors, and
no crate uses `unsafe`.

## Request flow

```text
darkhorse run / chat / serve ---\
                                 +--> HarnessRuntime --> LlmProvider
DarkHorse Studio (React) -------/          |
   Tauri commands, embedded                +--> PolicyEngine --> ApprovalBroker
   or WebSocket to serve                   +--> tools (built-in, MCP)
                                           +--> JSONL session store
```

1. A client starts a turn on a thread. The CLI calls `HarnessRuntime` directly; `serve` exposes it
   as JSON-RPC 2.0 over WebSocket (`/ws`) or stdio. The Studio frontend holds no agent logic.
2. The runtime streams the model's reply and collects tool calls.
3. Every tool call goes through `PolicyEngine`, which keeps paths inside the workspace and applies
   the sandbox policy. Calls that need a decision pause in `ApprovalBroker` until a client
   approves once, approves for the session, or denies.
4. Results are bounded by head/tail truncation, appended to the thread log and returned to the
   model. Long histories are compacted.

MCP tools are registered as `mcp__<server>__<tool>` and require approval like other gated tools.

## Swarm and control

`SwarmCoordinator` runs read-only explorers in parallel, then one implementer and an optional
verifier. A child policy can only be narrower than its parent, and concurrency, steps, tokens and
time are all bounded.

`MasterController` is the single orchestrator for a session. It holds a task DAG of scout, coder
and verifier nodes, dispatches ready nodes through the swarm coordinator, charges the session
budget, and runs the verification gate (`cargo fmt`, `clippy`, `test`). With worktrees enabled,
coder changes are merged only after the gate passes.

## Hierarchy

- A **project** has a workspace root and its `AGENTS.md` / `CLAUDE.md` rules.
- A **session** is a workstream in a project, with its task DAG and budgets.
- A **thread** is an append-only event log in a session, either a master or a worker.

## On disk

**Config directory**: `~/.config/darkhorse` on Linux,
`~/Library/Application Support/dev.darkhorse.DarkHorse` on macOS,
`%APPDATA%\darkhorse\DarkHorse\config` on Windows.

```text
credentials.json
mcp_servers.json
projects/<project-id>/project.json
projects/<project-id>/sessions/<session-id>/session.json
projects/<project-id>/sessions/<session-id>/threads/<thread-id>.jsonl
```

**Profiles**: `~/.darkhorse/profiles/<name>/` holds `config.toml`, `.env`, `sessions/` (threads
from `run` and `chat`), `memory/`, `schedules.toml` and `budget.db`.

**Workspace**: `<workspace>/.darkhorse/` holds project-level data such as the board, hooks, skills,
tool artifacts and control worktrees. The desktop app's embedded harness also keeps its projects
there.

`--config-dir` puts the config directory and profiles under the given path.

## Recovery

Each thread event is one JSON line. On replay an incomplete last line is discarded, while damage
in the middle of a file is reported as corruption. The WebSocket and stdio servers recover
incomplete turns when they start.

Before mutating turns and tool calls the runtime records a workspace checkpoint, so a thread can
be rewound (`thread/rewind`). Git workspaces use private git plumbing that leaves your index and
`HEAD` alone; other directories use bounded file backups.

Recovery applies to threads and controlled runs. Rerunning `control run <session-id>` re-dispatches nodes that were interrupted while they were running and does not rerun nodes that already succeeded. A cancelled session stays cancelled.

Design notes for individual modules are in [code-notes/DarkHorse.md](code-notes/DarkHorse.md).
