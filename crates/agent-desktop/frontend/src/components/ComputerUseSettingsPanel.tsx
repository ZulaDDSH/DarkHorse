import { useCallback, useEffect, useState } from "react";
import {
  AppWindow,
  Camera,
  Check,
  Loader2,
  Monitor,
  MousePointerClick,
  RefreshCw,
  ShieldAlert,
} from "lucide-react";
import {
  computerUseFocusWindow,
  computerUseListWindows,
  computerUseScreenshot,
  computerUseSetSettings,
  computerUseStatus,
  type ComputerScreenshotResult,
  type ComputerUseSettings,
  type ComputerUseStatus,
  type OsWindowInfo,
} from "../lib/tauri";

interface ComputerUseSettingsPanelProps {
  onNotify?: (message: string, isError?: boolean) => void;
}

export function ComputerUseSettingsPanel({ onNotify }: ComputerUseSettingsPanelProps) {
  const [status, setStatus] = useState<ComputerUseStatus | null>(null);
  const [saving, setSaving] = useState(false);
  const [windows, setWindows] = useState<OsWindowInfo[]>([]);
  const [scanningWindows, setScanningWindows] = useState(false);
  const [focusingPid, setFocusingPid] = useState<number | null>(null);
  const [capturing, setCapturing] = useState(false);
  const [screenshot, setScreenshot] = useState<ComputerScreenshotResult | null>(null);

  const loadStatus = useCallback(async () => {
    try {
      const s = await computerUseStatus();
      setStatus(s);
    } catch (err) {
      onNotify?.(err instanceof Error ? err.message : String(err), true);
    }
  }, [onNotify]);

  useEffect(() => {
    void loadStatus();
  }, [loadStatus]);

  const settings = status?.settings ?? {
    enabled: false,
    allow_input: false,
    require_confirmation: true,
    screenshot_retention: 10,
  };

  const updateSettings = async (patch: Partial<ComputerUseSettings>) => {
    setSaving(true);
    try {
      const next = await computerUseSetSettings({ ...settings, ...patch });
      setStatus((prev) => (prev ? { ...prev, settings: next } : prev));
      onNotify?.("Computer Use settings saved");
    } catch (err) {
      onNotify?.(err instanceof Error ? err.message : String(err), true);
    } finally {
      setSaving(false);
    }
  };

  const handleScanWindows = async () => {
    setScanningWindows(true);
    try {
      const list = await computerUseListWindows();
      setWindows(list);
      onNotify?.(`Found ${list.length} visible window${list.length === 1 ? "" : "s"}`);
    } catch (err) {
      onNotify?.(err instanceof Error ? err.message : String(err), true);
    } finally {
      setScanningWindows(false);
    }
  };

  const handleFocus = async (pid: number) => {
    setFocusingPid(pid);
    try {
      const msg = await computerUseFocusWindow(pid);
      onNotify?.(msg);
    } catch (err) {
      onNotify?.(err instanceof Error ? err.message : String(err), true);
    } finally {
      setFocusingPid(null);
    }
  };

  const handleScreenshot = async () => {
    setCapturing(true);
    try {
      const res = await computerUseScreenshot();
      setScreenshot(res);
      onNotify?.(`Captured ${res.width}x${res.height} screen snapshot`);
    } catch (err) {
      onNotify?.(err instanceof Error ? err.message : String(err), true);
    } finally {
      setCapturing(false);
    }
  };

  return (
    <div className="w-full space-y-5">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div>
          <div className="flex items-center gap-2">
            <h2 className="text-[15px] font-semibold text-[#ECEEF2]">
              Built-in Computer Use (OS &amp; Window Control)
            </h2>
            <span
              className={`rounded-full px-2.5 py-0.5 text-[11px] font-medium ${
                settings.enabled
                  ? "bg-emerald-500/15 text-emerald-300"
                  : "bg-[#262A32] text-[#9AA2B1]"
              }`}
            >
              {settings.enabled ? "Enabled" : "Off by default"}
            </span>
          </div>
          <p className="mt-0.5 text-[12.5px] text-[#9AA2B1]">
            Inspect visible desktop windows, focus native apps, capture screen snapshots, and
            optionally send mouse/keyboard input — shipped natively inside DarkHorse with zero
            external setup.
          </p>
        </div>
      </div>

      <div className="divide-y divide-[#2D313A]/70 rounded-xl border border-[#2D313A] bg-[#191B1F]">
        <div className="flex items-center justify-between gap-4 px-5 py-4">
          <div className="min-w-0 flex-1">
            <h3 className="text-[13.5px] font-medium text-[#ECEEF2]">
              Enable Computer Use (Window &amp; Screen Inspection)
            </h3>
            <p className="mt-0.5 text-[12px] text-[#9AA2B1]">
              Allows listing visible windows, focusing native app windows, and taking local screen
              captures.
            </p>
          </div>
          <button
            type="button"
            role="switch"
            disabled={saving}
            aria-checked={settings.enabled}
            onClick={() => void updateSettings({ enabled: !settings.enabled })}
            className={`relative inline-flex h-6 w-11 shrink-0 items-center rounded-full transition ${
              settings.enabled ? "bg-indigo-500" : "bg-[#2D313A]"
            }`}
          >
            <span
              className={`inline-block h-4 w-4 transform rounded-full bg-white transition ${
                settings.enabled ? "translate-x-6" : "translate-x-1"
              }`}
            />
          </button>
        </div>

        <div className="flex items-center justify-between gap-4 px-5 py-4">
          <div className="min-w-0 flex-1">
            <div className="flex items-center gap-2">
              <h3 className="text-[13.5px] font-medium text-[#ECEEF2]">
                Allow Mouse &amp; Keyboard Input
              </h3>
              <span className="inline-flex items-center gap-1 rounded bg-amber-500/15 px-1.5 py-0.5 text-[10.5px] font-medium text-amber-300">
                <ShieldAlert className="h-3 w-3" />
                High privilege
              </span>
            </div>
            <p className="mt-0.5 text-[12px] text-[#9AA2B1]">
              Lets Computer Use click coordinates, scroll, type text, and send hotkeys into visible
              windows. Automatically turns off when Computer Use is disabled.
            </p>
          </div>
          <button
            type="button"
            role="switch"
            disabled={saving || !settings.enabled}
            aria-checked={settings.allow_input}
            onClick={() => void updateSettings({ allow_input: !settings.allow_input })}
            className={`relative inline-flex h-6 w-11 shrink-0 items-center rounded-full transition disabled:opacity-40 ${
              settings.allow_input ? "bg-amber-500" : "bg-[#2D313A]"
            }`}
          >
            <span
              className={`inline-block h-4 w-4 transform rounded-full bg-white transition ${
                settings.allow_input ? "translate-x-6" : "translate-x-1"
              }`}
            />
          </button>
        </div>

        <div className="flex items-center justify-between gap-4 px-5 py-4">
          <div className="min-w-0 flex-1">
            <h3 className="text-[13.5px] font-medium text-[#ECEEF2]">
              Require Confirmation Before Input Actions
            </h3>
            <p className="mt-0.5 text-[12px] text-[#9AA2B1]">
              Keep human-in-the-loop approval required before agents click or type in external apps.
            </p>
          </div>
          <button
            type="button"
            role="switch"
            disabled={saving}
            aria-checked={settings.require_confirmation}
            onClick={() =>
              void updateSettings({ require_confirmation: !settings.require_confirmation })
            }
            className={`relative inline-flex h-6 w-11 shrink-0 items-center rounded-full transition ${
              settings.require_confirmation ? "bg-emerald-500" : "bg-[#2D313A]"
            }`}
          >
            <span
              className={`inline-block h-4 w-4 transform rounded-full bg-white transition ${
                settings.require_confirmation ? "translate-x-6" : "translate-x-1"
              }`}
            />
          </button>
        </div>
      </div>

      <div className="grid w-full grid-cols-1 gap-4 xl:grid-cols-2">
        <div className="flex flex-col rounded-xl border border-[#2D313A] bg-[#191B1F]">
          <div className="flex items-center justify-between border-b border-[#2D313A] px-4 py-3">
            <div className="flex items-center gap-2 text-[13px] font-semibold text-[#ECEEF2]">
              <AppWindow className="h-4 w-4 text-sky-400" />
              <span>Visible Desktop Windows</span>
            </div>
            <button
              type="button"
              disabled={!settings.enabled || scanningWindows}
              onClick={() => void handleScanWindows()}
              className="inline-flex items-center gap-1.5 rounded-lg border border-[#2D313A] bg-[#141518] px-3 py-1.5 text-[12px] font-medium text-[#ECEEF2] transition hover:bg-[#262A32] disabled:opacity-40"
            >
              <RefreshCw className={`h-3.5 w-3.5 ${scanningWindows ? "animate-spin" : ""}`} />
              <span>Scan Windows</span>
            </button>
          </div>
          <div className="max-h-72 divide-y divide-[#2D313A]/60 overflow-y-auto">
            {windows.length === 0 ? (
              <div className="p-6 text-center text-[12.5px] text-[#687080]">
                {settings.enabled
                  ? 'Click "Scan Windows" to inspect open local apps.'
                  : "Enable Computer Use above to inspect open windows."}
              </div>
            ) : (
              windows.map((win) => (
                <div
                  key={`${win.pid}-${win.title}`}
                  className="flex items-center justify-between gap-3 px-4 py-2.5"
                >
                  <div className="min-w-0 flex-1">
                    <div className="truncate text-[12.5px] font-medium text-[#ECEEF2]">
                      {win.title}
                    </div>
                    <div className="font-mono text-[11px] text-[#687080]">
                      {win.process_name} · PID {win.pid}
                    </div>
                  </div>
                  <button
                    type="button"
                    disabled={focusingPid === win.pid}
                    onClick={() => void handleFocus(win.pid)}
                    className="inline-flex shrink-0 items-center gap-1 rounded-lg border border-[#2D313A] bg-[#141518] px-2.5 py-1 text-[11.5px] text-[#ECEEF2] transition hover:bg-[#262A32]"
                  >
                    {focusingPid === win.pid ? (
                      <Loader2 className="h-3 w-3 animate-spin" />
                    ) : (
                      <MousePointerClick className="h-3 w-3 text-sky-400" />
                    )}
                    <span>Focus</span>
                  </button>
                </div>
              ))
            )}
          </div>
        </div>

        <div className="flex flex-col rounded-xl border border-[#2D313A] bg-[#191B1F]">
          <div className="flex items-center justify-between border-b border-[#2D313A] px-4 py-3">
            <div className="flex items-center gap-2 text-[13px] font-semibold text-[#ECEEF2]">
              <Monitor className="h-4 w-4 text-indigo-400" />
              <span>Screen Capture Test</span>
            </div>
            <button
              type="button"
              disabled={!settings.enabled || capturing}
              onClick={() => void handleScreenshot()}
              className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-500 px-3 py-1.5 text-[12px] font-medium text-white transition hover:bg-indigo-400 disabled:opacity-40"
            >
              {capturing ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <Camera className="h-3.5 w-3.5" />
              )}
              <span>Capture Screen</span>
            </button>
          </div>
          <div className="flex flex-1 flex-col items-center justify-center p-4">
            {screenshot?.data_url ? (
              <div className="w-full space-y-2">
                <img
                  src={screenshot.data_url}
                  alt="Captured screen"
                  className="max-h-56 w-full rounded-lg border border-[#2D313A] object-contain bg-[#0e1014]"
                />
                <div className="flex items-center justify-between text-[11px] text-[#9AA2B1]">
                  <span className="inline-flex items-center gap-1 text-emerald-300">
                    <Check className="h-3 w-3" />
                    {screenshot.width}×{screenshot.height}
                  </span>
                  <span className="truncate font-mono text-[#687080]">{screenshot.path}</span>
                </div>
              </div>
            ) : (
              <div className="py-8 text-center text-[12.5px] text-[#687080]">
                {settings.enabled
                  ? 'Click "Capture Screen" to verify local screenshot capture.'
                  : "Enable Computer Use above to test screen capture."}
              </div>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
