# DarkHorse

DarkHorse is a Rust AI coding agent runtime with a command-line tool (`darkhorse`) and a desktop
app (DarkHorse Studio, built with Tauri v2 and React).

- Streaming Anthropic, OpenAI and OpenAI-compatible providers, with OAuth 2.0 + PKCE, API keys
  or installed CLI connectors.
- One policy and approval chokepoint for every tool call, confined to the workspace.
- File, search, git, shell and memory tools, plus MCP servers over stdio or Streamable HTTP.
- A bounded multi-agent swarm and a `Project -> Session -> Thread` hierarchy with a single
  orchestrator and optional git worktree isolation.
- Append-only JSONL session logs that survive crashes.

Documentation:

- [Quickstart](docs/quickstart.md)
- [OAuth and MCP setup](docs/oauth-mcp-setup.md)
- [Architecture](docs/architecture.md)
- [Changelog](CHANGELOG.md)
- [Security policy](SECURITY.md)

Roadmap: [DarkHorse Kanban board](https://github.com/orgs/ZulaDDSH/projects/1).

---

## Install

### Windows desktop app

Download `DarkHorse_*_x64-setup.exe` (recommended) or the `.msi` from
[GitHub Releases](https://github.com/ZulaDDSH/DarkHorse/releases/latest). The installers contain
the desktop app only. To get the `darkhorse` CLI, build from source.

### From source

You need Rust 1.92 or newer and Node.js 20.19+ or 22.12+ (CI uses Node 24).

`scripts/install.sh` builds the frontend and both binaries, then installs `darkhorse` and
`darkhorse-studio` into `${PREFIX:-$HOME/.local/bin}`:

```bash
scripts/install.sh
scripts/install.sh --prefix /usr/local/bin
scripts/install.sh --no-desktop-entry
```

On Linux it also checks the Tauri system libraries and writes an application-menu launcher.
`scripts/uninstall.sh [--prefix <dir>]` removes both.

To build by hand, build the frontend first. The desktop crate embeds `frontend/dist`, which is not
checked in:

```bash
(cd crates/agent-desktop/frontend && npm ci && npm run build)
cargo build --release -p agent-cli -p agent-desktop
```

### Linux build dependencies

```bash
# Debian / Ubuntu
sudo apt-get install -y libwebkit2gtk-4.1-dev build-essential curl wget file libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev pkg-config libdbus-1-dev
# Fedora
sudo dnf install -y webkit2gtk4.1-devel openssl-devel curl wget file libappindicator-gtk3-devel librsvg2-devel libxdo-devel dbus-devel gcc gcc-c++ make pkgconf-pkg-config
# Arch
sudo pacman -S --needed webkit2gtk-4.1 base-devel curl wget file openssl appmenu-gtk-module libayatana-appindicator librsvg xdotool dbus
```

CI builds on Ubuntu only.

---

## Quick start

```bash
# No credentials needed: the mock provider returns a canned reply
darkhorse run "Summarize this workspace" --workspace . --provider mock

# Store an API key, then run against a real provider
darkhorse auth login anthropic --mode api-key --api-key <key>
darkhorse run "Summarize this workspace" --workspace .

# Interactive chat
darkhorse chat --workspace .
```

Without installing, replace `darkhorse` with `cargo run -p agent-cli --`.

## CLI commands

| Command | Purpose |
| --- | --- |
| `darkhorse -p "<prompt>"` | Headless single turn (`--output-format text\|json\|stream-json`) |
| `run` | Single turn with interactive approvals |
| `chat` | Full-screen chat in a terminal, line REPL otherwise or with `--no-tui` (`/threads`, `/resume <id>`, `/status`, `/help`, `/exit`) |
| `serve` | JSON-RPC app-server over WebSocket or `--stdio` |
| `auth login\|status\|logout` | Provider and MCP credentials |
| `mcp add\|list\|toggle\|test\|remove` | MCP server configuration |
| `swarm run` | Explorer -> Implementer -> Verifier swarm |
| `threads list` | Persisted threads |
| `project create\|list` | Projects |
| `session create\|list` | Sessions in a project |
| `thread list` | Threads in a session |
| `control plan\|run\|status` | Orchestrated task plans for a session |
| `memory ask\|organize\|commitments` | Stored memory |
| `profile list\|create\|use\|delete` | Isolated profiles |
| `setup` | Set up a profile's provider, key, models and budgets |
| `schedule list\|add\|enable\|disable\|remove\|run` | Scheduled prompts (5-field cron) |
| `skill list\|draft\|save` | Skills |
| `sparky say` | Queue a message for the Studio voice assistant |

`darkhorse <command> --help` lists every flag.

## Desktop app

`darkhorse-studio` runs the agent harness inside its own process by default. It starts no server
and opens no harness port.

```bash
darkhorse-studio --workspace /path/to/repo
```

It can instead connect to a separate harness. Start one, then pass the whole URL it prints,
including `?token=`:

```bash
darkhorse serve --ws 127.0.0.1:7878 --workspace .
# prints ws://127.0.0.1:7878/ws?token=<token>
darkhorse-studio --harness-url "ws://127.0.0.1:7878/ws?token=<token>"
```

`--spawn-harness` makes the app start that `darkhorse serve` process itself. It only takes effect
together with `--harness-url`:

```bash
darkhorse-studio --harness-url ws://127.0.0.1:7878/ws --spawn-harness --workspace .
```

See the [quickstart](docs/quickstart.md#desktop-app) for what differs between the two modes.

## Connectors and MCP

```bash
# Browser login (OAuth 2.0 + PKCE)
darkhorse auth login anthropic --mode oauth \
  --client-id <client-id> --auth-url <authorize-url> --token-url <token-url>

# API key, or an installed CLI (the desktop app runs CLI connectors; the CLI refuses them)
darkhorse auth login anthropic --mode api-key --api-key <key>
darkhorse auth login anthropic --mode cli --cli-binary claude

darkhorse auth status
darkhorse auth logout anthropic

# MCP over stdio: one --arg= per argument
darkhorse mcp add fs --stdio npx --arg=-y --arg=@modelcontextprotocol/server-filesystem --arg=.

# MCP over Streamable HTTP, with its own OAuth login
darkhorse mcp add tracker --http https://mcp.example.com/mcp
darkhorse auth login mcp:tracker --client-id <client-id> \
  --auth-url <authorize-url> --token-url <token-url>

darkhorse mcp list
darkhorse mcp test fs
darkhorse mcp toggle tracker --enabled false
```

Credential precedence, device-code login and provider-token reuse are covered in
[OAuth and MCP setup](docs/oauth-mcp-setup.md).

---

## Workspace layout

| Crate | Purpose |
| --- | --- |
| `crates/agent-protocol` | Synchronous wire types: JSON-RPC 2.0 framing, IDs, events, approvals, connector/MCP and hierarchy types |
| `crates/agent-core` | Credentials and OAuth, LLM providers, tool and skill traits, session storage, truncation, compaction |
| `crates/agent-tools` | Built-in file, search, git, shell and memory tools, and the MCP client |
| `crates/agent-harness` | `PolicyEngine`, `ApprovalBroker`, turn loop, stdio and WebSocket servers |
| `crates/agent-swarm` | Bounded multi-agent coordination |
| `crates/agent-control` | `MasterController`: task DAG, worker dispatch, verification gate, worktree merge |
| `crates/agent-cli` | The `darkhorse` binary |
| `crates/agent-desktop` | The `darkhorse-desktop` Tauri v2 app; React frontend in `frontend/` |

## Development

```bash
(cd crates/agent-desktop/frontend && npm ci && npm test && npm run build)
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Project rules are in [AGENTS.md](AGENTS.md). Design notes are in
[docs/code-notes/DarkHorse.md](docs/code-notes/DarkHorse.md).
