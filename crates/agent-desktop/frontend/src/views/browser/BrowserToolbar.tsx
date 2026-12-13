import { ExternalLink, RefreshCw, Volume2, VolumeX } from "lucide-react";
import { openExternalUrl } from "../../lib/tauri";
import type { BrowserTab } from "../../lib/types";
import { MUTE_SHORTCUT_LABEL } from "./BrowserShared";

interface BrowserToolbarProps {
  activeTab: BrowserTab | null;
  urlInput: string;
  onUrlInputChange: (value: string) => void;
  reloading: boolean;
  onReload: () => void;
  onNavigate: () => void;
  onToggleMute: (tabId: string) => void;
}

export function BrowserToolbar(props: BrowserToolbarProps) {
  return (
    <div className="flex w-full items-center gap-2 border-b border-white/[0.07] bg-[#141720] px-4 py-2">
      <button
        type="button"
        onClick={props.onReload}
        disabled={!props.activeTab || props.reloading}
        title="Reload tab"
        className="rounded-lg p-1.5 text-slate-400 transition hover:bg-[#1b1f2b] hover:text-white disabled:opacity-40"
      >
        <RefreshCw className={`h-3.5 w-3.5 ${props.reloading ? "animate-spin" : ""}`} />
      </button>

      <form
        className="flex min-w-0 flex-1 items-center gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          props.onNavigate();
        }}
      >
        <input
          type="text"
          value={props.urlInput}
          onChange={(e) => props.onUrlInputChange(e.target.value)}
          placeholder="https://..."
          className="w-full rounded-lg border border-white/[0.1] bg-[#0b0c10] px-3 py-1.5 font-mono text-xs text-slate-100 outline-none focus:border-indigo-500"
        />
        <button
          type="submit"
          className="shrink-0 rounded-lg bg-indigo-500 px-3 py-1.5 text-xs font-semibold text-white transition hover:bg-indigo-400"
        >
          Go
        </button>
      </form>

      {props.activeTab && (
        <>
          <button
            type="button"
            onClick={() => props.onToggleMute(props.activeTab?.id as string)}
            title={
              props.activeTab.is_muted
                ? `Unmute active tab (${MUTE_SHORTCUT_LABEL})`
                : `Mute active tab (${MUTE_SHORTCUT_LABEL})`
            }
            className={`inline-flex shrink-0 items-center gap-1.5 rounded-lg border px-2.5 py-1.5 text-xs font-medium transition ${
              props.activeTab.is_muted
                ? "border-amber-500/40 bg-amber-500/15 text-amber-200 hover:bg-amber-500/25"
                : "border-white/[0.1] bg-[#1b1f2b] text-slate-200 hover:text-white"
            }`}
          >
            {props.activeTab.is_muted ? (
              <>
                <VolumeX className="h-3.5 w-3.5" />
                <span>Muted</span>
              </>
            ) : (
              <>
                <Volume2 className="h-3.5 w-3.5" />
                <span>Audio On</span>
              </>
            )}
          </button>

          <button
            type="button"
            onClick={() => void openExternalUrl(props.activeTab?.url as string)}
            title="Open in system browser"
            className="rounded-lg border border-white/[0.1] bg-[#1b1f2b] p-1.5 text-slate-300 transition hover:text-white"
          >
            <ExternalLink className="h-3.5 w-3.5" />
          </button>
        </>
      )}
    </div>
  );
}
