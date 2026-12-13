import { useCallback, useEffect, useMemo, useState } from "react";
import {
  Boxes,
  CheckCircle2,
  Globe,
  RefreshCw,
  Search,
} from "lucide-react";
import type {
  InstalledPluginInfo,
  PluginRegistrySyncResult,
  RegistryPluginEntry,
} from "../../lib/types";
import { AvailablePlugins } from "./AvailablePlugins";
import { InstalledPlugins } from "./InstalledPlugins";
import { KIND_FILTERS, type KindFilter, type PluginsViewProps } from "./PluginsShared";

export type { PluginsViewProps } from "./PluginsShared";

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
  const [searchQuery, setSearchQuery] = useState("");
  const [kindFilter, setKindFilter] = useState<KindFilter>("all");

  const [available, setAvailable] = useState<RegistryPluginEntry[]>([]);
  const [installed, setInstalled] = useState<InstalledPluginInfo[]>([]);
  const [lastSync, setLastSync] = useState<PluginRegistrySyncResult | null>(null);

  const [loading, setLoading] = useState(false);
  const [syncing, setSyncing] = useState(false);
  const [busyPluginId, setBusyPluginId] = useState<string | null>(null);

  const refreshPlugins = useCallback(
    async (kind: KindFilter, query: string) => {
      setLoading(true);
      try {
        const [availRes, instRes] = await Promise.all([
          onListAvailable(kind === "all" ? null : kind, query.trim() || null),
          onListInstalled(),
        ]);
        if (availRes !== null) {
          setAvailable(availRes);
        }
        if (instRes !== null) {
          setInstalled(instRes);
        }
      } finally {
        setLoading(false);
      }
    },
    [onListAvailable, onListInstalled],
  );

  useEffect(() => {
    if (!harnessConnected) {
      return;
    }
    void refreshPlugins(kindFilter, searchQuery);
  }, [harnessConnected, kindFilter, searchQuery, refreshPlugins]);

  const handleSync = async () => {
    setSyncing(true);
    try {
      const res = await onSyncRegistry(registryUrl.trim() || null);
      if (res) {
        setLastSync(res);
        await refreshPlugins(kindFilter, searchQuery);
      }
    } finally {
      setSyncing(false);
    }
  };

  const handleInstall = async (pluginId: string) => {
    setBusyPluginId(pluginId);
    try {
      const res = await onInstallPlugin(pluginId);
      if (res) {
        await refreshPlugins(kindFilter, searchQuery);
      }
    } finally {
      setBusyPluginId(null);
    }
  };

  const handleUninstall = async (pluginId: string) => {
    setBusyPluginId(pluginId);
    try {
      const removed = await onUninstallPlugin(pluginId);
      if (removed) {
        await refreshPlugins(kindFilter, searchQuery);
      }
    } finally {
      setBusyPluginId(null);
    }
  };

  const handleToggleEnabled = async (pluginId: string, nextEnabled: boolean) => {
    setBusyPluginId(pluginId);
    try {
      const res = await onSetPluginEnabled(pluginId, nextEnabled);
      if (res) {
        await refreshPlugins(kindFilter, searchQuery);
      }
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

          <button
            type="button"
            disabled={loading}
            onClick={() => void refreshPlugins(kindFilter, searchQuery)}
            className="inline-flex items-center gap-1.5 rounded-lg border border-white/[0.1] bg-[#141720] px-3 py-1.5 text-xs font-medium text-slate-200 transition hover:bg-[#1b1f2b] disabled:opacity-50"
          >
            <RefreshCw className={`h-3.5 w-3.5 ${loading ? "animate-spin" : ""}`} />
            <span>Refresh</span>
          </button>
        </div>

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
                placeholder="Registry Git URL or local path (leave blank for default registry)"
                aria-label="Registry URL"
                className="w-full bg-transparent font-mono text-xs text-white outline-none placeholder:text-slate-500"
              />
            </div>

            <button
              type="button"
              disabled={syncing}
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

        <section className="flex w-full flex-col gap-3 md:flex-row md:items-center md:justify-between">
          <div className="flex min-w-0 flex-1 items-center gap-2 rounded-lg border border-white/[0.08] bg-[#141720] px-3 py-2">
            <Search className="h-4 w-4 shrink-0 text-slate-400" />
            <input
              type="text"
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
              placeholder="Search plugins by name, id, author, description, or tag..."
              aria-label="Search plugins"
              className="w-full bg-transparent text-xs text-white outline-none placeholder:text-slate-500"
            />
          </div>

          <div
            className="flex flex-wrap items-center gap-1.5"
            role="group"
            aria-label="Plugin kind filter"
          >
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
        </section>

        <InstalledPlugins
          installed={installed}
          filteredInstalled={filteredInstalled}
          busyPluginId={busyPluginId}
          onToggleEnabled={(id, enabled) => void handleToggleEnabled(id, enabled)}
          onUninstall={(id) => void handleUninstall(id)}
        />
        <AvailablePlugins
          available={available}
          installedById={installedById}
          busyPluginId={busyPluginId}
          onInstall={(id) => void handleInstall(id)}
          onToggleEnabled={(id, enabled) => void handleToggleEnabled(id, enabled)}
          onUninstall={(id) => void handleUninstall(id)}
        />
      </div>
    </div>
  );
}
