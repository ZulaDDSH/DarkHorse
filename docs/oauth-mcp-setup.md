# OAuth and MCP setup

## Provider credentials

`darkhorse auth login <provider>` stores one of three kinds of credential. Common provider names
are `anthropic` (or `claude`), `openai` (or `codex`) and `openai-compatible` (or `local`).

### Browser login (OAuth 2.0 + PKCE)

`--mode oauth` is the default. DarkHorse ships no client IDs or endpoints, so you supply them from
your OAuth provider:

```bash
darkhorse auth login anthropic --mode oauth \
  --client-id <client-id> \
  --auth-url <authorize-url> \
  --token-url <token-url> \
  --scopes <scope>,<scope>
```

The command prints a URL and waits up to three minutes for the callback on
`http://127.0.0.1:<random port>/callback`. Your OAuth client must allow a loopback redirect with
any port. Endpoints must use HTTPS unless they are on loopback.

### Device code

All four of `--client-id`, `--auth-url`, `--token-url` and `--device-auth-url` are required.
`--auth-url` is checked even though the device flow does not call it.

```bash
darkhorse auth login openai --mode oauth --device-code \
  --client-id <client-id> \
  --auth-url <authorize-url> \
  --token-url <token-url> \
  --device-auth-url <device-authorization-url>
```

Known limitation: after printing the code, the CLI requests the token once and does not poll. A
server that answers `authorization_pending` until you approve will therefore fail the login. Use
browser login instead.

### API key

```bash
darkhorse auth login anthropic --mode api-key --api-key <key>
```

### CLI connector

```bash
darkhorse auth login anthropic --mode cli --cli-binary claude
```

This records the binary's name. `darkhorse run`, `chat` and `serve` call the provider's HTTP API
and do not launch that binary, so use an OAuth or API key credential for them. The desktop app's
embedded harness can run the installed `claude`, `codex` or `opencode` CLI for matching models.

### Status and logout

```bash
darkhorse auth status
darkhorse auth logout anthropic
```

Credentials are stored as plain JSON in `credentials.json` in the config directory, not in an OS
keychain.

## Credential precedence

For `run`, `chat`, `serve`, `swarm run` and `control run`, the first match wins:

1. `--api-key`, or the `DARKHORSE_API_KEY` environment variable that feeds it.
2. The stored credential from `auth login`. An expired OAuth token is refreshed with the client
   recorded at login. `--auth-mode api-key` skips this step.
3. The provider's environment variable (`ANTHROPIC_API_KEY` or `OPENAI_API_KEY`).
   `openai-compatible` has none.
4. The `DARKHORSE_CLI_BINARY` environment variable, with the same HTTP API limitation as above.
5. Otherwise the command fails: with the refresh error if a token refresh failed, or with an
   "unauthenticated" error.

Headless `-p` passes the active profile's `.env` key as step 1.

Logins made with a version that did not record the OAuth client cannot be refreshed. Sign in again
once.

## MCP servers

Configuration is stored in `mcp_servers.json` in the config directory. `run`, `chat`, `serve`,
`-p` and `control run` connect to every enabled server at startup; `swarm run` does not use MCP.
The desktop app's embedded harness does not load this file; see
[Desktop app](quickstart.md#desktop-app).

Adding a server with an existing name replaces it.

### stdio

`--stdio` is the program only. Pass each argument with its own `--arg=`; the `=` is needed for
values that start with a hyphen.

```bash
darkhorse mcp add fs --stdio npx --arg=-y --arg=@modelcontextprotocol/server-filesystem --arg=.
```

On Windows, use `--stdio npx.cmd`. There is no flag for environment variables: the server inherits
the environment of the `darkhorse` process.

### Streamable HTTP

```bash
darkhorse mcp add tracker --http https://mcp.example.com/mcp
```

Choose one way to authenticate.

**OAuth login for this server.** The provider name is `mcp:` followed by the server name:

```bash
darkhorse auth login mcp:tracker \
  --client-id <client-id> \
  --auth-url <authorize-url> \
  --token-url <token-url>
```

DarkHorse does not discover MCP OAuth endpoints or register clients for you.

**A static header.** Use the `KEY=VALUE` form, which keeps any `=` inside the value:

```bash
darkhorse mcp add tracker --http https://mcp.example.com/mcp \
  --header "Authorization=Bearer <token>"
```

Headers are stored as plain text in `mcp_servers.json`. A configured `Authorization` header wins
over a stored login. Do not use `auth login mcp:<name> --mode api-key` for a bearer token: it
would be sent as `Authorization: ApiKey <key>`.

**Another provider's token.** `--oauth-provider` sends the token stored for that provider instead
of the `mcp:<name>` one:

```bash
darkhorse mcp add tracker --http https://mcp.example.com/mcp --oauth-provider openai
```

This hands your provider token to the MCP server. Only do it for a server you trust with it. The
flag has no effect with `--stdio`.

If there is no usable token, requests are sent without one.

### Manage servers

```bash
darkhorse mcp list
darkhorse mcp test tracker
darkhorse mcp toggle tracker --enabled false
darkhorse mcp toggle tracker --enabled true
darkhorse mcp remove tracker
```

`mcp add --disabled` saves a server without enabling it.
