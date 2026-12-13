import { useEffect, useRef, useState } from "react";
import { RefreshCw, Server, Settings2, Webhook, X } from "lucide-react";
import type { HookConfig, McpServerConfig } from "../lib/types";

interface ThreadHooksButtonProps {
  hooks: HookConfig[];
  onToggleHook: (id: string, enabled: boolean) => Promise<void>;
  onRefreshHooks?: () => Promise<void>;
  onOpenHooksSettings?: () => void;
  compact?: boolean;
}

export function ThreadHooksButton({
  hooks,
  onToggleHook,
  onRefreshHooks,
  onOpenHooksSettings,
  compact = false,
}: ThreadHooksButtonProps) {
  const [open, setOpen] = useState(false);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [refreshing, setRefreshing] = useState(false);
  const rootRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (e: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") setOpen(false);
    };
    document.addEventListener("mousedown", onPointerDown);
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("mousedown", onPointerDown);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, [open]);

  const enabledCount = hooks.filter((h) => h.enabled).length;

  const handleToggle = async (h: HookConfig) => {
    setBusyId(h.id);
    try {
      await onToggleHook(h.id, !h.enabled);
    } finally {
      setBusyId(null);
    }
  };

  const handleRefresh = async () => {
    if (!onRefreshHooks || refreshing) return;
    setRefreshing(true);
    try {
      await onRefreshHooks();
    } finally {
      setRefreshing(false);
    }
  };

  return (
    <div ref={rootRef} className="relative">
      <button
        type="button"
        aria-expanded={open}
        aria-label="Toggle thread hooks"
        title={`Hooks (${enabledCount}/${hooks.length} enabled) — click to toggle on demand`}
        onClick={() => setOpen((prev) => !prev)}
        className={`relative inline-flex items-center justify-center gap-1 rounded-lg border transition ${
          compact ? "px-2 py-1 text-[11.5px]" : "px-2 py-1.5 text-[12px]"
        } ${
          open
            ? "border-indigo-400/50 bg-[#262A32] text-indigo-300"
            : enabledCount > 0
              ? "border-indigo-400/30 bg-indigo-500/10 text-indigo-200 hover:bg-indigo-500/20"
              : "border-[#2D313A] bg-[#191B1F] text-[#9AA2B1] hover:bg-[#262A32] hover:text-[#ECEEF2]"
        }`}
      >
        <Webhook className="h-3.5 w-3.5 shrink-0" />
        {enabledCount > 0 && (
          <span className="font-mono text-[10.5px] font-semibold">{enabledCount}</span>
        )}
      </button>

      {open && (
        <div
          role="dialog"
          aria-label="Thread Hooks"
          style={{ backgroundColor: "#14161c", backdropFilter: "none" }}
          className="absolute bottom-full left-0 z-50 mb-2 flex max-h-80 w-80 flex-col overflow-hidden rounded-xl border border-[#3a404d] shadow-2xl"
        >
          <div className="flex items-center justify-between gap-2 border-b border-[#2D313A] px-3 py-2">
            <span className="inline-flex items-center gap-1.5 text-[12px] font-semibold text-[#ECEEF2]">
              <Webhook className="h-3.5 w-3.5 text-indigo-400" />
              <span>Hooks ({enabledCount}/{hooks.length})</span>
            </span>
            <div className="flex items-center gap-1">
              {onRefreshHooks && (
                <button
                  type="button"
                  disabled={refreshing}
                  onClick={() => void handleRefresh()}
                  title="Refresh hooks"
                  className="rounded p-1 text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2] disabled:opacity-50"
                >
                  <RefreshCw className={`h-3 w-3 ${refreshing ? "animate-spin" : ""}`} />
                </button>
              )}
              {onOpenHooksSettings && (
                <button
                  type="button"
                  onClick={() => {
                    setOpen(false);
                    onOpenHooksSettings();
                  }}
                  title="Open Hooks Settings"
                  className="rounded p-1 text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
                >
                  <Settings2 className="h-3 w-3" />
                </button>
              )}
              <button
                type="button"
                onClick={() => setOpen(false)}
                className="rounded p-1 text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
              >
                <X className="h-3 w-3" />
              </button>
            </div>
          </div>

          <div className="flex-1 divide-y divide-white/[0.05] overflow-y-auto">
            {hooks.length === 0 ? (
              <div className="p-4 text-center text-[11.5px] text-[#9AA2B1]">
                <p>No hooks configured yet.</p>
                {onOpenHooksSettings && (
                  <button
                    type="button"
                    onClick={() => {
                      setOpen(false);
                      onOpenHooksSettings();
                    }}
                    className="mt-2 rounded-md border border-indigo-400/40 bg-indigo-500/15 px-2.5 py-1 text-[11px] font-semibold text-indigo-200 hover:bg-indigo-500/25"
                  >
                    Configure or Import Hooks
                  </button>
                )}
              </div>
            ) : (
              hooks.map((hook) => (
                <div
                  key={hook.id}
                  className="flex items-center justify-between gap-2.5 px-3 py-2 hover:bg-[#1E2128]"
                >
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-1.5">
                      <span className="truncate text-[12px] font-medium text-[#ECEEF2]">
                        {hook.name}
                      </span>
                      <span className="shrink-0 rounded bg-[#262A32] px-1.5 py-0.5 font-mono text-[9.5px] text-indigo-300">
                        {hook.event}
                      </span>
                    </div>
                    <div className="truncate font-mono text-[10px] text-[#687080]" title={hook.command}>
                      {hook.command}
                    </div>
                  </div>
                  <button
                    type="button"
                    role="switch"
                    aria-checked={hook.enabled}
                    disabled={busyId === hook.id}
                    onClick={() => void handleToggle(hook)}
                    className={`relative inline-flex h-4.5 w-8 shrink-0 items-center rounded-full border transition disabled:opacity-50 ${
                      hook.enabled
                        ? "border-emerald-400/50 bg-emerald-500"
                        : "border-[#2D313A] bg-[#101218]"
                    }`}
                  >
                    <span
                      className={`inline-block h-3 w-3 rounded-full bg-white transition-transform ${
                        hook.enabled ? "translate-x-4" : "translate-x-0.5"
                      }`}
                    />
                  </button>
                </div>
              ))
            )}
          </div>
        </div>
      )}
    </div>
  );
}

interface ThreadMcpButtonProps {
  mcpServers: McpServerConfig[];
  onToggleMcp: (name: string, enabled: boolean) => Promise<void>;
  onRefreshMcp?: () => Promise<void>;
  onOpenMcpSettings?: () => void;
  compact?: boolean;
}

export function ThreadMcpButton({
  mcpServers,
  onToggleMcp,
  onRefreshMcp,
  onOpenMcpSettings,
  compact = false,
}: ThreadMcpButtonProps) {
  const [open, setOpen] = useState(false);
  const [busyName, setBusyName] = useState<string | null>(null);
  const [refreshing, setRefreshing] = useState(false);
  const rootRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (e: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") setOpen(false);
    };
    document.addEventListener("mousedown", onPointerDown);
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("mousedown", onPointerDown);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, [open]);

  const enabledCount = mcpServers.filter((s) => s.enabled).length;

  const handleToggle = async (srv: McpServerConfig) => {
    setBusyName(srv.name);
    try {
      await onToggleMcp(srv.name, !srv.enabled);
    } finally {
      setBusyName(null);
    }
  };

  const handleRefresh = async () => {
    if (!onRefreshMcp || refreshing) return;
    setRefreshing(true);
    try {
      await onRefreshMcp();
    } finally {
      setRefreshing(false);
    }
  };

  return (
    <div ref={rootRef} className="relative">
      <button
        type="button"
        aria-expanded={open}
        aria-label="Toggle thread MCP servers"
        title={`MCP Servers (${enabledCount}/${mcpServers.length} enabled) — click to toggle on demand`}
        onClick={() => setOpen((prev) => !prev)}
        className={`relative inline-flex items-center justify-center gap-1 rounded-lg border transition ${
          compact ? "px-2 py-1 text-[11.5px]" : "px-2 py-1.5 text-[12px]"
        } ${
          open
            ? "border-emerald-400/50 bg-[#262A32] text-emerald-300"
            : enabledCount > 0
              ? "border-emerald-500/30 bg-emerald-500/10 text-emerald-200 hover:bg-emerald-500/20"
              : "border-[#2D313A] bg-[#191B1F] text-[#9AA2B1] hover:bg-[#262A32] hover:text-[#ECEEF2]"
        }`}
      >
        <Server className="h-3.5 w-3.5 shrink-0" />
        {enabledCount > 0 && (
          <span className="font-mono text-[10.5px] font-semibold">{enabledCount}</span>
        )}
      </button>

      {open && (
        <div
          role="dialog"
          aria-label="Thread MCP Servers"
          style={{ backgroundColor: "#14161c", backdropFilter: "none" }}
          className="absolute bottom-full left-0 z-50 mb-2 flex max-h-80 w-80 flex-col overflow-hidden rounded-xl border border-[#3a404d] shadow-2xl"
        >
          <div className="flex items-center justify-between gap-2 border-b border-[#2D313A] px-3 py-2">
            <span className="inline-flex items-center gap-1.5 text-[12px] font-semibold text-[#ECEEF2]">
              <Server className="h-3.5 w-3.5 text-emerald-400" />
              <span>MCP Servers ({enabledCount}/{mcpServers.length})</span>
            </span>
            <div className="flex items-center gap-1">
              {onRefreshMcp && (
                <button
                  type="button"
                  disabled={refreshing}
                  onClick={() => void handleRefresh()}
                  title="Refresh MCP servers"
                  className="rounded p-1 text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2] disabled:opacity-50"
                >
                  <RefreshCw className={`h-3 w-3 ${refreshing ? "animate-spin" : ""}`} />
                </button>
              )}
              {onOpenMcpSettings && (
                <button
                  type="button"
                  onClick={() => {
                    setOpen(false);
                    onOpenMcpSettings();
                  }}
                  title="Open MCP Settings"
                  className="rounded p-1 text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
                >
                  <Settings2 className="h-3 w-3" />
                </button>
              )}
              <button
                type="button"
                onClick={() => setOpen(false)}
                className="rounded p-1 text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
              >
                <X className="h-3 w-3" />
              </button>
            </div>
          </div>

          <div className="flex-1 divide-y divide-white/[0.05] overflow-y-auto">
            {mcpServers.length === 0 ? (
              <div className="p-4 text-center text-[11.5px] text-[#9AA2B1]">
                <p>No MCP servers configured yet.</p>
                {onOpenMcpSettings && (
                  <button
                    type="button"
                    onClick={() => {
                      setOpen(false);
                      onOpenMcpSettings();
                    }}
                    className="mt-2 rounded-md border border-emerald-400/40 bg-emerald-500/15 px-2.5 py-1 text-[11px] font-semibold text-emerald-200 hover:bg-emerald-500/25"
                  >
                    Add MCP Server
                  </button>
                )}
              </div>
            ) : (
              mcpServers.map((srv) => {
                const detail =
                  srv.transport.transport === "stdio"
                    ? `${srv.transport.command} ${srv.transport.args.join(" ")}`.trim()
                    : srv.transport.url;
                return (
                  <div
                    key={srv.name}
                    className="flex items-center justify-between gap-2.5 px-3 py-2 hover:bg-[#1E2128]"
                  >
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center gap-1.5">
                        <span className="truncate text-[12px] font-medium text-[#ECEEF2]">
                          {srv.name}
                        </span>
                        <span className="shrink-0 rounded bg-[#262A32] px-1.5 py-0.5 font-mono text-[9.5px] text-emerald-300">
                          {srv.transport.transport}
                        </span>
                      </div>
                      <div className="truncate font-mono text-[10px] text-[#687080]" title={detail}>
                        {detail}
                      </div>
                    </div>
                    <button
                      type="button"
                      role="switch"
                      aria-checked={srv.enabled}
                      disabled={busyName === srv.name}
                      onClick={() => void handleToggle(srv)}
                      className={`relative inline-flex h-4.5 w-8 shrink-0 items-center rounded-full border transition disabled:opacity-50 ${
                        srv.enabled
                          ? "border-emerald-400/50 bg-emerald-500"
                          : "border-[#2D313A] bg-[#101218]"
                      }`}
                    >
                      <span
                        className={`inline-block h-3 w-3 rounded-full bg-white transition-transform ${
                          srv.enabled ? "translate-x-4" : "translate-x-0.5"
                        }`}
                      />
                    </button>
                  </div>
                );
              })
            )}
          </div>
        </div>
      )}
    </div>
  );
}
