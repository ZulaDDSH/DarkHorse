import { KeyRound, RefreshCw, Server, Terminal } from "lucide-react";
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
  onToggleMcp: (name: string, enabled: boolean) => Promise<void>;
}

function providerName(provider: ProviderKind): string {
  switch (provider.kind) {
    case "anthropic":
      return "Anthropic";
    case "open_ai":
      return "OpenAI";
    case "open_ai_compatible":
      return "OpenAI-Compatible";
    case "custom":
      return provider.name || "Custom";
  }
}

function authModeLabel(mode: AuthMode): string {
  switch (mode) {
    case "o_auth":
      return "OAuth 2.0 PKCE";
    case "api_key":
      return "API Key";
    case "cli":
      return "CLI Auth";
  }
}

function cliHint(provider: ProviderKind, mode: AuthMode): string {
  switch (provider.kind) {
    case "anthropic":
      return mode === "o_auth"
        ? "darkhorse auth login --provider anthropic"
        : "export ANTHROPIC_API_KEY=sk-ant-...";
    case "open_ai":
      return mode === "o_auth"
        ? "darkhorse auth login --provider openai"
        : "export OPENAI_API_KEY=sk-...";
    case "open_ai_compatible":
      return "export OPENAI_BASE_URL=http://localhost:11434/v1";
    case "custom":
      return "gh auth status  # or configure MCP server in darkhorse.toml";
  }
}

export function ConnectorsView({
  connectors,
  mcpServers,
  onRefreshConnectors,
  onRefreshMcp,
  onToggleMcp,
}: ConnectorsViewProps) {
  return (
    <div className="h-full overflow-y-auto px-6 py-6">
      <div className="mx-auto max-w-5xl space-y-6">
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

          <div className="grid grid-cols-1 gap-3 md:grid-cols-2">
            {connectors.map((c, idx) => (
              <div key={idx} className="studio-card flex flex-col justify-between gap-3 p-4">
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
                      {c.connected ? "Connected" : "Disconnected"}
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

                <div className="flex items-center gap-2 rounded-lg border border-white/[0.06] bg-[#0b0c10] px-2.5 py-1.5 font-mono text-[11px] text-slate-400">
                  <Terminal className="h-3 w-3 shrink-0 text-slate-500" />
                  <span className="truncate">{cliHint(c.provider, c.auth_mode)}</span>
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
            <button
              type="button"
              onClick={() => void onRefreshMcp()}
              className="inline-flex items-center gap-1.5 rounded-lg border border-white/[0.1] bg-[#141720] px-3 py-1.5 text-xs font-medium text-slate-200 transition hover:bg-[#1b1f2b]"
            >
              <RefreshCw className="h-3.5 w-3.5" /> Refresh MCP
            </button>
          </div>

          {mcpServers.length === 0 ? (
            <div className="studio-card p-8 text-center text-xs text-slate-500">
              No MCP servers reported by agent-harness yet.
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

                    <button
                      type="button"
                      onClick={() => void onToggleMcp(srv.name, !srv.enabled)}
                      className={`shrink-0 rounded-lg border px-3 py-1.5 text-xs font-medium transition ${
                        srv.enabled
                          ? "border-emerald-500/40 bg-emerald-500/15 text-emerald-300 hover:bg-emerald-500/25"
                          : "border-white/[0.1] bg-[#1b1f2b] text-slate-300 hover:bg-[#222738]"
                      }`}
                    >
                      {srv.enabled ? "Enabled (Disable)" : "Disabled (Enable)"}
                    </button>
                  </div>
                );
              })}
            </div>
          )}
        </section>
      </div>
    </div>
  );
}
