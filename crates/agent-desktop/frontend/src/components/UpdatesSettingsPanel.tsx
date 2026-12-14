import { useState } from "react";
import {
  AlertTriangle,
  ArrowUpCircle,
  CheckCircle2,
  Download,
  ExternalLink,
  RefreshCw,
  ShieldCheck,
  SkipForward,
} from "lucide-react";
import {
  extractReleaseHighlights,
  formatByteProgress,
  normalizeVersionTag,
  type UpdateChannel,
  type UpdateCheckResult,
  type UpdatePreferences,
  type UpdateProgressEvent,
} from "../lib/updater";

export interface UpdatesSettingsPanelProps {
  currentVersion: string;
  preferences: UpdatePreferences;
  lastCheck: UpdateCheckResult | null;
  progress: UpdateProgressEvent | null;
  checking: boolean;
  installing: boolean;
  activeTurns: boolean;
  onCheckNow: () => Promise<void> | void;
  onInstallNow: (force?: boolean) => Promise<void> | void;
  onUpdatePreferences: (next: UpdatePreferences) => Promise<void> | void;
  onOpenReleaseUrl: (url: string) => void;
}

export function UpdatesSettingsPanel({
  currentVersion,
  preferences,
  lastCheck,
  progress,
  checking,
  installing,
  activeTurns,
  onCheckNow,
  onInstallNow,
  onUpdatePreferences,
  onOpenReleaseUrl,
}: UpdatesSettingsPanelProps) {
  const [confirmForceRestart, setConfirmForceRestart] = useState(false);

  const hasUpdate = Boolean(lastCheck?.available && lastCheck.latest_version);
  const latestVersion = normalizeVersionTag(lastCheck?.latest_version);
  const currentClean = normalizeVersionTag(currentVersion) || "0.1.1";
  const highlights = extractReleaseHighlights(lastCheck?.release_notes, 10);
  const isSkipped =
    Boolean(preferences.skipped_version) &&
    normalizeVersionTag(preferences.skipped_version) === latestVersion;

  const setPref = (patch: Partial<UpdatePreferences>) => {
    void onUpdatePreferences({ ...preferences, ...patch });
  };

  const handleInstallClick = () => {
    if (activeTurns && !confirmForceRestart) {
      setConfirmForceRestart(true);
      return;
    }
    setConfirmForceRestart(false);
    void onInstallNow(confirmForceRestart);
  };

  return (
    <div className="w-full space-y-4">
      <div className="rounded-xl border border-white/[0.08] bg-[#161922] p-5">
        <div className="flex flex-wrap items-center justify-between gap-4">
          <div className="space-y-1">
            <div className="flex items-center gap-2.5">
              <ArrowUpCircle className="h-5 w-5 text-indigo-400" />
              <h3 className="text-base font-semibold text-[#F1F3F7]">
                DarkHorse Desktop Updates
              </h3>
              <span className="rounded-md border border-white/[0.1] bg-white/[0.04] px-2 py-0.5 font-mono text-xs text-[#C5CBD6]">
                v{currentClean}
              </span>
              {hasUpdate ? (
                <span className="inline-flex items-center gap-1 rounded-full bg-indigo-500/20 px-2.5 py-0.5 text-xs font-medium text-indigo-200 ring-1 ring-indigo-400/30">
                  Update v{latestVersion} available
                </span>
              ) : lastCheck && !lastCheck.error ? (
                <span className="inline-flex items-center gap-1 rounded-full bg-emerald-500/15 px-2.5 py-0.5 text-xs font-medium text-emerald-300 ring-1 ring-emerald-400/25">
                  <CheckCircle2 className="h-3.5 w-3.5" />
                  Up to date
                </span>
              ) : null}
            </div>
            <p className="text-xs text-[#8E96A5]">
              Signed releases are verified with Ed25519 before installation.
              {preferences.last_checked_at
                ? ` Last checked: ${new Date(preferences.last_checked_at).toLocaleString()}.`
                : " Not checked yet in this session."}
            </p>
          </div>

          <div className="flex items-center gap-2">
            <button
              type="button"
              disabled={checking || installing}
              onClick={() => void onCheckNow()}
              className="inline-flex items-center gap-1.5 rounded-lg border border-white/[0.12] bg-white/[0.05] px-3.5 py-2 text-xs font-medium text-[#ECEEF2] transition hover:bg-white/[0.1] disabled:opacity-50"
            >
              <RefreshCw className={`h-3.5 w-3.5 ${checking ? "animate-spin" : ""}`} />
              {checking ? "Checking..." : "Check for Updates"}
            </button>
          </div>
        </div>

        {lastCheck?.error && (
          <div className="mt-4 flex items-start gap-2.5 rounded-lg border border-amber-500/30 bg-amber-500/10 p-3 text-xs text-amber-200">
            <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0 text-amber-300" />
            <div className="space-y-1">
              <div className="font-medium">Could not reach the update server</div>
              <div className="text-amber-200/80">{lastCheck.error}</div>
            </div>
          </div>
        )}
      </div>

      {hasUpdate && (
        <div className="rounded-xl border border-indigo-500/30 bg-[#171B27] p-5">
          <div className="flex flex-wrap items-start justify-between gap-4">
            <div className="space-y-1">
              <div className="flex items-center gap-2">
                <ShieldCheck className="h-4 w-4 text-indigo-300" />
                <span className="text-sm font-semibold text-[#F1F3F7]">
                  DarkHorse v{latestVersion}
                </span>
                <span className="rounded bg-white/[0.06] px-1.5 py-0.5 text-[11px] uppercase tracking-wide text-[#A6AEBC]">
                  {lastCheck?.channel ?? preferences.channel}
                </span>
                {isSkipped && (
                  <span className="rounded bg-amber-500/15 px-1.5 py-0.5 text-[11px] text-amber-200">
                    Skipped
                  </span>
                )}
              </div>
              {lastCheck?.published_at && (
                <p className="text-xs text-[#8E96A5]">
                  Published {new Date(lastCheck.published_at).toLocaleDateString()}
                </p>
              )}
            </div>

            <div className="flex flex-wrap items-center gap-2">
              {lastCheck?.can_auto_install ? (
                <button
                  type="button"
                  disabled={installing}
                  onClick={handleInstallClick}
                  className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-500 px-3.5 py-2 text-xs font-semibold text-white transition hover:bg-indigo-400 disabled:opacity-50"
                >
                  <Download className="h-3.5 w-3.5" />
                  {installing
                    ? "Installing..."
                    : confirmForceRestart
                      ? "Confirm Restart Anyway"
                      : "Download & Install"}
                </button>
              ) : (
                lastCheck?.download_url && (
                  <button
                    type="button"
                    onClick={() => onOpenReleaseUrl(lastCheck.download_url!)}
                    className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-500 px-3.5 py-2 text-xs font-semibold text-white transition hover:bg-indigo-400"
                  >
                    <ExternalLink className="h-3.5 w-3.5" />
                    Open Release Page
                  </button>
                )
              )}

              {lastCheck?.download_url && lastCheck.can_auto_install && (
                <button
                  type="button"
                  onClick={() => onOpenReleaseUrl(lastCheck.download_url!)}
                  className="inline-flex items-center gap-1.5 rounded-lg border border-white/[0.1] bg-white/[0.04] px-3 py-2 text-xs font-medium text-[#C5CBD6] transition hover:bg-white/[0.08]"
                >
                  <ExternalLink className="h-3.5 w-3.5" />
                  Release Page
                </button>
              )}

              {!isSkipped && (
                <button
                  type="button"
                  disabled={installing}
                  onClick={() => setPref({ skipped_version: latestVersion })}
                  className="inline-flex items-center gap-1.5 rounded-lg border border-white/[0.1] bg-transparent px-3 py-2 text-xs font-medium text-[#9AA2B1] transition hover:bg-white/[0.05] hover:text-[#ECEEF2] disabled:opacity-50"
                >
                  <SkipForward className="h-3.5 w-3.5" />
                  Skip v{latestVersion}
                </button>
              )}
            </div>
          </div>

          {!lastCheck?.can_auto_install && (
            <p className="mt-3 text-xs text-[#9AA2B1]">
              Running an unsigned local build or a release without a signed updater manifest. Open
              the GitHub Release page to download the installer directly.
            </p>
          )}

          {activeTurns && (
            <div className="mt-3 flex items-start gap-2 rounded-lg border border-amber-500/30 bg-amber-500/10 p-3 text-xs text-amber-200">
              <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0 text-amber-300" />
              <div>
                An AI agent turn is currently running. Finish or cancel active turns before
                restarting, or click <strong>Confirm Restart Anyway</strong> to proceed.
              </div>
            </div>
          )}

          {progress && (
            <div className="mt-4 space-y-1.5">
              <div className="flex items-center justify-between text-xs text-[#C5CBD6]">
                <span>{progress.message ?? `Status: ${progress.stage}`}</span>
                <span className="font-mono text-[11px] text-[#8E96A5]">
                  {progress.downloaded_bytes > 0
                    ? formatByteProgress(progress.downloaded_bytes, progress.total_bytes)
                    : progress.percent !== null
                      ? `${progress.percent}%`
                      : ""}
                </span>
              </div>
              <div className="h-2 w-full overflow-hidden rounded-full bg-white/[0.08]">
                <div
                  className="h-full rounded-full bg-indigo-400 transition-all duration-200"
                  style={{ width: `${Math.min(100, Math.max(4, progress.percent ?? 15))}%` }}
                />
              </div>
            </div>
          )}

          {highlights.length > 0 && (
            <div className="mt-4 border-t border-white/[0.07] pt-3">
              <div className="mb-2 text-[11px] font-semibold uppercase tracking-wider text-[#8E96A5]">
                What&apos;s New
              </div>
              <ul className="space-y-1 text-xs text-[#D5DAE3]">
                {highlights.map((item, idx) => (
                  <li key={`${idx}-${item.slice(0, 24)}`} className="flex items-start gap-2">
                    <span className="mt-1.5 h-1 w-1 shrink-0 rounded-full bg-indigo-400" />
                    <span>{item}</span>
                  </li>
                ))}
              </ul>
            </div>
          )}
        </div>
      )}

      <div className="grid w-full grid-cols-1 gap-4 md:grid-cols-2">
        <div className="rounded-xl border border-white/[0.08] bg-[#161922] p-4 space-y-4">
          <div className="text-xs font-semibold uppercase tracking-wider text-[#8E96A5]">
            Update Behavior
          </div>

          <label className="flex cursor-pointer items-center justify-between gap-3">
            <div>
              <div className="text-sm font-medium text-[#ECEEF2]">
                Check for updates automatically
              </div>
              <div className="text-xs text-[#8E96A5]">
                Quietly checks on startup and every 6 hours without popup interruptions.
              </div>
            </div>
            <input
              type="checkbox"
              checked={preferences.auto_check}
              onChange={(e) => setPref({ auto_check: e.target.checked })}
              className="h-4 w-4 accent-indigo-500"
            />
          </label>

          <label className="flex cursor-pointer items-center justify-between gap-3">
            <div>
              <div className="text-sm font-medium text-[#ECEEF2]">
                Auto-install updates when idle
              </div>
              <div className="text-xs text-[#8E96A5]">
                Automatically downloads, installs, and restarts DarkHorse when a signed update is
                available and no AI agent turn is running.
              </div>
            </div>
            <input
              type="checkbox"
              checked={preferences.auto_download}
              onChange={(e) => setPref({ auto_download: e.target.checked })}
              className="h-4 w-4 accent-indigo-500"
            />
          </label>
        </div>

        <div className="rounded-xl border border-white/[0.08] bg-[#161922] p-4 space-y-4">
          <div className="text-xs font-semibold uppercase tracking-wider text-[#8E96A5]">
            Release Channel
          </div>

          <div className="grid grid-cols-2 gap-2">
            {(["stable", "beta"] as UpdateChannel[]).map((ch) => {
              const active = preferences.channel === ch;
              return (
                <button
                  key={ch}
                  type="button"
                  onClick={() => setPref({ channel: ch })}
                  className={`rounded-lg border px-3 py-2.5 text-left transition ${
                    active
                      ? "border-indigo-400/50 bg-indigo-500/15 text-indigo-100"
                      : "border-white/[0.08] bg-white/[0.02] text-[#A6AEBC] hover:bg-white/[0.06]"
                  }`}
                >
                  <div className="text-xs font-semibold capitalize">{ch}</div>
                  <div className="mt-0.5 text-[11px] text-[#8E96A5]">
                    {ch === "stable" ? "Recommended tested builds" : "Early access pre-releases"}
                  </div>
                </button>
              );
            })}
          </div>

          {preferences.skipped_version && (
            <div className="flex items-center justify-between rounded-lg border border-white/[0.08] bg-white/[0.03] px-3 py-2 text-xs">
              <span className="text-[#A6AEBC]">
                Skipped version:{" "}
                <strong className="font-mono text-[#ECEEF2]">
                  v{normalizeVersionTag(preferences.skipped_version)}
                </strong>
              </span>
              <button
                type="button"
                onClick={() => setPref({ skipped_version: null })}
                className="text-indigo-300 hover:text-indigo-200"
              >
                Clear
              </button>
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
