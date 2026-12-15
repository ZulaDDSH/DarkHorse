import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import {
  AlertTriangle,
  Boxes,
  CheckCircle2,
  ChevronLeft,
  ChevronRight,
  Cpu,
  Download,
  FileCode2,
  Globe,
  Package,
  Power,
  RefreshCw,
  Search,
  Server,
  Trash2,
} from "lucide-react";
import { SkillsTabPanel } from "../components/SkillsTabPanel";
import type {
  InstalledPluginInfo,
  PluginKind,
  PluginRegistrySyncResult,
  RegistryPluginEntry,
} from "../lib/types";

type KindFilter = "all" | PluginKind;
type PluginPageTab = "available" | "installed" | "skills";
const PLUGINS_PER_PAGE = 10;

function buildPageNumbers(current: number, total: number): Array<number | "ellipsis"> {
  if (total <= 7) {
    return Array.from({ length: total }, (_, idx) => idx + 1);
  }
  const pages: Array<number | "ellipsis"> = [1];
  const start = Math.max(2, current - 1);
  const end = Math.min(total - 1, current + 1);
  if (start > 2) pages.push("ellipsis");
  for (let p = start; p <= end; p += 1) pages.push(p);
  if (end < total - 1) pages.push("ellipsis");
  pages.push(total);
  return pages;
}

function PaginationBar({
  page,
  totalPages,
  totalItems,
  pageSize,
  onPageChange,
}: {
  page: number;
  totalPages: number;
  totalItems: number;
  pageSize: number;
  onPageChange: (next: number) => void;
}) {
  if (totalItems === 0) return null;
  const startIdx = (page - 1) * pageSize + 1;
  const endIdx = Math.min(totalItems, page * pageSize);
  const numbers = buildPageNumbers(page, totalPages);
  return (
    <div className="flex flex-wrap items-center justify-between gap-3 pt-2 text-xs text-[#9AA2B1]">
      <span className="font-mono text-[11px]">
        Showing {startIdx}–{endIdx} of {totalItems}
      </span>
      {totalPages > 1 && (
        <div className="flex items-center gap-1">
          <button
            type="button"
            disabled={page <= 1}
            onClick={() => onPageChange(page - 1)}
            className="inline-flex items-center gap-1 rounded-md border border-[#2D313A] bg-[#141518] px-2.5 py-1 text-[11px] text-[#ECEEF2] transition hover:bg-[#202329] disabled:opacity-40"
          >
            <ChevronLeft className="h-3.5 w-3.5" />
            <span>Prev</span>
          </button>
          {numbers.map((entry, idx) =>
            entry === "ellipsis" ? (
              <span key={`e-${idx}`} className="px-1.5 text-[#687080]">
                …
              </span>
            ) : (
              <button
                key={entry}
                type="button"
                onClick={() => onPageChange(entry)}
                aria-current={entry === page ? "page" : undefined}
                className={`min-w-[28px] rounded-md border px-2 py-1 font-mono text-[11px] transition ${
                  entry === page
                    ? "border-indigo-400/60 bg-indigo-500/25 font-semibold text-indigo-100"
                    : "border-[#2D313A] bg-[#141518] text-[#9AA2B1] hover:bg-[#202329] hover:text-[#ECEEF2]"
                }`}
              >
                {entry}
              </button>
            ),
          )}
          <button
            type="button"
            disabled={page >= totalPages}
            onClick={() => onPageChange(page + 1)}
            className="inline-flex items-center gap-1 rounded-md border border-[#2D313A] bg-[#141518] px-2.5 py-1 text-[11px] text-[#ECEEF2] transition hover:bg-[#202329] disabled:opacity-40"
          >
            <span>Next</span>
            <ChevronRight className="h-3.5 w-3.5" />
          </button>
        </div>
      )}
    </div>
  );
}

interface PluginsViewProps {
  harnessConnected: boolean;
  onSyncRegistry: (registryUrl?: string | null) => Promise<PluginRegistrySyncResult | null>;
  onListAvailable: (
    kind?: PluginKind | null,
    query?: string | null,
  ) => Promise<RegistryPluginEntry[] | null>;
  onListInstalled: () => Promise<InstalledPluginInfo[] | null>;
  onInstallPlugin: (pluginId: string) => Promise<InstalledPluginInfo | null>;
  onUninstallPlugin: (pluginId: string) => Promise<boolean>;
  onSetPluginEnabled: (pluginId: string, enabled: boolean) => Promise<InstalledPluginInfo | null>;
}

const KIND_FILTERS: { id: KindFilter; label: string }[] = [
  { id: "all", label: "All" },
  { id: "skill_pack", label: "Skill Packs" },
  { id: "mcp_bundle", label: "MCP Bundles" },
  { id: "wasm_tool", label: "WASM" },
];

function kindBadge(kind: PluginKind): {
  label: string;
  className: string;
  icon: ReactNode;
} {
  switch (kind) {
    case "skill_pack":
      return {
        label: "Skill Pack",
        className: "border-indigo-500/30 bg-indigo-500/15 text-indigo-300",
        icon: <FileCode2 className="h-3 w-3" />,
      };
    case "mcp_bundle":
      return {
        label: "MCP Bundle",
        className: "border-sky-500/30 bg-sky-500/15 text-sky-300",
        icon: <Server className="h-3 w-3" />,
      };
    case "wasm_tool":
      return {
        label: "WASM",
        className: "border-amber-500/30 bg-amber-500/15 text-amber-300",
        icon: <Cpu className="h-3 w-3" />,
      };
  }
}

export function PluginsView({
  harnessConnected,
  onSyncRegistry,
  onListAvailable,
  onListInstalled,
  onInstallPlugin,
  onUninstallPlugin,
  onSetPluginEnabled,
}: PluginsViewProps) {
  const [registryUrl, setRegistryUrl] = useState("");
  const [showCustomRegistry, setShowCustomRegistry] = useState(false);
  const [pageTab, setPageTab] = useState<PluginPageTab>("available");
  const [searchQuery, setSearchQuery] = useState("");
  const [debouncedQuery, setDebouncedQuery] = useState("");
  const [kindFilter, setKindFilter] = useState<KindFilter>("all");
  const [availablePage, setAvailablePage] = useState(1);
  const [installedPage, setInstalledPage] = useState(1);

  const [available, setAvailable] = useState<RegistryPluginEntry[]>([]);
  const [installed, setInstalled] = useState<InstalledPluginInfo[]>([]);
  const [lastSync, setLastSync] = useState<PluginRegistrySyncResult | null>(null);

  const [loading, setLoading] = useState(false);
  const [syncing, setSyncing] = useState(false);
  const [busyPluginId, setBusyPluginId] = useState<string | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [rowError, setRowError] = useState<Record<string, string>>({});
  const [pendingUninstallId, setPendingUninstallId] = useState<string | null>(null);
  const [errorSource, setErrorSource] = useState<"list" | "sync">("list");
  const refreshSeqRef = useRef(0);

  const refreshPlugins = useCallback(
    async (kind: KindFilter, query: string) => {
      const seq = ++refreshSeqRef.current;
      setLoading(true);
      setLoadError(null);
      setErrorSource("list");
      let failed = false;
      try {
        const [availRes, instRes] = await Promise.all([
          onListAvailable(kind === "all" ? null : kind, query.trim() || null).catch(() => {
            failed = true;
            return null;
          }),
          onListInstalled().catch(() => {
            failed = true;
            return null;
          }),
        ]);
        if (seq !== refreshSeqRef.current) return;
        if (availRes !== null) {
          setAvailable(availRes);
        } else {
          failed = true;
        }
        if (instRes !== null) {
          setInstalled(instRes);
        } else {
          failed = true;
        }
        if (failed) {
          setErrorSource("list");
          setLoadError("Some plugin data could not be loaded. Check the harness connection and retry.");
        }
      } catch {
        if (seq !== refreshSeqRef.current) return;
        setErrorSource("list");
        setLoadError("Failed to load plugins. Check the harness connection and retry.");
      } finally {
        if (seq === refreshSeqRef.current) setLoading(false);
      }
    },
    [onListAvailable, onListInstalled],
  );

  useEffect(() => {
    const timer = window.setTimeout(() => {
      setDebouncedQuery(searchQuery);
    }, 250);
    return () => window.clearTimeout(timer);
  }, [searchQuery]);

  useEffect(() => {
    setAvailablePage(1);
    setInstalledPage(1);
  }, [debouncedQuery, kindFilter, pageTab]);

  useEffect(() => {
    if (!harnessConnected) {
      setErrorSource("list");
      setLoadError("Harness offline — sync, install, and refresh are unavailable until agent-harness connects.");
      return;
    }
    void refreshPlugins(kindFilter, debouncedQuery);
  }, [harnessConnected, kindFilter, debouncedQuery, refreshPlugins]);

  const handleSync = async () => {
    setSyncing(true);
    setLoadError(null);
    setErrorSource("sync");
    try {
      const res = await onSyncRegistry(registryUrl.trim() || null);
      if (res) {
        setLastSync(res);
        await refreshPlugins(kindFilter, searchQuery);
      } else {
        setErrorSource("sync");
        setLoadError("Registry sync failed. Check the URL and harness connection, then retry.");
      }
    } catch {
      setErrorSource("sync");
      setLoadError("Registry sync failed. Check the URL and harness connection, then retry.");
    } finally {
      setSyncing(false);
    }
  };

  const handleInstall = async (pluginId: string) => {
    setBusyPluginId(pluginId);
    setRowError((prev) => ({ ...prev, [pluginId]: "" }));
    try {
      const res = await onInstallPlugin(pluginId);
      if (res) {
        await refreshPlugins(kindFilter, searchQuery);
      } else {
        setRowError((prev) => ({ ...prev, [pluginId]: "Install failed. The harness returned no plugin." }));
      }
    } catch {
      setRowError((prev) => ({ ...prev, [pluginId]: "Install failed. See notifications for details." }));
    } finally {
      setBusyPluginId(null);
    }
  };

  const handleUninstall = async (pluginId: string) => {
    if (pendingUninstallId !== pluginId) {
      setPendingUninstallId(pluginId);
      return;
    }
    setBusyPluginId(pluginId);
    setPendingUninstallId(null);
    setRowError((prev) => ({ ...prev, [pluginId]: "" }));
    try {
      const removed = await onUninstallPlugin(pluginId);
      if (removed) {
        await refreshPlugins(kindFilter, searchQuery);
      } else {
        setRowError((prev) => ({ ...prev, [pluginId]: "Uninstall did not remove this plugin." }));
      }
    } catch {
      setRowError((prev) => ({ ...prev, [pluginId]: "Uninstall failed. See notifications for details." }));
    } finally {
      setBusyPluginId(null);
    }
  };

  const handleToggleEnabled = async (pluginId: string, nextEnabled: boolean) => {
    setBusyPluginId(pluginId);
    setRowError((prev) => ({ ...prev, [pluginId]: "" }));
    try {
      const res = await onSetPluginEnabled(pluginId, nextEnabled);
      if (res) {
        await refreshPlugins(kindFilter, searchQuery);
      } else {
        setRowError((prev) => ({ ...prev, [pluginId]: "Enable/disable failed. The harness returned no plugin." }));
      }
    } catch {
      setRowError((prev) => ({ ...prev, [pluginId]: "Enable/disable failed. See notifications for details." }));
    } finally {
      setBusyPluginId(null);
    }
  };

  const filteredInstalled = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    return installed.filter((item) => {
      if (kindFilter !== "all" && item.manifest.kind !== kindFilter) {
        return false;
      }
      if (!q) return true;
      const m = item.manifest;
      return (
        m.name.toLowerCase().includes(q) ||
        m.id.toLowerCase().includes(q) ||
        m.description.toLowerCase().includes(q) ||
        m.author.toLowerCase().includes(q) ||
        m.tags.some((t) => t.toLowerCase().includes(q))
      );
    });
  }, [installed, kindFilter, searchQuery]);

  const installedTotalPages = Math.max(1, Math.ceil(filteredInstalled.length / PLUGINS_PER_PAGE));
  const safeInstalledPage = Math.min(installedPage, installedTotalPages);
  const pagedInstalled = useMemo(
    () =>
      filteredInstalled.slice(
        (safeInstalledPage - 1) * PLUGINS_PER_PAGE,
        safeInstalledPage * PLUGINS_PER_PAGE,
      ),
    [filteredInstalled, safeInstalledPage],
  );

  const availableTotalPages = Math.max(1, Math.ceil(available.length / PLUGINS_PER_PAGE));
  const safeAvailablePage = Math.min(availablePage, availableTotalPages);
  const pagedAvailable = useMemo(
    () =>
      available.slice(
        (safeAvailablePage - 1) * PLUGINS_PER_PAGE,
        safeAvailablePage * PLUGINS_PER_PAGE,
      ),
    [available, safeAvailablePage],
  );

  const installedById = useMemo(() => {
    const map = new Map<string, InstalledPluginInfo>();
    for (const item of installed) {
      map.set(item.manifest.id, item);
    }
    return map;
  }, [installed]);

  return (
    <div className="h-full w-full overflow-y-auto bg-[#0b0c10] p-6">
      <div className="w-full space-y-6">
        <div className="flex flex-wrap items-center justify-between gap-4 border-b border-white/[0.07] pb-4">
          <div>
            <div className="flex items-center gap-2">
              <Boxes className="h-5 w-5 text-indigo-400" />
              <h1 className="text-lg font-semibold text-white">Plugin Marketplace</h1>
              <span className="rounded-full border border-white/[0.08] bg-[#141720] px-2 py-0.5 font-mono text-[11px] text-slate-300">
                {installed.length} installed · {available.length} available
              </span>
            </div>
            <p className="mt-1 text-xs text-slate-400">
              Sync plugin registries, inspect declared capabilities, and manage Skill Packs, MCP
              Bundles, and WASM plugins.
            </p>
          </div>

          <div className="flex shrink-0 items-center gap-2">
            <button
              type="button"
              onClick={() => setShowCustomRegistry((v) => !v)}
              className="inline-flex shrink-0 items-center gap-1.5 rounded-lg border border-white/[0.1] bg-[#141720] px-3 py-1.5 text-xs font-medium text-slate-300 transition hover:bg-[#1b1f2b] hover:text-white"
            >
              <Globe className="h-3.5 w-3.5" />
              <span>Custom Git Registry</span>
            </button>
            <button
              type="button"
              disabled={loading || !harnessConnected}
              onClick={() => void refreshPlugins(kindFilter, searchQuery)}
              className="inline-flex shrink-0 items-center gap-1.5 rounded-lg border border-white/[0.1] bg-[#141720] px-3 py-1.5 text-xs font-medium text-slate-200 transition hover:bg-[#1b1f2b] disabled:opacity-50"
            >
              <RefreshCw className={`h-3.5 w-3.5 ${loading ? "animate-spin" : ""}`} />
              <span>Refresh</span>
            </button>
          </div>
        </div>

        {loadError && (
          <div role="alert" className="flex w-full items-center justify-between gap-3 rounded-lg border border-rose-500/30 bg-rose-500/10 px-4 py-2.5 text-xs text-rose-200">
            <span className="min-w-0">{loadError}</span>
            <button type="button" disabled={!harnessConnected || loading || syncing} onClick={() => void (errorSource === "sync" ? handleSync() : refreshPlugins(kindFilter, searchQuery))} className="shrink-0 rounded-md border border-rose-400/40 px-2.5 py-1 font-medium hover:bg-rose-500/20 disabled:opacity-50">Retry</button>
          </div>
        )}

        {showCustomRegistry && (
          <section className="w-full rounded-xl border border-white/[0.08] bg-[#141720] p-4">
            <div className="flex flex-col gap-3 lg:flex-row lg:items-center">
              <div className="flex min-w-0 flex-1 items-center gap-2 rounded-lg border border-white/[0.08] bg-[#0b0c10] px-3 py-2">
                <Globe className="h-4 w-4 shrink-0 text-slate-500" />
                <input
                  type="text"
                  value={registryUrl}
                  onChange={(e) => setRegistryUrl(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" && !syncing) {
                      void handleSync();
                    }
                  }}
                  placeholder="https://github.com/org/darkhorse-plugins.git or local path"
                  aria-label="Registry URL"
                  className="w-full bg-transparent font-mono text-xs text-white outline-none placeholder:text-slate-500"
                />
              </div>

              <button
                type="button"
                disabled={syncing || !harnessConnected || !registryUrl.trim()}
                onClick={() => void handleSync()}
                className="inline-flex shrink-0 items-center justify-center gap-2 rounded-lg bg-indigo-500 px-4 py-2 text-xs font-semibold text-white transition hover:bg-indigo-400 disabled:opacity-50"
              >
                <RefreshCw className={`h-3.5 w-3.5 ${syncing ? "animate-spin" : ""}`} />
                <span>{syncing ? "Syncing Registry..." : "Sync Registry"}</span>
              </button>
            </div>

            {lastSync && (
              <div className="mt-2.5 flex flex-wrap items-center gap-x-3 gap-y-1 text-[11px] text-emerald-300">
                <span className="inline-flex items-center gap-1">
                  <CheckCircle2 className="h-3.5 w-3.5" />
                  Synced {lastSync.plugin_count} plugin{lastSync.plugin_count === 1 ? "" : "s"}
                </span>
                <span className="font-mono text-slate-400">{lastSync.registry_url}</span>
                <span className="text-slate-500">
                  at {new Date(lastSync.synced_at).toLocaleTimeString()}
                </span>
              </div>
            )}
          </section>
        )}

        <section className="flex w-full flex-col gap-3">
          <div className="flex flex-wrap items-center justify-between gap-3 border-b border-white/[0.07] pb-2.5">
            <div className="flex items-center gap-1.5" role="tablist" aria-label="Plugin pages">
              <button
                type="button"
                role="tab"
                aria-selected={pageTab === "skills"}
                onClick={() => setPageTab("skills")}
                className={`inline-flex items-center gap-2 rounded-lg px-3.5 py-1.5 text-xs font-semibold transition ${
                  pageTab === "skills"
                    ? "bg-[#262A32] text-white"
                    : "text-slate-400 hover:bg-[#141720] hover:text-slate-200"
                }`}
              >
                <FileCode2 className="h-3.5 w-3.5 text-sky-400" />
                <span>Skills (SKILL.md)</span>
              </button>
              <button
                type="button"
                role="tab"
                aria-selected={pageTab === "available"}
                onClick={() => setPageTab("available")}
                className={`inline-flex items-center gap-2 rounded-lg px-3.5 py-1.5 text-xs font-semibold transition ${
                  pageTab === "available"
                    ? "bg-[#262A32] text-white"
                    : "text-slate-400 hover:bg-[#141720] hover:text-slate-200"
                }`}
              >
                <Boxes className="h-3.5 w-3.5 text-indigo-400" />
                <span>Available Plugins</span>
                <span className="rounded-full bg-white/[0.08] px-1.5 py-0.5 font-mono text-[10px] text-slate-300">
                  {available.length}
                </span>
              </button>
              <button
                type="button"
                role="tab"
                aria-selected={pageTab === "installed"}
                onClick={() => setPageTab("installed")}
                className={`inline-flex items-center gap-2 rounded-lg px-3.5 py-1.5 text-xs font-semibold transition ${
                  pageTab === "installed"
                    ? "bg-[#262A32] text-white"
                    : "text-slate-400 hover:bg-[#141720] hover:text-slate-200"
                }`}
              >
                <Package className="h-3.5 w-3.5 text-emerald-400" />
                <span>Installed Plugins</span>
                <span className="rounded-full bg-white/[0.08] px-1.5 py-0.5 font-mono text-[10px] text-slate-300">
                  {filteredInstalled.length}
                </span>
              </button>
            </div>

            <div className="flex flex-wrap items-center gap-1.5" role="group" aria-label="Plugin kind filter">
              {KIND_FILTERS.map((filter) => {
                const active = kindFilter === filter.id;
                return (
                  <button
                    key={filter.id}
                    type="button"
                    onClick={() => setKindFilter(filter.id)}
                    className={`rounded-lg border px-3 py-1.5 text-xs font-medium transition ${
                      active
                        ? "border-indigo-500/40 bg-indigo-500/20 text-indigo-200"
                        : "border-white/[0.08] bg-[#141720] text-slate-400 hover:bg-[#1b1f2b] hover:text-slate-200"
                    }`}
                  >
                    {filter.label}
                  </button>
                );
              })}
            </div>
          </div>

          <div className="flex min-w-0 flex-1 items-center gap-2 rounded-lg border border-white/[0.08] bg-[#141720] px-3 py-2">
            <Search className="h-4 w-4 shrink-0 text-slate-400" />
            <input
              type="text"
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
              placeholder="Search plugins (e.g. C++, Rust, Python, GitHub, Postgres, Playwright)..."
              aria-label="Search plugins"
              className="w-full bg-transparent text-xs text-white outline-none placeholder:text-slate-500"
            />
          </div>
        </section>

        <div className={pageTab === "skills" ? "" : "hidden"}>
          <SkillsTabPanel />
        </div>

        {pageTab === "installed" && (
        <section className="w-full space-y-3">
          <div className="flex items-center justify-between">
            <div className="flex items-center gap-2">
              <Package className="h-4 w-4 text-emerald-400" />
              <h2 className="text-sm font-semibold text-white">Installed Plugins</h2>
              <span className="rounded-full bg-white/[0.07] px-2 py-0.5 font-mono text-[10.5px] text-slate-300">
                {filteredInstalled.length}
              </span>
            </div>
          </div>

          {filteredInstalled.length === 0 ? (
            <div className="w-full rounded-xl border border-dashed border-white/[0.08] bg-[#11131a] px-5 py-8 text-center text-xs text-slate-400">
              {loading
                ? "Loading installed plugins…"
                : installed.length === 0
                  ? "No plugins installed yet. Sync a registry and install a Skill Pack or MCP Bundle below."
                  : "No installed plugins match the current search or kind filter."}
            </div>
          ) : (
            <div className="w-full divide-y divide-[#2D313A]/70 rounded-lg border border-[#2D313A] bg-[#141518]">
              {pagedInstalled.map((item) => {
                const isBusy = busyPluginId === item.manifest.id;
                const badge = kindBadge(item.manifest.kind);
                return (
                  <div
                    key={item.manifest.id}
                    className="flex items-center justify-between gap-4 px-3.5 py-2.5 transition hover:bg-[#202329]"
                  >
                    <div className="min-w-0 flex-1">
                      <div className="flex flex-wrap items-center gap-2">
                        <span className="truncate text-[13px] font-medium text-[#ECEEF2]">
                          {item.manifest.name}
                        </span>
                        <span className="font-mono text-[10.5px] text-[#9AA2B1]">
                          v{item.manifest.version}
                        </span>
                        <span className={`inline-flex items-center gap-1 rounded border px-1.5 py-0.5 text-[10px] font-medium ${badge.className}`}>
                          {badge.label}
                        </span>
                        <span className={`inline-flex items-center gap-1 text-[10.5px] font-medium ${item.enabled ? "text-emerald-300" : "text-[#9AA2B1]"}`}>
                          <span className={`h-1.5 w-1.5 rounded-full ${item.enabled ? "bg-emerald-400" : "bg-slate-600"}`} />
                          {item.enabled ? "Enabled" : "Disabled"}
                        </span>
                      </div>
                      <p className="mt-0.5 truncate text-[12px] text-[#9AA2B1]">
                        {item.manifest.description}
                      </p>
                      {rowError[item.manifest.id] && (
                        <p role="alert" className="mt-1 truncate text-[11px] text-rose-300">{rowError[item.manifest.id]}</p>
                      )}
                    </div>
                    <div className="flex shrink-0 items-center gap-1.5">
                      <button
                        type="button"
                        disabled={isBusy}
                        onClick={() => void handleToggleEnabled(item.manifest.id, !item.enabled)}
                        className={`inline-flex items-center gap-1 whitespace-nowrap rounded-md border px-2.5 py-1 text-[11.5px] font-medium transition disabled:opacity-50 ${
                          item.enabled
                            ? "border-amber-500/30 bg-amber-500/10 text-amber-200 hover:bg-amber-500/20"
                            : "border-emerald-500/30 bg-emerald-500/10 text-emerald-200 hover:bg-emerald-500/20"
                        }`}
                      >
                        <Power className="h-3 w-3 shrink-0" />
                        {isBusy ? "Working…" : item.enabled ? "Disable" : "Enable"}
                      </button>
                      <button
                        type="button"
                        disabled={isBusy}
                        onClick={() => void handleUninstall(item.manifest.id)}
                        title={pendingUninstallId === item.manifest.id ? "Click again to confirm uninstall" : "Uninstall plugin"}
                        className={`inline-flex items-center justify-center gap-1 whitespace-nowrap rounded-md border px-2 py-1.5 text-[11.5px] font-medium transition disabled:opacity-50 ${pendingUninstallId === item.manifest.id ? "border-rose-400 bg-rose-500/30 text-rose-100" : "border-rose-500/30 bg-rose-500/10 text-rose-200 hover:bg-rose-500/20"}`}
                      >
                        <Trash2 className="h-3.5 w-3.5 shrink-0" />
                        {pendingUninstallId === item.manifest.id && <span>Confirm</span>}
                      </button>
                    </div>
                  </div>
                );
              })}
            </div>
          )}
          <PaginationBar
            page={safeInstalledPage}
            totalPages={installedTotalPages}
            totalItems={filteredInstalled.length}
            pageSize={PLUGINS_PER_PAGE}
            onPageChange={setInstalledPage}
          />
        </section>
        )}

        {pageTab === "available" && (
        <section className="w-full space-y-2.5">
          <div className="flex items-center justify-between">
            <div className="flex items-center gap-2">
              <Boxes className="h-4 w-4 text-indigo-400" />
              <h2 className="text-sm font-semibold text-[#ECEEF2]">Available in Registry</h2>
              <span className="rounded-full bg-[#262A32] px-2 py-0.5 font-mono text-[10.5px] text-[#9AA2B1]">
                {available.length}
              </span>
            </div>
          </div>

          {available.length === 0 ? (
            <div className="w-full rounded-lg border border-dashed border-[#2D313A] bg-[#141518] px-5 py-6 text-center text-xs text-[#9AA2B1]">
              No registry plugins found. Enter a registry URL above and click{" "}
              <strong className="text-[#ECEEF2]">Sync Registry</strong>, or clear your search filter.
            </div>
          ) : (
            <div className="w-full divide-y divide-[#2D313A]/70 rounded-lg border border-[#2D313A] bg-[#141518]">
              {pagedAvailable.map((entry) => {
                const id = entry.manifest.id;
                const installedInfo = installedById.get(id);
                const isInstalled = entry.installed || Boolean(installedInfo);
                const isEnabled = installedInfo ? installedInfo.enabled : entry.enabled;
                const isBusy = busyPluginId === id;
                const isWasm = entry.manifest.kind === "wasm_tool";
                const badge = kindBadge(entry.manifest.kind);

                return (
                  <div
                    key={id}
                    className="flex items-center justify-between gap-4 px-3.5 py-2.5 transition hover:bg-[#202329]"
                  >
                    <div className="min-w-0 flex-1">
                      <div className="flex flex-wrap items-center gap-2">
                        <span className="truncate text-[13px] font-medium text-[#ECEEF2]">
                          {entry.manifest.name}
                        </span>
                        <span className="font-mono text-[10.5px] text-[#9AA2B1]">
                          v{entry.manifest.version}
                        </span>
                        <span className={`inline-flex items-center gap-1 rounded border px-1.5 py-0.5 text-[10px] font-medium ${badge.className}`}>
                          {badge.label}
                        </span>
                        {entry.manifest.author && (
                          <span className="text-[11px] text-[#9AA2B1]">
                            by {entry.manifest.author}
                          </span>
                        )}
                        {isWasm && (
                          <span className="inline-flex items-center gap-1 rounded bg-amber-500/15 px-1.5 py-0.5 text-[10px] text-amber-200">
                            <AlertTriangle className="h-2.5 w-2.5" />
                            v1 unsupported
                          </span>
                        )}
                      </div>
                      <p className="mt-0.5 truncate text-[12px] text-[#9AA2B1]">
                        {entry.manifest.description}
                      </p>
                      {rowError[id] && (
                        <p role="alert" className="mt-1 truncate text-[11px] text-rose-300">{rowError[id]}</p>
                      )}
                      {isWasm && !isInstalled && (
                        <p className="mt-1 truncate text-[11px] text-amber-300">WASM tools are not supported in v1 — install will be rejected by the harness.</p>
                      )}
                    </div>

                    <div className="flex shrink-0 items-center gap-1.5">
                      {isInstalled ? (
                        <>
                          <button
                            type="button"
                            disabled={isBusy}
                            onClick={() => void handleToggleEnabled(id, !isEnabled)}
                            className={`inline-flex items-center gap-1 whitespace-nowrap rounded-md border px-2.5 py-1 text-[11.5px] font-medium transition disabled:opacity-50 ${
                              isEnabled
                                ? "border-amber-500/30 bg-amber-500/10 text-amber-200 hover:bg-amber-500/20"
                                : "border-emerald-500/30 bg-emerald-500/10 text-emerald-200 hover:bg-emerald-500/20"
                            }`}
                          >
                            <Power className="h-3 w-3 shrink-0" />
                            {isBusy ? "Working…" : isEnabled ? "Disable" : "Enable"}
                          </button>
                          <button
                            type="button"
                            disabled={isBusy}
                            onClick={() => void handleUninstall(id)}
                            title={pendingUninstallId === id ? "Click again to confirm uninstall" : "Uninstall plugin"}
                            className={`inline-flex items-center justify-center gap-1 whitespace-nowrap rounded-md border px-2 py-1.5 text-[11.5px] font-medium transition disabled:opacity-50 ${pendingUninstallId === id ? "border-rose-400 bg-rose-500/30 text-rose-100" : "border-rose-500/30 bg-rose-500/10 text-rose-200 hover:bg-rose-500/20"}`}
                          >
                            <Trash2 className="h-3.5 w-3.5 shrink-0" />
                            {pendingUninstallId === id && <span>Confirm</span>}
                          </button>
                        </>
                      ) : (
                        <button
                          type="button"
                          disabled={isBusy}
                          onClick={() => void handleInstall(id)}
                          title={isWasm ? "WASM tools are not supported in v1" : undefined}
                          className="inline-flex items-center gap-1.5 whitespace-nowrap rounded-md bg-indigo-500 px-3 py-1 text-[11.5px] font-semibold text-white transition hover:bg-indigo-400 disabled:opacity-50"
                        >
                          <Download className="h-3 w-3 shrink-0" />
                          {isBusy ? "Installing…" : isWasm ? "Install (unsupported)" : "Install"}
                        </button>
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
          )}
          <PaginationBar
            page={safeAvailablePage}
            totalPages={availableTotalPages}
            totalItems={available.length}
            pageSize={PLUGINS_PER_PAGE}
            onPageChange={setAvailablePage}
          />
        </section>
        )}
      </div>
    </div>
  );
}
