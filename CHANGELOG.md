# Changelog

Version numbers are the desktop app's release tags. The Rust workspace version is still `0.1.0`,
so `darkhorse --version` does not match them.

## Unreleased

### Added

- Quickstart, architecture, and OAuth and MCP setup guides.

### Changed

- Workspace checkpoints are incremental and use the thread's workspace (#57).
- Frontend tests run on pull requests (#65).
- Dependency updates (#63, #64).

### Fixed

- Checkpoints stay inside the workspace and off repository-run code, and rewind protects edits,
  permissions and private files (#57).
- `mcp add --oauth-provider` now selects the stored token instead of sending an unused header
  (#68).
- `mcp toggle <name> --enabled true|false` parses, so servers can be disabled from the CLI (#68).
- OAuth logins are refreshed when they expire (#68).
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
