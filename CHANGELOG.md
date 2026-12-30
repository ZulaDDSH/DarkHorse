# Changelog

Version numbers are the desktop app's release tags. The Rust workspace version is still `0.1.0`,
so `darkhorse --version` does not match them.

## Unreleased

### Security

- Shell allow-list: a command now needs approval if it redirects to or from a file (`2>&1` and
  `/dev/null` are still allowed), sets environment variables, names the program by path, or uses
  line breaks or substitutions. Allow-list entries containing a path or an assignment no longer
  auto-allow (#58).
- Only advertised tools run, search and git tools obey the allowed read paths, and a turn's
  stricter access mode is enforced (#58).
- Subagents follow the lead's access mode, and their read paths and worktree scopes stay inside
  the parent's (#58).
- Approve-for-session is narrower for MCP calls and global memory writes, and switching to Full
  Access no longer releases hook consent or explorer subagent approvals (#58).
- Writes through dangling symlinks cannot leave the workspace, `git_status` and `git_diff` no
  longer run repository-configured programs, and `read_file` and shell output files are size
  capped (#58).
- The desktop app ignores mobile relay frames from unpaired or revoked devices, rejects unsafe
  model and session ids, strips control characters from freebuff prompts and redacts the harness
  token (#58).
- The credentials temporary file is created private, and OAuth sign-in ignores stray loopback
  connections (#58).

### Added

- CLI connectors now work in the `darkhorse` CLI (`run`, `chat`, `serve`, `swarm run`, and `control run`) and share the desktop app's Claude, Codex, and OpenCode argument and stream handling (#2).
- Quickstart, architecture, and OAuth and MCP setup guides.
- End-to-end coverage for the harness, MCP, core replay and swarm paths (#76).

### Changed

- Workspace checkpoints are incremental and use the thread's workspace (#57).
- Building from source now needs Rust 1.92 or newer; the declared minimum of 1.85 did not build.
  CI checks the declared minimum toolchain (#78).
- Frontend tests run on pull requests (#65).
- Windows builds and tests run on pull requests (#73).
- Dependency updates (#63, #64).
- Concurrent worktree control runs in one repository serialize repository integration under a
  shared lock (#75).
- Sub-agent steps use the lead thread's context window and compaction rules (#72, #80).
- Sub-agents share the lead's project-hook consent, write scopes and budgets; a verifier failure
  now fails the swarm (#67, #77).
- `control run` resumes interrupted nodes after a restart, enforces the project root, supports
  cancellation and clips token budgets at dispatch (#66).

### Fixed

- Checkpoints stay inside the workspace and off repository-run code, and rewind protects edits,
  permissions and private files (#57).
- File-backup copies from checkpoints stay out of a later git repository (#69).
- Stored CLI and API-key credentials are never sent as raw MCP authorization values (#79).
- Concurrent budget updates retry transient Windows permission errors while reading or replacing
  the budget file.
- The chat view shows the running tool and tool count while the first reply is still pending, with
  a shortcut to the Tools tab.
- Minor review findings across control, CLI, desktop and documentation (#74).
- `mcp add --oauth-provider` now selects the stored token instead of sending an unused header
  (#68).
- `mcp toggle <name> --enabled true|false` parses, so servers can be disabled from the CLI (#68).
- OAuth logins are refreshed when they expire (#68).
- MCP servers recover after a crash or timeout, HTTP sessions are tracked, and one failing server
  no longer stops the others from registering (#58).
- Streaming keeps split characters and line endings intact, counts OpenAI usage once, and sends
  compaction summaries to Anthropic (#58).
- Session logs recover from a half-written last line, interrupted turns no longer leave tool calls
  unanswered, and rewind checks that a git snapshot is complete before touching files (#58).
- Turn cancel and goal stop work during approvals and running tools, a busy thread rejects a second
  turn, and approvals restored after a restart reach WebSocket clients (#58).
- A failed worker commit fails the task and keeps the edits, auto-queue workers edit their own
  worktree instead of the main checkout, and failed attempts count against the budget (#58).
- Refreshed OAuth tokens are saved to their account, interrupted voice downloads no longer count as
  installed, and a locked memory database is no longer deleted (#58).
- Shell calls no longer hang on background jobs, and Ctrl-C stops shell and MCP child processes
  (#58).
- `scripts/install.sh` builds the desktop frontend and checks the Tauri system libraries.
- The README describes the Tauri desktop app and has working OAuth and MCP examples.

## 0.1.7 - 2026-12-14

- Chat Team Mode with subagent tools, Sparky voice visibility and model picker filtering (#56).
- E2EE mobile relay client, in-chat voice dictation fix, updated model catalogs, and legacy models
  off by default (#37).
- Tool-step limit raised to 128, Tools tab filtering and a Follow chat toggle (#55).
- Full Access applies mid-session, and inline slash commands work (#54).
- Hardened Claude CLI/API pipeline and Sparky Live Call fixes (#36).
- Added a security policy and grouped dependency updates.

## 0.1.6 - 2026-12-14

- Sparky registers projects in the sidebar and refreshes the hierarchy.

## 0.1.5 - 2026-12-14

- Removed personal project names and local paths from the repository.

## 0.1.4 - 2026-12-14

- Neural voice, Antigravity bridge, persona file, Codex models and a new logo (#35).

## 0.1.3 - 2026-12-14

- Resolved six code scanning alerts (#34).

## 0.1.2 - 2026-12-13

- Per-model reasoning levels, a provider visibility fix and a signed auto-updater (#33).

## 0.1.1 - 2026-12-13

- First-run setup, Sparky Master Control, worktree logger, agent instructions, computer use,
  browser settings and ADHD mode (#32).

## 0.1.0 - 2026-12-13

First release.

- Rust agent runtime: OAuth 2.0 + PKCE, streaming providers, built-in and MCP tools, policy and
  approvals, stdio and WebSocket servers, swarm, and the project/session/thread hierarchy with
  `MasterController`.
- CLI with headless output, setup wizard, profiles, cron schedules and execution backends.
- Tauri v2 desktop app with an embedded harness, fork and rewind, memory, browser tabs, plugin
  marketplace, Kanban board, budgets, hooks and skills.
- Windows NSIS and MSI installers.
