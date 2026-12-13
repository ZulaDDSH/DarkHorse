import { Plus, RefreshCw, Server, Trash2 } from "lucide-react";
import type { McpServerConfig } from "../../lib/types";

interface McpSectionProps {
  mcpServers: McpServerConfig[];
  onRefreshMcp: () => Promise<void>;
  onOpenAddMcp: () => void;
  onToggleMcp: (name: string, enabled: boolean) => Promise<void>;
  onRemoveMcp: (name: string) => Promise<void>;
}

export function McpSection({
  mcpServers,
  onRefreshMcp,
  onOpenAddMcp,
  onToggleMcp,
  onRemoveMcp,
}: McpSectionProps) {
  return (
    <section>
      <div className="mb-3 flex items-center justify-between">
        <div className="flex items-center gap-2">
          <Server className="h-4 w-4 text-[#9AA2B1]" />
          <h2 className="text-[14px] font-semibold text-[#ECEEF2]">
            MCP Servers ({mcpServers.length})
          </h2>
        </div>
        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={onOpenAddMcp}
            className="inline-flex items-center gap-1.5 rounded-lg bg-[#ECEEF2] px-3 py-1.5 text-[13px] font-semibold text-[#141518] transition hover:bg-white"
          >
            <Plus className="h-3.5 w-3.5" /> Add MCP Server
          </button>
          <button
            type="button"
            onClick={() => void onRefreshMcp()}
            className="inline-flex items-center gap-1.5 rounded-lg border border-[#2D313A] bg-[#202329] px-3 py-1.5 text-[13px] font-medium text-[#ECEEF2] transition hover:bg-[#262A32]"
          >
            <RefreshCw className="h-3.5 w-3.5" /> Refresh
          </button>
        </div>
      </div>

      {mcpServers.length === 0 ? (
        <div className="studio-card p-8 text-center text-[13px] text-[#687080]">
          No MCP servers configured yet.
        </div>
      ) : (
        <div className="grid w-full grid-cols-1 gap-3 lg:grid-cols-2">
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
                    <strong className="text-[14px] text-[#ECEEF2]">{srv.name}</strong>
                    <span className="rounded bg-[#262A32] px-2 py-0.5 font-mono text-[11px] text-[#9AA2B1]">
                      {transportBadge}
                    </span>
                  </div>
                  <div className="mt-1 truncate font-mono text-[12px] text-[#9AA2B1]">{detail}</div>
                </div>

                <div className="flex shrink-0 items-center gap-2">
                  <button
                    type="button"
                    onClick={() => void onToggleMcp(srv.name, !srv.enabled)}
                    className={`rounded-lg border px-3 py-1.5 text-[13px] font-medium transition ${
                      srv.enabled
                        ? "border-emerald-500/40 bg-emerald-500/15 text-emerald-300 hover:bg-emerald-500/25"
                        : "border-[#2D313A] bg-[#191B1F] text-[#9AA2B1] hover:bg-[#262A32] hover:text-[#ECEEF2]"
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
  );
}
