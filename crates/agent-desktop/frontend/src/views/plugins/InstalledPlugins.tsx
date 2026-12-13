import { Package, Power, Trash2 } from "lucide-react";
import type { InstalledPluginInfo } from "../../lib/types";
import { PluginMetadataBlock } from "./PluginsShared";

interface InstalledPluginsProps {
  installed: InstalledPluginInfo[];
  filteredInstalled: InstalledPluginInfo[];
  busyPluginId: string | null;
  onToggleEnabled: (pluginId: string, nextEnabled: boolean) => void;
  onUninstall: (pluginId: string) => void;
}

export function InstalledPlugins(props: InstalledPluginsProps) {
  return (
    <section className="w-full space-y-3">
      <div className="flex items-center justify-between">
        <div className="flex items-center gap-2">
          <Package className="h-4 w-4 text-emerald-400" />
          <h2 className="text-sm font-semibold text-white">Installed Plugins</h2>
          <span className="rounded-full bg-white/[0.07] px-2 py-0.5 font-mono text-[10.5px] text-slate-300">
            {props.filteredInstalled.length}
          </span>
        </div>
      </div>

      {props.filteredInstalled.length === 0 ? (
        <div className="w-full rounded-xl border border-dashed border-white/[0.08] bg-[#11131a] px-5 py-8 text-center text-xs text-slate-400">
          {props.installed.length === 0
            ? "No plugins installed yet. Sync a registry and install a Skill Pack or MCP Bundle below."
            : "No installed plugins match the current search or kind filter."}
        </div>
      ) : (
        <div className="grid w-full grid-cols-1 gap-4 md:grid-cols-2 xl:grid-cols-3">
          {props.filteredInstalled.map((item) => {
            const isBusy = props.busyPluginId === item.manifest.id;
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
                      onClick={() => props.onToggleEnabled(item.manifest.id, !item.enabled)}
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
                      onClick={() => props.onUninstall(item.manifest.id)}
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
  );
}
