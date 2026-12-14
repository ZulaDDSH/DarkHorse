import { useState } from "react";
import { ExternalLink, Globe, RotateCcw, Save } from "lucide-react";

export const BROWSER_PREFS_STORAGE_KEY = "darkhorse.browser.prefs.v1";

export interface BrowserPrefs {
  homeUrl: string;
  idleSuspendMinutes: number;
  muteNewTabs: boolean;
  openExternalLinksEmbedded: boolean;
  maxOpenTabs: number;
}

export function createDefaultBrowserPrefs(): BrowserPrefs {
  return {
    homeUrl: "https://www.google.com",
    idleSuspendMinutes: 15,
    muteNewTabs: false,
    openExternalLinksEmbedded: false,
    maxOpenTabs: 8,
  };
}

export function loadBrowserPrefs(): BrowserPrefs {
  const defaults = createDefaultBrowserPrefs();
  if (typeof window === "undefined" || !window.localStorage) return defaults;
  try {
    const raw = window.localStorage.getItem(BROWSER_PREFS_STORAGE_KEY);
    if (!raw) return defaults;
    const parsed = JSON.parse(raw) as Partial<BrowserPrefs>;
    return {
      homeUrl:
        typeof parsed.homeUrl === "string" && parsed.homeUrl.trim().length > 0
          ? parsed.homeUrl.trim()
          : defaults.homeUrl,
      idleSuspendMinutes:
        typeof parsed.idleSuspendMinutes === "number" && Number.isFinite(parsed.idleSuspendMinutes)
          ? Math.max(0, Math.min(120, Math.round(parsed.idleSuspendMinutes)))
          : defaults.idleSuspendMinutes,
      muteNewTabs: parsed.muteNewTabs === true,
      openExternalLinksEmbedded: parsed.openExternalLinksEmbedded === true,
      maxOpenTabs:
        typeof parsed.maxOpenTabs === "number" && Number.isFinite(parsed.maxOpenTabs)
          ? Math.max(2, Math.min(16, Math.round(parsed.maxOpenTabs)))
          : defaults.maxOpenTabs,
    };
  } catch {
    return defaults;
  }
}

export function saveBrowserPrefs(prefs: BrowserPrefs): void {
  if (typeof window === "undefined" || !window.localStorage) return;
  try {
    window.localStorage.setItem(BROWSER_PREFS_STORAGE_KEY, JSON.stringify(prefs));
  } catch {
    void 0;
  }
}

interface BrowserSettingsPanelProps {
  onOpenBrowserView?: () => void;
  onNotify?: (message: string, isError?: boolean) => void;
}

export function BrowserSettingsPanel({
  onOpenBrowserView,
  onNotify,
}: BrowserSettingsPanelProps) {
  const [prefs, setPrefs] = useState<BrowserPrefs>(() => loadBrowserPrefs());

  const update = <K extends keyof BrowserPrefs>(key: K, value: BrowserPrefs[K]) => {
    setPrefs((prev) => {
      const next = { ...prev, [key]: value };
      saveBrowserPrefs(next);
      return next;
    });
  };

  const handleReset = () => {
    const defaults = createDefaultBrowserPrefs();
    setPrefs(defaults);
    saveBrowserPrefs(defaults);
    onNotify?.("Browser settings reset to defaults");
  };

  return (
    <div className="w-full space-y-5">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div>
          <h2 className="text-[15px] font-semibold text-[#ECEEF2]">Embedded Browser Settings</h2>
          <p className="mt-0.5 text-[12.5px] text-[#9AA2B1]">
            Configure how DarkHorse&apos;s built-in browser handles new tabs, idle memory suspension,
            audio muting, and external links.
          </p>
        </div>
        <div className="flex items-center gap-2">
          {onOpenBrowserView && (
            <button
              type="button"
              onClick={onOpenBrowserView}
              className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-500 px-3.5 py-1.5 text-[12px] font-semibold text-white transition hover:bg-indigo-400"
            >
              <ExternalLink className="h-3.5 w-3.5" />
              <span>Open Browser</span>
            </button>
          )}
          <button
            type="button"
            onClick={handleReset}
            className="inline-flex items-center gap-1.5 rounded-lg border border-[#2D313A] bg-[#191B1F] px-3 py-1.5 text-[12px] font-medium text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
          >
            <RotateCcw className="h-3.5 w-3.5" />
            <span>Reset</span>
          </button>
        </div>
      </div>

      <div className="divide-y divide-[#2D313A]/70 rounded-xl border border-[#2D313A] bg-[#191B1F]">
        <div className="flex flex-wrap items-center justify-between gap-4 px-5 py-4">
          <div className="min-w-0 flex-1">
            <h3 className="text-[13.5px] font-medium text-[#ECEEF2]">Default Home URL</h3>
            <p className="mt-0.5 text-[12px] text-[#9AA2B1]">
              Starting address opened when you create a new embedded browser tab.
            </p>
          </div>
          <div className="flex w-full items-center gap-2 sm:w-80">
            <Globe className="h-4 w-4 shrink-0 text-[#687080]" />
            <input
              type="text"
              value={prefs.homeUrl}
              onChange={(e) => update("homeUrl", e.target.value)}
              placeholder="https://www.google.com"
              className="min-w-0 flex-1 rounded-lg border border-[#2D313A] bg-[#141518] px-3 py-1.5 font-mono text-[12px] text-[#ECEEF2] outline-none focus:border-indigo-400"
            />
            <button
              type="button"
              onClick={() => {
                saveBrowserPrefs(prefs);
                onNotify?.("Browser home URL saved");
              }}
              className="inline-flex items-center gap-1 rounded-lg border border-[#2D313A] bg-[#141518] px-2.5 py-1.5 text-[12px] text-[#ECEEF2] hover:bg-[#262A32]"
            >
              <Save className="h-3.5 w-3.5" />
            </button>
          </div>
        </div>

        <div className="flex flex-wrap items-center justify-between gap-4 px-5 py-4">
          <div className="min-w-0 flex-1">
            <h3 className="text-[13.5px] font-medium text-[#ECEEF2]">Auto-Suspend Idle Tabs</h3>
            <p className="mt-0.5 text-[12px] text-[#9AA2B1]">
              Suspend background tabs after inactivity to keep memory usage low.
            </p>
          </div>
          <select
            value={prefs.idleSuspendMinutes}
            onChange={(e) => update("idleSuspendMinutes", Number(e.target.value))}
            className="rounded-lg border border-[#2D313A] bg-[#141518] px-3 py-1.5 text-[12.5px] text-[#ECEEF2] outline-none focus:border-indigo-400"
          >
            <option value={5}>After 5 minutes</option>
            <option value={15}>After 15 minutes (Recommended)</option>
            <option value={30}>After 30 minutes</option>
            <option value={60}>After 1 hour</option>
            <option value={0}>Never suspend</option>
          </select>
        </div>

        <div className="flex flex-wrap items-center justify-between gap-4 px-5 py-4">
          <div className="min-w-0 flex-1">
            <h3 className="text-[13.5px] font-medium text-[#ECEEF2]">Max Open Tabs</h3>
            <p className="mt-0.5 text-[12px] text-[#9AA2B1]">
              Maximum number of simultaneous embedded browser tabs (2–16).
            </p>
          </div>
          <input
            type="number"
            min={2}
            max={16}
            value={prefs.maxOpenTabs}
            onChange={(e) => update("maxOpenTabs", Number(e.target.value))}
            className="w-24 rounded-lg border border-[#2D313A] bg-[#141518] px-3 py-1.5 text-right font-mono text-[12.5px] text-[#ECEEF2] outline-none focus:border-indigo-400"
          />
        </div>

        <div className="flex items-center justify-between gap-4 px-5 py-4">
          <div className="min-w-0 flex-1">
            <h3 className="text-[13.5px] font-medium text-[#ECEEF2]">Mute New Tabs by Default</h3>
            <p className="mt-0.5 text-[12px] text-[#9AA2B1]">
              Start newly opened browser tabs muted so auto-playing video or audio never interrupts
              your focus.
            </p>
          </div>
          <button
            type="button"
            role="switch"
            aria-checked={prefs.muteNewTabs}
            onClick={() => update("muteNewTabs", !prefs.muteNewTabs)}
            className={`relative inline-flex h-6 w-11 shrink-0 items-center rounded-full transition ${
              prefs.muteNewTabs ? "bg-indigo-500" : "bg-[#2D313A]"
            }`}
          >
            <span
              className={`inline-block h-4 w-4 transform rounded-full bg-white transition ${
                prefs.muteNewTabs ? "translate-x-6" : "translate-x-1"
              }`}
            />
          </button>
        </div>

        <div className="flex items-center justify-between gap-4 px-5 py-4">
          <div className="min-w-0 flex-1">
            <h3 className="text-[13.5px] font-medium text-[#ECEEF2]">
              Open Links in Embedded Browser
            </h3>
            <p className="mt-0.5 text-[12px] text-[#9AA2B1]">
              Keep documentation and localhost links inside DarkHorse instead of switching out to
              your system browser.
            </p>
          </div>
          <button
            type="button"
            role="switch"
            aria-checked={prefs.openExternalLinksEmbedded}
            onClick={() => update("openExternalLinksEmbedded", !prefs.openExternalLinksEmbedded)}
            className={`relative inline-flex h-6 w-11 shrink-0 items-center rounded-full transition ${
              prefs.openExternalLinksEmbedded ? "bg-indigo-500" : "bg-[#2D313A]"
            }`}
          >
            <span
              className={`inline-block h-4 w-4 transform rounded-full bg-white transition ${
                prefs.openExternalLinksEmbedded ? "translate-x-6" : "translate-x-1"
              }`}
            />
          </button>
        </div>
      </div>
    </div>
  );
}
