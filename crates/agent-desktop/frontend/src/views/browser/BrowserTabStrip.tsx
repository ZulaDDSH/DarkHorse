import { Globe, Plus, Volume2, VolumeX, X } from "lucide-react";
import type { BrowserTab } from "../../lib/types";
import { MUTE_SHORTCUT_LABEL, hostnameLabel, type ContextMenuState } from "./BrowserShared";

interface BrowserTabStripProps {
  tabs: BrowserTab[];
  activeTabId: string | null;
  onFocusTab: (tabId: string) => void;
  onCloseTab: (tabId: string) => void;
  onToggleMute: (tabId: string) => void;
  onOpenTab: () => void;
  onContextMenu: (state: ContextMenuState) => void;
}

export function BrowserTabStrip(props: BrowserTabStripProps) {
  const activeTab = props.tabs.find((t) => t.id === props.activeTabId) ?? props.tabs[0] ?? null;
  return (
    <div className="flex w-full items-center gap-1 overflow-x-auto border-b border-white/[0.07] bg-[#0e1016] px-3 pt-2">
      {props.tabs.map((tab) => {
        const isActive = activeTab?.id === tab.id;
        return (
          <div
            key={tab.id}
            role="tab"
            aria-selected={isActive}
            onClick={() => props.onFocusTab(tab.id)}
            onContextMenu={(e) => {
              e.preventDefault();
              e.stopPropagation();
              props.onContextMenu({ tabId: tab.id, x: e.clientX, y: e.clientY });
            }}
            className={`group flex max-w-[260px] min-w-[155px] cursor-pointer items-center justify-between gap-2 rounded-t-lg border border-b-0 px-3 py-2 text-xs transition ${
              isActive
                ? "border-white/[0.1] bg-[#141720] text-white"
                : "border-transparent bg-transparent text-slate-400 hover:bg-[#141720]/60 hover:text-slate-200"
            }`}
          >
            <div className="flex min-w-0 items-center gap-2">
              <Globe className="h-3.5 w-3.5 shrink-0 text-sky-400" />
              <span className="truncate font-medium">{tab.title || hostnameLabel(tab.url)}</span>
            </div>

            <div className="flex shrink-0 items-center gap-1">
              <button
                type="button"
                aria-label={tab.is_muted ? "Unmute tab" : "Mute tab"}
                aria-pressed={tab.is_muted}
                onClick={(e) => {
                  e.stopPropagation();
                  props.onToggleMute(tab.id);
                }}
                title={
                  tab.is_muted
                    ? `Unmute Tab (${MUTE_SHORTCUT_LABEL})`
                    : `Mute Tab (${MUTE_SHORTCUT_LABEL})`
                }
                className={`rounded p-0.5 transition ${
                  tab.is_muted
                    ? "bg-amber-500/20 text-amber-300 hover:bg-amber-500/30"
                    : tab.is_playing_audio
                      ? "bg-sky-500/15 text-sky-300 hover:bg-sky-500/25"
                      : "text-slate-400 hover:bg-white/[0.1] hover:text-white"
                }`}
              >
                {tab.is_muted ? (
                  <VolumeX className="h-3.5 w-3.5" />
                ) : (
                  <Volume2 className="h-3.5 w-3.5" />
                )}
              </button>

              <button
                type="button"
                onClick={(e) => {
                  e.stopPropagation();
                  props.onCloseTab(tab.id);
                }}
                title="Close tab"
                className="rounded p-0.5 text-slate-500 opacity-70 transition hover:bg-white/[0.1] hover:text-white group-hover:opacity-100"
              >
                <X className="h-3 w-3" />
              </button>
            </div>
          </div>
        );
      })}

      <button
        type="button"
        onClick={props.onOpenTab}
        title="Open new browser tab"
        className="mb-1 inline-flex items-center gap-1 rounded-lg p-1.5 text-xs text-slate-400 transition hover:bg-[#1b1f2b] hover:text-white"
      >
        <Plus className="h-3.5 w-3.5" />
      </button>
    </div>
  );
}
