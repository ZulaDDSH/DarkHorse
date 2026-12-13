import type { RefObject } from "react";
import { Globe, Plus } from "lucide-react";
import type { BrowserTab } from "../../lib/types";
import { MUTE_SHORTCUT_LABEL } from "./BrowserShared";

interface BrowserViewportProps {
  activeTab: BrowserTab | null;
  isTauri: boolean;
  reloadNonce: number;
  viewportRef: RefObject<HTMLDivElement>;
  onOpenTab: () => void;
}

export function BrowserViewport(props: BrowserViewportProps) {
  return (
    <div className="relative min-h-0 w-full flex-1 overflow-hidden">
      {!props.activeTab ? (
        <div className="flex h-full w-full flex-col items-center justify-center p-8 text-center">
          <Globe className="h-8 w-8 text-slate-600" />
          <p className="mt-3 text-sm font-medium text-slate-200">No Open Browser Tabs</p>
          <p className="mt-1 text-xs text-slate-400">
            Open a built-in browser tab with per-tab mute control ({MUTE_SHORTCUT_LABEL}).
          </p>
          <button
            type="button"
            onClick={props.onOpenTab}
            className="mt-4 inline-flex items-center gap-1.5 rounded-lg bg-indigo-500 px-3.5 py-2 text-xs font-semibold text-white hover:bg-indigo-400"
          >
            <Plus className="h-3.5 w-3.5" />
            New Tab
          </button>
        </div>
      ) : (
        <div className="flex h-full w-full flex-col">
          <div className="flex items-center justify-between border-b border-white/[0.05] bg-[#101218] px-4 py-1.5 text-[11px] text-slate-400">
            <span className="truncate font-mono">{props.activeTab.url}</span>
            <span className="shrink-0">
              {props.activeTab.is_muted
                ? `Native WebView audio muted · Press ${MUTE_SHORTCUT_LABEL} to unmute`
                : `Right-click any tab or press ${MUTE_SHORTCUT_LABEL} to mute`}
            </span>
          </div>
          {props.isTauri ? (
            <div
              ref={props.viewportRef}
              data-browser-viewport={props.activeTab.id}
              className="h-full w-full flex-1 bg-[#141720]"
            />
          ) : (
            <>
              <div
                ref={props.viewportRef}
                data-browser-viewport={props.activeTab.id}
                className="flex h-full w-full flex-1 flex-col"
              >
                <iframe
                  key={`${props.activeTab.id}-${props.reloadNonce}`}
                  src={props.activeTab.url}
                  title={props.activeTab.title}
                  sandbox="allow-scripts allow-same-origin allow-forms allow-popups"
                  className="h-full w-full flex-1 border-0 bg-white"
                />
              </div>
              <p className="border-t border-white/[0.05] bg-[#101218] px-4 py-1.5 text-[11px] text-slate-500">
                Browser preview only — launch darkhorse-desktop for the native WebView with
                per-tab mute ({MUTE_SHORTCUT_LABEL}).
              </p>
            </>
          )}
        </div>
      )}
    </div>
  );
}
