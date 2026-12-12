import { useCallback, useEffect, useMemo, useState } from "react";
import {
  AlertTriangle,
  Boxes,
  CheckCircle2,
  Cpu,
  Download,
  FileCode2,
  Globe,
  HardDrive,
  KeyRound,
  Package,
  Power,
  RefreshCw,
  Search,
  Server,
  Shield,
  Terminal,
  Trash2,
} from "lucide-react";
import type {
  InstalledPluginInfo,
  PluginCapabilities,
  PluginKind,
  PluginManifest,
  PluginRegistrySyncResult,
  RegistryPluginEntry,
} from "../lib/types";

type KindFilter = "all" | PluginKind;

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
  icon: JSX.Element;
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

interface CapabilityBadgeItem {
  key: string;
  label: string;
  title: string;
  tone: string;
  icon: JSX.Element;
}

function buildCapabilityBadges(caps: PluginCapabilities): CapabilityBadgeItem[] {
  const items: CapabilityBadgeItem[] = [];
  if (caps.fs_read.length > 0) {
    items.push({
      key: "fs_read",
      label: `fs_read (${caps.fs_read.length})`,
      title: `Read paths: ${caps.fs_read.join(", ")}`,
      tone: "border-emerald-500/25 bg-emerald-500/10 text-emerald-300",
      icon: <HardDrive className="h-3 w-3" />,
    });
  }
  if (caps.fs_write.length > 0) {
    items.push({
      key: "fs_write",
      label: `fs_write (${caps.fs_write.length})`,
      title: `Write paths: ${caps.fs_write.join(", ")}`,
      tone: "border-amber-500/30 bg-amber-500/10 text-amber-300",
      icon: <HardDrive className="h-3 w-3" />,
    });
  }
  if (caps.network_hosts.length > 0) {
    items.push({
      key: "network_hosts",
      label: `network_hosts (${caps.network_hosts.length})`,
      title: `Allowed hosts: ${caps.network_hosts.join(", ")}`,
      tone: "border-sky-500/30 bg-sky-500/10 text-sky-300",
      icon: <Globe className="h-3 w-3" />,
    });
  }
  if (caps.shell) {
    items.push({
      key: "shell",
      label: "shell",
      title: "Requires shell execution capability",
      tone: "border-rose-500/30 bg-rose-500/10 text-rose-300",
      icon: <Terminal className="h-3 w-3" />,
    });
  }
  if (caps.env_vars.length > 0) {
    items.push({
      key: "env_vars",
      label: `env_vars (${caps.env_vars.length})`,
      title: `Environment variables: ${caps.env_vars.join(", ")}`,
      tone: "border-violet-500/30 bg-violet-500/10 text-violet-300",
      icon: <KeyRound className="h-3 w-3" />,
    });
  }
  return items;
}

function PluginMetadataBlock({ manifest }: { manifest: PluginManifest }) {
  const kind = kindBadge(manifest.kind);
  const capBadges = buildCapabilityBadges(manifest.capabilities);

  return (
    <div className="space-y-3">
      <div className="flex items-start justify-between gap-2">
        <div className="min-w-0">
          <div className="flex flex-wrap items-center gap-2">
            <h3 className="truncate text-sm font-semibold text-white">{manifest.name}</h3>
            <span className="rounded bg-white/[0.06] px-1.5 py-0.5 font-mono text-[10.5px] text-slate-300">
              v{manifest.version}
            </span>
          </div>
          <div className="mt-1 flex flex-wrap items-center gap-x-2 gap-y-0.5 text-[11px] text-slate-400">
            <span>by {manifest.author}</span>
            <span className="text-slate-600">·</span>
            <span>{manifest.license}</span>
            <span className="text-slate-600">·</span>
            <span className="font-mono text-slate-500">{manifest.id}</span>
          </div>
        </div>
        <span
          className={`inline-flex shrink-0 items-center gap-1 rounded-full border px-2 py-0.5 text-[10.5px] font-medium ${kind.className}`}
        >
          {kind.icon}
          <span>{kind.label}</span>
        </span>
      </div>

      <p className="text-xs leading-relaxed text-slate-300">{manifest.description}</p>

      {manifest.tags.length > 0 && (
        <div className="flex flex-wrap gap-1.5">
          {manifest.tags.map((tag) => (
            <span
              key={tag}
              className="rounded-md border border-white/[0.07] bg-[#0b0c10] px-1.5 py-0.5 text-[10.5px] text-slate-400"
            >
              #{tag}
            </span>
          ))}
        </div>
      )}

      <div className="space-y-1">
        <div className="flex items-center gap-1 text-[10px] font-medium uppercase tracking-wider text-slate-500">
          <Shield className="h-3 w-3" />
          <span>Capabilities</span>
        </div>
        {capBadges.length === 0 ? (
          <span className="inline-flex items-center rounded-md border border-white/[0.06] bg-white/[0.03] px-2 py-0.5 text-[10.5px] text-slate-500">
            No elevated capabilities
          </span>
        ) : (
          <div className="flex flex-wrap gap-1.5">
            {capBadges.map((badge) => (
              <span
                key={badge.key}
                title={badge.title}
                className={`inline-flex items-center gap-1 rounded-md border px-2 py-0.5 font-mono text-[10.5px] ${badge.tone}`}
              >
                {badge.icon}
                <span>{badge.label}</span>
              </span>
            ))}
          </div>
        )}
      </div>
    </div>
  );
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
        </section>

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
              {installed.length === 0
                ? "No plugins installed yet. Sync a registry and install a Skill Pack or MCP Bundle below."
                : "No installed plugins match the current search or kind filter."}
            </div>
          ) : (
            <div className="grid w-full grid-cols-1 gap-4 md:grid-cols-2 xl:grid-cols-3">
              {filteredInstalled.map((item) => {
                const isBusy = busyPluginId === item.manifest.id;
                return (
                  <article
                    key={item.manifest.id}
                    className="flex flex-col justify-between rounded-xl border border-white/[0.08] bg-[#141720] p-4 transition hover:border-white/[0.14]"
                  >
                    <PluginMetadataBlock manifest={item.manifest} />

                    <div className="mt-4 space-y-2.5 border-t border-white/[0.06] pt-3">
                      <div className="flex items-center justify-between text-[11px]">
                        <span
                          className={`inline-flex items-center gap-1 font-medium ${
                            item.enabled ? "text-emerald-300" : "text-slate-500"
                          }`}
                        >
                          <span
                            className={`h-1.5 w-1.5 rounded-full ${
                              item.enabled ? "bg-emerald-400" : "bg-slate-600"
                            }`}
                          />
                          {item.enabled ? "Enabled" : "Disabled"}
                        </span>
                        <span
                          className="max-w-[65%] truncate font-mono text-[10px] text-slate-500"
                          title={item.install_dir}
                        >
                          {item.install_dir}
                        </span>
                      </div>

                      <div className="flex items-center gap-2">
                        <button
                          type="button"
                          disabled={isBusy}
                          onClick={() => void handleToggleEnabled(item.manifest.id, !item.enabled)}
                          className={`inline-flex flex-1 items-center justify-center gap-1.5 rounded-lg border px-3 py-1.5 text-xs font-medium transition disabled:opacity-50 ${
                            item.enabled
                              ? "border-amber-500/30 bg-amber-500/10 text-amber-200 hover:bg-amber-500/20"
                              : "border-emerald-500/30 bg-emerald-500/10 text-emerald-200 hover:bg-emerald-500/20"
                          }`}
                        >
                          <Power className="h-3.5 w-3.5" />
                          <span>{item.enabled ? "Disable" : "Enable"}</span>
                        </button>

                        <button
                          type="button"
                          disabled={isBusy}
                          onClick={() => void handleUninstall(item.manifest.id)}
                          className="inline-flex items-center justify-center gap-1.5 rounded-lg border border-rose-500/30 bg-rose-500/10 px-3 py-1.5 text-xs font-medium text-rose-200 transition hover:bg-rose-500/20 disabled:opacity-50"
                        >
                          <Trash2 className="h-3.5 w-3.5" />
                          <span>Uninstall</span>
                        </button>
                      </div>
                    </div>
                  </article>
                );
              })}
            </div>
          )}
        </section>

        <section className="w-full space-y-3">
          <div className="flex items-center justify-between">
            <div className="flex items-center gap-2">
              <Boxes className="h-4 w-4 text-indigo-400" />
              <h2 className="text-sm font-semibold text-white">Available in Registry</h2>
              <span className="rounded-full bg-white/[0.07] px-2 py-0.5 font-mono text-[10.5px] text-slate-300">
                {available.length}
              </span>
            </div>
          </div>

          {available.length === 0 ? (
            <div className="w-full rounded-xl border border-dashed border-white/[0.08] bg-[#11131a] px-5 py-8 text-center text-xs text-slate-400">
              No registry plugins found. Enter a registry URL above and click{" "}
              <strong className="text-slate-200">Sync Registry</strong>, or clear your search filter.
            </div>
          ) : (
            <div className="grid w-full grid-cols-1 gap-4 md:grid-cols-2 xl:grid-cols-3">
              {available.map((entry) => {
                const id = entry.manifest.id;
                const installedInfo = installedById.get(id);
                const isInstalled = entry.installed || Boolean(installedInfo);
                const isEnabled = installedInfo ? installedInfo.enabled : entry.enabled;
                const isBusy = busyPluginId === id;
                const isWasm = entry.manifest.kind === "wasm_tool";

                return (
                  <article
                    key={id}
                    className="flex flex-col justify-between rounded-xl border border-white/[0.08] bg-[#141720] p-4 transition hover:border-white/[0.14]"
                  >
                    <PluginMetadataBlock manifest={entry.manifest} />

                    <div className="mt-4 space-y-2.5 border-t border-white/[0.06] pt-3">
                      {isWasm && (
                        <div className="flex items-center gap-1.5 rounded-lg border border-amber-500/25 bg-amber-500/10 px-2.5 py-1.5 text-[11px] text-amber-200">
                          <AlertTriangle className="h-3.5 w-3.5 shrink-0" />
                          <span>WASM tool runtime is not yet supported in v1.</span>
                        </div>
                      )}

                      {isInstalled ? (
                        <div className="flex items-center gap-2">
                          <button
                            type="button"
                            disabled={isBusy}
                            onClick={() => void handleToggleEnabled(id, !isEnabled)}
                            className={`inline-flex flex-1 items-center justify-center gap-1.5 rounded-lg border px-3 py-1.5 text-xs font-medium transition disabled:opacity-50 ${
                              isEnabled
                                ? "border-amber-500/30 bg-amber-500/10 text-amber-200 hover:bg-amber-500/20"
                                : "border-emerald-500/30 bg-emerald-500/10 text-emerald-200 hover:bg-emerald-500/20"
                            }`}
                          >
                            <Power className="h-3.5 w-3.5" />
                            <span>{isEnabled ? "Disable" : "Enable"}</span>
                          </button>

                          <button
                            type="button"
                            disabled={isBusy}
                            onClick={() => void handleUninstall(id)}
                            className="inline-flex items-center justify-center gap-1.5 rounded-lg border border-rose-500/30 bg-rose-500/10 px-3 py-1.5 text-xs font-medium text-rose-200 transition hover:bg-rose-500/20 disabled:opacity-50"
                          >
                            <Trash2 className="h-3.5 w-3.5" />
                            <span>Uninstall</span>
                          </button>
                        </div>
                      ) : (
                        <button
                          type="button"
                          disabled={isBusy}
                          onClick={() => void handleInstall(id)}
                          className="inline-flex w-full items-center justify-center gap-1.5 rounded-lg bg-indigo-500 px-3 py-1.5 text-xs font-semibold text-white transition hover:bg-indigo-400 disabled:opacity-50"
                        >
                          <Download className="h-3.5 w-3.5" />
                          <span>{isBusy ? "Installing..." : "Install Plugin"}</span>
                        </button>
                      )}
                    </div>
                  </article>
                );
              })}
            </div>
          )}
        </section>
      </div>
    </div>
  );
}
