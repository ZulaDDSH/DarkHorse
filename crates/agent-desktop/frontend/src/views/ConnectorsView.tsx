import { useState } from "react";
import {
  ExternalLink,
  KeyRound,
  LogOut,
  Plus,
  RefreshCw,
  Server,
  Terminal,
  Trash2,
  X,
} from "lucide-react";
import type {
  AuthMode,
  ConnectorStatus,
  McpServerConfig,
  ProviderKind,
} from "../lib/types";

interface ConnectorsViewProps {
  connectors: ConnectorStatus[];
  mcpServers: McpServerConfig[];
  onRefreshConnectors: () => Promise<void>;
  onRefreshMcp: () => Promise<void>;
  onConfigureConnector: (params: {
    provider: ProviderKind;
    auth_mode: AuthMode;
    api_key?: string;
    base_url?: string;
    cli_binary?: string;
  }) => Promise<void>;
  onLogoutConnector: (provider: ProviderKind) => Promise<void>;
  onStartOAuth: (params: {
    provider: ProviderKind;
    client_id?: string;
    auth_url?: string;
    token_url?: string;
    scopes: string[];
  }) => Promise<void>;
  onAddMcp: (config: McpServerConfig) => Promise<void>;
  onRemoveMcp: (name: string) => Promise<void>;
  onToggleMcp: (name: string, enabled: boolean) => Promise<void>;
}

const DEFAULT_PROVIDERS: ConnectorStatus[] = [
  { provider: { kind: "anthropic" }, auth_mode: "o_auth", connected: false },
  { provider: { kind: "open_ai" }, auth_mode: "api_key", connected: false },
  { provider: { kind: "open_ai_compatible" }, auth_mode: "api_key", connected: false },
  { provider: { kind: "custom", name: "github" }, auth_mode: "cli", connected: false },
];

function providerKey(p: ProviderKind): string {
  return p.kind === "custom" ? `custom:${p.name}` : p.kind;
}

function providerName(provider: ProviderKind): string {
  switch (provider.kind) {
    case "anthropic":
      return "Anthropic";
    case "open_ai":
      return "OpenAI";
    case "open_ai_compatible":
      return "OpenAI-Compatible (DeepSeek / Local)";
    case "custom":
      return provider.name === "github" ? "GitHub" : provider.name || "Custom";
  }
}

function defaultCliBinary(provider: ProviderKind): string {
  switch (provider.kind) {
    case "anthropic":
      return "claude";
    case "open_ai":
      return "codex";
    case "custom":
      return "gh";
    default:
      return "ollama";
  }
}

function authModeLabel(mode: AuthMode): string {
  switch (mode) {
    case "o_auth":
      return "OAuth 2.0 PKCE";
    case "api_key":
      return "API Key";
    case "cli":
      return "CLI Tool";
  }
}

export function ConnectorsView({
  connectors,
  mcpServers,
  onRefreshConnectors,
  onRefreshMcp,
  onConfigureConnector,
  onLogoutConnector,
  onStartOAuth,
  onAddMcp,
  onRemoveMcp,
  onToggleMcp,
}: ConnectorsViewProps) {
  const mergedConnectors = (() => {
    const byKey = new Map<string, ConnectorStatus>();
    for (const def of DEFAULT_PROVIDERS) {
      byKey.set(providerKey(def.provider), def);
    }
    for (const live of connectors) {
      byKey.set(providerKey(live.provider), live);
    }
    return Array.from(byKey.values());
  })();

  const [configTarget, setConfigTarget] = useState<ProviderKind | null>(null);
  const [configTab, setConfigTab] = useState<"api_key" | "cli">("api_key");
  const [apiKeyInput, setApiKeyInput] = useState("");
  const [baseUrlInput, setBaseUrlInput] = useState("");
  const [cliBinaryInput, setCliBinaryInput] = useState("");
  const [submitting, setSubmitting] = useState(false);

  const [oauthTarget, setOauthTarget] = useState<ProviderKind | null>(null);
  const [clientIdInput, setClientIdInput] = useState("");
  const [authUrlInput, setAuthUrlInput] = useState("");
  const [tokenUrlInput, setTokenUrlInput] = useState("");
  const [scopesInput, setScopesInput] = useState("openid profile");

  const [addMcpOpen, setAddMcpOpen] = useState(false);
  const [mcpTransport, setMcpTransport] = useState<"stdio" | "streamable_http">("stdio");
  const [mcpName, setMcpName] = useState("");
  const [mcpCommand, setMcpCommand] = useState("");
  const [mcpArgs, setMcpArgs] = useState("");
  const [mcpUrl, setMcpUrl] = useState("");
  const [mcpHeaders, setMcpHeaders] = useState("");

  const openConfigModal = (provider: ProviderKind) => {
    setConfigTarget(provider);
    setConfigTab(provider.kind === "custom" ? "cli" : "api_key");
    setApiKeyInput("");
    setBaseUrlInput(
      provider.kind === "open_ai_compatible" ? "http://localhost:11434/v1" : "",
    );
    setCliBinaryInput(defaultCliBinary(provider));
  };

  const handleSaveConfig = async () => {
    if (!configTarget) return;
    setSubmitting(true);
    try {
      if (configTab === "api_key") {
        await onConfigureConnector({
          provider: configTarget,
          auth_mode: "api_key",
          api_key: apiKeyInput.trim() || undefined,
          base_url: baseUrlInput.trim() || undefined,
        });
      } else {
        await onConfigureConnector({
          provider: configTarget,
          auth_mode: "cli",
          cli_binary: cliBinaryInput.trim() || undefined,
        });
      }
      setConfigTarget(null);
    } finally {
      setSubmitting(false);
    }
  };

  const handleOAuthSubmit = async () => {
    if (!oauthTarget) return;
    setSubmitting(true);
    try {
      const scopes = scopesInput
        .split(/[\s,]+/)
        .map((s) => s.trim())
        .filter(Boolean);
      await onStartOAuth({
        provider: oauthTarget,
        client_id: clientIdInput.trim() || undefined,
        auth_url: authUrlInput.trim() || undefined,
        token_url: tokenUrlInput.trim() || undefined,
        scopes,
      });
      setOauthTarget(null);
    } finally {
      setSubmitting(false);
    }
  };

  const handleAddMcpSubmit = async () => {
    const name = mcpName.trim();
    if (!name) return;
    setSubmitting(true);
    try {
      const config: McpServerConfig =
        mcpTransport === "stdio"
          ? {
              name,
              enabled: true,
              transport: {
                transport: "stdio",
                command: mcpCommand.trim(),
                args: mcpArgs
                  .split(/\s+/)
                  .map((a) => a.trim())
                  .filter(Boolean),
                env: {},
              },
            }
          : {
              name,
              enabled: true,
              transport: {
                transport: "streamable_http",
                url: mcpUrl.trim(),
                headers: Object.fromEntries(
                  mcpHeaders
                    .split("\n")
                    .map((line) => line.trim())
                    .filter((line) => line.includes(":"))
                    .map((line) => {
                      const idx = line.indexOf(":");
                      return [line.slice(0, idx).trim(), line.slice(idx + 1).trim()];
                    }),
                ),
              },
            };
      await onAddMcp(config);
      setAddMcpOpen(false);
      setMcpName("");
      setMcpCommand("");
      setMcpArgs("");
      setMcpUrl("");
      setMcpHeaders("");
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div className="h-full overflow-y-auto px-6 py-6">
      <div className="w-full space-y-6">
        <section>
          <div className="mb-3 flex items-center justify-between">
            <div className="flex items-center gap-2">
              <KeyRound className="h-4 w-4 text-indigo-400" />
              <h2 className="text-sm font-semibold text-white">Model &amp; Auth Connectors</h2>
            </div>
            <button
              type="button"
              onClick={() => void onRefreshConnectors()}
              className="inline-flex items-center gap-1.5 rounded-lg border border-white/[0.1] bg-[#141720] px-3 py-1.5 text-xs font-medium text-slate-200 transition hover:bg-[#1b1f2b]"
            >
              <RefreshCw className="h-3.5 w-3.5" /> Refresh Status
            </button>
          </div>

          <div className="grid grid-cols-1 gap-3 md:grid-cols-2 xl:grid-cols-4">
            {mergedConnectors.map((c) => (
              <div
                key={providerKey(c.provider)}
                className="studio-card flex flex-col justify-between gap-3 p-4"
              >
                <div>
                  <div className="flex items-center justify-between gap-2">
                    <strong className="text-sm font-semibold text-white">
                      {providerName(c.provider)}
                    </strong>
                    <span
                      className={`rounded-full border px-2.5 py-0.5 text-[11px] font-semibold ${
                        c.connected
                          ? "border-emerald-500/35 bg-emerald-500/15 text-emerald-300"
                          : "border-white/[0.08] bg-white/[0.04] text-slate-400"
                      }`}
                    >
                      {c.connected ? "Connected" : "Not Connected"}
                    </span>
                  </div>
                  <div className="mt-1.5 flex flex-wrap items-center gap-2 text-xs text-slate-400">
                    <span className="rounded bg-indigo-500/15 px-2 py-0.5 font-medium text-indigo-300">
                      {authModeLabel(c.auth_mode)}
                    </span>
                    {c.account_label && <span>{c.account_label}</span>}
                    {c.model && <span className="font-mono text-slate-300">{c.model}</span>}
                  </div>
                  {c.error && (
                    <div className="mt-2 text-xs text-amber-300/90">{c.error}</div>
                  )}
                </div>

                <div className="flex flex-wrap items-center gap-2 pt-1">
                  <button
                    type="button"
                    onClick={() => {
                      setOauthTarget(c.provider);
                      setClientIdInput("");
                      setAuthUrlInput("");
                      setTokenUrlInput("");
                    }}
                    className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-500 px-3 py-1.5 text-xs font-semibold text-white transition hover:bg-indigo-400"
                  >
                    <ExternalLink className="h-3.5 w-3.5" />
                    Sign in with OAuth
                  </button>
                  <button
                    type="button"
                    onClick={() => openConfigModal(c.provider)}
                    className="inline-flex items-center gap-1.5 rounded-lg border border-white/[0.1] bg-[#1b1f2b] px-3 py-1.5 text-xs font-medium text-slate-200 transition hover:bg-[#222738]"
                  >
                    <Terminal className="h-3.5 w-3.5" />
                    API Key / CLI
                  </button>
                  {c.connected && (
                    <button
                      type="button"
                      onClick={() => void onLogoutConnector(c.provider)}
                      className="inline-flex items-center gap-1 rounded-lg border border-rose-500/35 bg-rose-500/15 px-2.5 py-1.5 text-xs font-medium text-rose-300 transition hover:bg-rose-500/25"
                    >
                      <LogOut className="h-3.5 w-3.5" />
                      Sign Out
                    </button>
                  )}
                </div>
              </div>
            ))}
          </div>
        </section>

        <section>
          <div className="mb-3 flex items-center justify-between">
            <div className="flex items-center gap-2">
              <Server className="h-4 w-4 text-sky-400" />
              <h2 className="text-sm font-semibold text-white">
                MCP Servers ({mcpServers.length})
              </h2>
            </div>
            <div className="flex items-center gap-2">
              <button
                type="button"
                onClick={() => setAddMcpOpen(true)}
                className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-500 px-3 py-1.5 text-xs font-semibold text-white transition hover:bg-indigo-400"
              >
                <Plus className="h-3.5 w-3.5" /> Add MCP Server
              </button>
              <button
                type="button"
                onClick={() => void onRefreshMcp()}
                className="inline-flex items-center gap-1.5 rounded-lg border border-white/[0.1] bg-[#141720] px-3 py-1.5 text-xs font-medium text-slate-200 transition hover:bg-[#1b1f2b]"
              >
                <RefreshCw className="h-3.5 w-3.5" /> Refresh
              </button>
            </div>
          </div>

          {mcpServers.length === 0 ? (
            <div className="studio-card p-8 text-center text-xs text-slate-500">
              No MCP servers configured yet. Click{" "}
              <strong className="text-slate-300">+ Add MCP Server</strong> to register a Stdio or
              Streamable HTTP server.
            </div>
          ) : (
            <div className="space-y-2.5">
              {mcpServers.map((srv) => {
                const transportBadge =
                  srv.transport.transport === "stdio" ? "stdio" : "streamable-http";
                const detail =
                  srv.transport.transport === "stdio"
                    ? `${srv.transport.command} ${srv.transport.args.join(" ")}`
                    : srv.transport.url;
                return (
                  <div
                    key={srv.name}
                    className="studio-card flex items-center justify-between gap-4 p-4"
                  >
                    <div className="min-w-0">
                      <div className="flex items-center gap-2">
                        <strong className="text-sm text-white">{srv.name}</strong>
                        <span className="rounded bg-sky-500/15 px-2 py-0.5 font-mono text-[10.5px] text-sky-300">
                          {transportBadge}
                        </span>
                      </div>
                      <div className="mt-1 truncate font-mono text-xs text-slate-400">
                        {detail}
                      </div>
                    </div>

                    <div className="flex shrink-0 items-center gap-2">
                      <button
                        type="button"
                        onClick={() => void onToggleMcp(srv.name, !srv.enabled)}
                        className={`rounded-lg border px-3 py-1.5 text-xs font-medium transition ${
                          srv.enabled
                            ? "border-emerald-500/40 bg-emerald-500/15 text-emerald-300 hover:bg-emerald-500/25"
                            : "border-white/[0.1] bg-[#1b1f2b] text-slate-300 hover:bg-[#222738]"
                        }`}
                      >
                        {srv.enabled ? "Enabled" : "Disabled"}
                      </button>
                      <button
                        type="button"
                        onClick={() => void onRemoveMcp(srv.name)}
                        title={`Remove ${srv.name}`}
                        className="rounded-lg border border-rose-500/30 bg-rose-500/10 p-1.5 text-rose-300 transition hover:bg-rose-500/25"
                      >
                        <Trash2 className="h-3.5 w-3.5" />
                      </button>
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </section>
      </div>

      {configTarget && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-sm"
          onClick={() => setConfigTarget(null)}
        >
          <div
            className="w-full max-w-md overflow-hidden rounded-xl border border-white/[0.1] bg-[#141720] shadow-2xl"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="flex items-center justify-between border-b border-white/[0.07] px-4 py-3">
              <strong className="text-sm text-white">
                Configure {providerName(configTarget)}
              </strong>
              <button
                type="button"
                onClick={() => setConfigTarget(null)}
                className="rounded p-1 text-slate-400 hover:bg-white/[0.08] hover:text-white"
              >
                <X className="h-4 w-4" />
              </button>
            </div>

            <div className="p-4">
              <div className="mb-4 flex gap-1 rounded-lg border border-white/[0.08] bg-[#0b0c10] p-1 text-xs">
                <button
                  type="button"
                  onClick={() => setConfigTab("api_key")}
                  className={`flex-1 rounded-md py-1.5 font-medium transition ${
                    configTab === "api_key"
                      ? "bg-indigo-500 text-white"
                      : "text-slate-400 hover:text-white"
                  }`}
                >
                  API Key
                </button>
                <button
                  type="button"
                  onClick={() => setConfigTab("cli")}
                  className={`flex-1 rounded-md py-1.5 font-medium transition ${
                    configTab === "cli"
                      ? "bg-indigo-500 text-white"
                      : "text-slate-400 hover:text-white"
                  }`}
                >
                  CLI Tool
                </button>
              </div>

              {configTab === "api_key" ? (
                <div className="space-y-3 text-xs">
                  <div>
                    <label className="mb-1 block text-slate-400">API Key</label>
                    <input
                      type="password"
                      value={apiKeyInput}
                      onChange={(e) => setApiKeyInput(e.target.value)}
                      placeholder="sk-..."
                      className="w-full rounded-lg border border-white/[0.08] bg-[#0b0c10] px-3 py-2 font-mono text-white outline-none focus:border-indigo-500"
                    />
                  </div>
                  <div>
                    <label className="mb-1 block text-slate-400">
                      Base URL <span className="text-slate-500">(optional)</span>
                    </label>
                    <input
                      type="text"
                      value={baseUrlInput}
                      onChange={(e) => setBaseUrlInput(e.target.value)}
                      placeholder="https://api.openai.com/v1"
                      className="w-full rounded-lg border border-white/[0.08] bg-[#0b0c10] px-3 py-2 font-mono text-white outline-none focus:border-indigo-500"
                    />
                  </div>
                </div>
              ) : (
                <div className="space-y-3 text-xs">
                  <div>
                    <label className="mb-1 block text-slate-400">CLI Binary</label>
                    <input
                      type="text"
                      value={cliBinaryInput}
                      onChange={(e) => setCliBinaryInput(e.target.value)}
                      placeholder="claude / codex / gh"
                      className="w-full rounded-lg border border-white/[0.08] bg-[#0b0c10] px-3 py-2 font-mono text-white outline-none focus:border-indigo-500"
                    />
                  </div>
                  <p className="text-slate-500">
                    Uses your local CLI authentication session via{" "}
                    <span className="font-mono">connector/configure</span>.
                  </p>
                </div>
              )}
            </div>

            <div className="flex justify-end gap-2 border-t border-white/[0.07] bg-[#101218] px-4 py-3">
              <button
                type="button"
                onClick={() => setConfigTarget(null)}
                className="rounded-lg border border-white/[0.1] px-3 py-1.5 text-xs text-slate-300 hover:bg-[#1b1f2b]"
              >
                Cancel
              </button>
              <button
                type="button"
                disabled={submitting}
                onClick={() => void handleSaveConfig()}
                className="rounded-lg bg-indigo-500 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-indigo-400 disabled:opacity-50"
              >
                Save Connector
              </button>
            </div>
          </div>
        </div>
      )}

      {oauthTarget && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-sm"
          onClick={() => setOauthTarget(null)}
        >
          <div
            className="w-full max-w-md overflow-hidden rounded-xl border border-white/[0.1] bg-[#141720] shadow-2xl"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="flex items-center justify-between border-b border-white/[0.07] px-4 py-3">
              <strong className="text-sm text-white">
                OAuth 2.0 Sign-In — {providerName(oauthTarget)}
              </strong>
              <button
                type="button"
                onClick={() => setOauthTarget(null)}
                className="rounded p-1 text-slate-400 hover:bg-white/[0.08] hover:text-white"
              >
                <X className="h-4 w-4" />
              </button>
            </div>

            <div className="space-y-3 p-4 text-xs">
              <p className="text-slate-400">
                Leave fields blank to use provider defaults, or enter custom OAuth 2.0 PKCE
                endpoints.
              </p>
              <div>
                <label className="mb-1 block text-slate-400">Client ID (optional)</label>
                <input
                  type="text"
                  value={clientIdInput}
                  onChange={(e) => setClientIdInput(e.target.value)}
                  placeholder="client_id"
                  className="w-full rounded-lg border border-white/[0.08] bg-[#0b0c10] px-3 py-2 font-mono text-white outline-none focus:border-indigo-500"
                />
              </div>
              <div>
                <label className="mb-1 block text-slate-400">Authorize URL (optional)</label>
                <input
                  type="text"
                  value={authUrlInput}
                  onChange={(e) => setAuthUrlInput(e.target.value)}
                  placeholder="https://.../oauth/authorize"
                  className="w-full rounded-lg border border-white/[0.08] bg-[#0b0c10] px-3 py-2 font-mono text-white outline-none focus:border-indigo-500"
                />
              </div>
              <div>
                <label className="mb-1 block text-slate-400">Token URL (optional)</label>
                <input
                  type="text"
                  value={tokenUrlInput}
                  onChange={(e) => setTokenUrlInput(e.target.value)}
                  placeholder="https://.../oauth/token"
                  className="w-full rounded-lg border border-white/[0.08] bg-[#0b0c10] px-3 py-2 font-mono text-white outline-none focus:border-indigo-500"
                />
              </div>
              <div>
                <label className="mb-1 block text-slate-400">Scopes</label>
                <input
                  type="text"
                  value={scopesInput}
                  onChange={(e) => setScopesInput(e.target.value)}
                  placeholder="openid profile"
                  className="w-full rounded-lg border border-white/[0.08] bg-[#0b0c10] px-3 py-2 font-mono text-white outline-none focus:border-indigo-500"
                />
              </div>
            </div>

            <div className="flex justify-end gap-2 border-t border-white/[0.07] bg-[#101218] px-4 py-3">
              <button
                type="button"
                onClick={() => setOauthTarget(null)}
                className="rounded-lg border border-white/[0.1] px-3 py-1.5 text-xs text-slate-300 hover:bg-[#1b1f2b]"
              >
                Cancel
              </button>
              <button
                type="button"
                disabled={submitting}
                onClick={() => void handleOAuthSubmit()}
                className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-500 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-indigo-400 disabled:opacity-50"
              >
                <ExternalLink className="h-3.5 w-3.5" />
                Launch Browser Sign-In
              </button>
            </div>
          </div>
        </div>
      )}

      {addMcpOpen && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-sm"
          onClick={() => setAddMcpOpen(false)}
        >
          <div
            className="w-full max-w-md overflow-hidden rounded-xl border border-white/[0.1] bg-[#141720] shadow-2xl"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="flex items-center justify-between border-b border-white/[0.07] px-4 py-3">
              <strong className="text-sm text-white">Add MCP Server</strong>
              <button
                type="button"
                onClick={() => setAddMcpOpen(false)}
                className="rounded p-1 text-slate-400 hover:bg-white/[0.08] hover:text-white"
              >
                <X className="h-4 w-4" />
              </button>
            </div>

            <div className="space-y-3 p-4 text-xs">
              <div>
                <label className="mb-1 block text-slate-400">Server Name</label>
                <input
                  type="text"
                  value={mcpName}
                  onChange={(e) => setMcpName(e.target.value)}
                  placeholder="github-mcp"
                  className="w-full rounded-lg border border-white/[0.08] bg-[#0b0c10] px-3 py-2 text-white outline-none focus:border-indigo-500"
                />
              </div>

              <div className="flex gap-1 rounded-lg border border-white/[0.08] bg-[#0b0c10] p-1">
                <button
                  type="button"
                  onClick={() => setMcpTransport("stdio")}
                  className={`flex-1 rounded-md py-1.5 font-medium transition ${
                    mcpTransport === "stdio"
                      ? "bg-indigo-500 text-white"
                      : "text-slate-400 hover:text-white"
                  }`}
                >
                  Stdio
                </button>
                <button
                  type="button"
                  onClick={() => setMcpTransport("streamable_http")}
                  className={`flex-1 rounded-md py-1.5 font-medium transition ${
                    mcpTransport === "streamable_http"
                      ? "bg-indigo-500 text-white"
                      : "text-slate-400 hover:text-white"
                  }`}
                >
                  Streamable HTTP
                </button>
              </div>

              {mcpTransport === "stdio" ? (
                <>
                  <div>
                    <label className="mb-1 block text-slate-400">Command</label>
                    <input
                      type="text"
                      value={mcpCommand}
                      onChange={(e) => setMcpCommand(e.target.value)}
                      placeholder="npx"
                      className="w-full rounded-lg border border-white/[0.08] bg-[#0b0c10] px-3 py-2 font-mono text-white outline-none focus:border-indigo-500"
                    />
                  </div>
                  <div>
                    <label className="mb-1 block text-slate-400">Arguments (space-separated)</label>
                    <input
                      type="text"
                      value={mcpArgs}
                      onChange={(e) => setMcpArgs(e.target.value)}
                      placeholder="-y @modelcontextprotocol/server-filesystem ."
                      className="w-full rounded-lg border border-white/[0.08] bg-[#0b0c10] px-3 py-2 font-mono text-white outline-none focus:border-indigo-500"
                    />
                  </div>
                </>
              ) : (
                <>
                  <div>
                    <label className="mb-1 block text-slate-400">Endpoint URL</label>
                    <input
                      type="text"
                      value={mcpUrl}
                      onChange={(e) => setMcpUrl(e.target.value)}
                      placeholder="https://mcp.example.com/sse"
                      className="w-full rounded-lg border border-white/[0.08] bg-[#0b0c10] px-3 py-2 font-mono text-white outline-none focus:border-indigo-500"
                    />
                  </div>
                  <div>
                    <label className="mb-1 block text-slate-400">
                      Headers <span className="text-slate-500">(Key: Value, one per line)</span>
                    </label>
                    <textarea
                      rows={3}
                      value={mcpHeaders}
                      onChange={(e) => setMcpHeaders(e.target.value)}
                      placeholder="Authorization: Bearer ..."
                      className="w-full rounded-lg border border-white/[0.08] bg-[#0b0c10] px-3 py-2 font-mono text-white outline-none focus:border-indigo-500"
                    />
                  </div>
                </>
              )}
            </div>

            <div className="flex justify-end gap-2 border-t border-white/[0.07] bg-[#101218] px-4 py-3">
              <button
                type="button"
                onClick={() => setAddMcpOpen(false)}
                className="rounded-lg border border-white/[0.1] px-3 py-1.5 text-xs text-slate-300 hover:bg-[#1b1f2b]"
              >
                Cancel
              </button>
              <button
                type="button"
                disabled={
                  submitting ||
                  !mcpName.trim() ||
                  (mcpTransport === "stdio" ? !mcpCommand.trim() : !mcpUrl.trim())
                }
                onClick={() => void handleAddMcpSubmit()}
                className="rounded-lg bg-indigo-500 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-indigo-400 disabled:opacity-50"
              >
                Add Server
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
