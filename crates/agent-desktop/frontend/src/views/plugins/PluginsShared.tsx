import {
  Cpu,
  FileCode2,
  Globe,
  HardDrive,
  KeyRound,
  Server,
  Shield,
  Terminal,
} from "lucide-react";
import type {
  InstalledPluginInfo,
  PluginCapabilities,
  PluginKind,
  PluginManifest,
  PluginRegistrySyncResult,
  RegistryPluginEntry,
} from "../../lib/types";

export type KindFilter = "all" | PluginKind;

export interface PluginsViewProps {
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

export const KIND_FILTERS: { id: KindFilter; label: string }[] = [
  { id: "all", label: "All" },
  { id: "skill_pack", label: "Skill Packs" },
  { id: "mcp_bundle", label: "MCP Bundles" },
  { id: "wasm_tool", label: "WASM" },
];

export function kindBadge(kind: PluginKind): {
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

export interface CapabilityBadgeItem {
  key: string;
  label: string;
  title: string;
  tone: string;
  icon: JSX.Element;
}

export function buildCapabilityBadges(caps: PluginCapabilities): CapabilityBadgeItem[] {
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

export function PluginMetadataBlock({ manifest }: { manifest: PluginManifest }) {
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
