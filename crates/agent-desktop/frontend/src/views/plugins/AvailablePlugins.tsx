import { AlertTriangle, Boxes, Download, Power, Trash2 } from "lucide-react";
import type { InstalledPluginInfo, RegistryPluginEntry } from "../../lib/types";
import { PluginMetadataBlock } from "./PluginsShared";

interface AvailablePluginsProps {
  available: RegistryPluginEntry[];
  installedById: Map<string, InstalledPluginInfo>;
  busyPluginId: string | null;
  onInstall: (pluginId: string) => void;
  onToggleEnabled: (pluginId: string, nextEnabled: boolean) => void;
  onUninstall: (pluginId: string) => void;
}

export function AvailablePlugins(props: AvailablePluginsProps) {
  return (
    <section className="w-full space-y-3">
      <div className="flex items-center justify-between">
        <div className="flex items-center gap-2">
          <Boxes className="h-4 w-4 text-indigo-400" />
          <h2 className="text-sm font-semibold text-white">Available in Registry</h2>
          <span className="rounded-full bg-white/[0.07] px-2 py-0.5 font-mono text-[10.5px] text-slate-300">
            {props.available.length}
          </span>
        </div>
      </div>

      {props.available.length === 0 ? (
        <div className="w-full rounded-xl border border-dashed border-white/[0.08] bg-[#11131a] px-5 py-8 text-center text-xs text-slate-400">
          No registry plugins found. Enter a registry URL above and click{" "}
          <strong className="text-slate-200">Sync Registry</strong>, or clear your search filter.
        </div>
      ) : (
        <div className="grid w-full grid-cols-1 gap-4 md:grid-cols-2 xl:grid-cols-3">
          {props.available.map((entry) => {
            const id = entry.manifest.id;
            const installedInfo = props.installedById.get(id);
            const isInstalled = entry.installed || Boolean(installedInfo);
            const isEnabled = installedInfo ? installedInfo.enabled : entry.enabled;
            const isBusy = props.busyPluginId === id;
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
                        onClick={() => props.onToggleEnabled(id, !isEnabled)}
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
                        onClick={() => props.onUninstall(id)}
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
                      onClick={() => props.onInstall(id)}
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
  );
}
