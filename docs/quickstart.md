# Quickstart

## 1. Install

Follow [Install](../README.md#install) in the README, then check:

```bash
darkhorse --help
```

## 2. Try it without credentials

The mock provider returns a fixed reply and calls no tools.

```bash
darkhorse run "Summarize this workspace" --workspace . --provider mock
```

## 3. Sign in

The default provider is `anthropic`.

```bash
darkhorse auth login anthropic --mode api-key --api-key <key>
darkhorse auth status
```

Setting `ANTHROPIC_API_KEY` or `OPENAI_API_KEY` in the environment also works. For OAuth and the
full precedence order, see [OAuth and MCP setup](oauth-mcp-setup.md).

## 4. Run a turn

```bash
darkhorse run "List the public types in this crate" --workspace .
darkhorse run "Fix the failing test" --workspace . --provider openai --model <model>
```

When a tool needs approval you are asked to approve once, approve for the session, or deny.
`--auto-approve` skips the prompts. Tools are confined to `--workspace`, and network access is off
unless you pass `--allow-network`.

For a local OpenAI-compatible server, give the base URL without `/v1`. A key is required even if
the server ignores it:

```bash
darkhorse run "Hello" --provider openai-compatible \
  --base-url http://127.0.0.1:11434 --model <model> --api-key local
```

## 5. Chat

```bash
darkhorse chat --workspace .
```

In a terminal, the chat opens full-screen: type at the bottom, use PageUp and PageDown to scroll,
and answer approval prompts with `a` (once), `s` (for the session) or `d` (deny). Pipes, or
`--no-tui`, get the plain line prompt instead.

Inside the chat, `/threads` lists threads, `/resume <id>` switches, `/status` shows the model and
workspace, `/help` lists the commands, and `/exit` leaves. Outside it:

```bash
darkhorse threads list
darkhorse run "Continue" --thread <thread-id>
```

## 6. Headless use

```bash
darkhorse -p "Summarize the workspace" --project . --output-format json
```

`-p` reads the active profile's provider, model, base URL and key, which `darkhorse setup` writes.
`run` and `chat` take these from their flags instead.

Anything that needs approval is denied (`--approval-mode fail`, the default).
`--approval-mode auto-read-only` runs the turn in read-only mode. Exit codes: `0` success, `1`
error, `2` approval required, `3` quota exceeded.

## 7. Project, session and control

```bash
darkhorse project create demo --workspace .
darkhorse project list
darkhorse session create <project-id> "runtime hardening"
darkhorse session list <project-id>

darkhorse control plan <session-id> "refactor crates/agent-core"
darkhorse control run <session-id> --auto-approve
darkhorse control status <session-id>
darkhorse thread list <session-id>
```

The planner builds a scout, coder and verifier task graph. `control run` never prompts: without
`--auto-approve`, calls that need approval are denied.

After the tasks finish, `control run` runs a verification gate of `cargo fmt --check`,
`cargo clippy` and `cargo test` in the workspace. Pass `--skip-gate` for non-Rust repositories.
`--use-worktrees` isolates coder tasks in git worktrees and merges them only if the gate passes.

To try the flow without credentials, add `--provider mock --skip-gate`.

## 8. Swarm

```bash
darkhorse swarm run "Audit error handling" --workspace . \
  --max-concurrency 4 --max-steps 8 --max-tokens 120000 --timeout-ms 120000
```

Swarm agents use the built-in tools only, not MCP servers.

## Desktop app

```bash
darkhorse-studio --workspace /path/to/repo
```

`--workspace` can also come from `DARKHORSE_WORKSPACE`. Without it, the app uses its current
directory, which matters when you start it from an application menu.

By default the harness runs inside the app. In this embedded mode:

- Credentials saved by `darkhorse auth login` are shared with the CLI.
- Projects and sessions are stored in `<workspace>/.darkhorse/projects`, so the ones created with
  the CLI do not appear.
- MCP servers added with `darkhorse mcp add` are not loaded. Adding an MCP server inside the app
  in this mode rewrites `mcp_servers.json`, so back that file up if you configured servers with
  the CLI.

Remote mode connects to a separate `darkhorse serve`, which does use the CLI's projects and MCP
servers. Pass the full URL that `serve` prints, including `?token=`:

```bash
darkhorse serve --workspace .
darkhorse-studio --harness-url "ws://127.0.0.1:7878/ws?token=<token>"
```

Set `DARKHORSE_HARNESS_TOKEN` before starting `serve` if you want the same token every time; the
URL passed to the app still needs `?token=`. `DARKHORSE_HARNESS_URL` can replace `--harness-url`.

`--spawn-harness`, used together with `--harness-url`, makes the app start `serve` itself. It looks
for `darkhorse` next to its own executable, then on `PATH`.

`serve` listens on loopback unless you pass `--allow-remote`. The connection is unencrypted, so do
not expose it on an untrusted network.

## Where data lives

See [On disk](architecture.md#on-disk). `--config-dir <dir>` or `DARKHORSE_CONFIG_DIR` moves the
CLI's data into one directory.
