import { RefreshCw, Volume2, VolumeX, X } from "lucide-react";
import type { BrowserTab } from "../../lib/types";
import type { ContextMenuState } from "./BrowserShared";

interface BrowserContextMenuProps {
  contextMenu: ContextMenuState | null;
  contextTab: BrowserTab | null;
  onClose: () => void;
  onToggleMute: (tabId: string) => void;
  onReloadTab: (tabId: string) => void;
  onCloseTab: (tabId: string) => void;
}

export function BrowserContextMenu(props: BrowserContextMenuProps) {
  if (!props.contextMenu || !props.contextTab) return null;
  const tab = props.contextTab;
  return (
    <div
      style={{ left: props.contextMenu.x, top: props.contextMenu.y }}
      className="fixed z-50 w-44 overflow-hidden rounded-lg border border-white/[0.12] bg-[#141720] py-1 text-xs shadow-2xl"
      onClick={(e) => e.stopPropagation()}
    >
      <button
        type="button"
        onClick={() => {
          props.onClose();
          props.onToggleMute(tab.id);
        }}
        className="flex w-full items-center gap-2 px-3 py-2 text-left text-slate-200 transition hover:bg-[#1b1f2b]"
      >
        {tab.is_muted ? (
          <>
            <Volume2 className="h-3.5 w-3.5 text-sky-400" />
            <span>Unmute Tab</span>
          </>
        ) : (
          <>
            <VolumeX className="h-3.5 w-3.5 text-amber-400" />
            <span>Mute Tab</span>
          </>
        )}
      </button>
      <button
        type="button"
        onClick={() => {
          props.onClose();
          props.onReloadTab(tab.id);
        }}
        className="flex w-full items-center gap-2 px-3 py-2 text-left text-slate-200 transition hover:bg-[#1b1f2b]"
      >
        <RefreshCw className="h-3.5 w-3.5 text-slate-400" />
        <span>Reload Tab</span>
      </button>
      <div className="my-1 border-t border-white/[0.06]" />
      <button
        type="button"
        onClick={() => {
          props.onClose();
          props.onCloseTab(tab.id);
        }}
        className="flex w-full items-center gap-2 px-3 py-2 text-left text-rose-300 transition hover:bg-rose-500/15"
      >
        <X className="h-3.5 w-3.5" />
        <span>Close Tab</span>
      </button>
    </div>
  );
}
