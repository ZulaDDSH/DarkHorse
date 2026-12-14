export type UpdateChannel = "stable" | "beta";

export interface UpdatePreferences {
  auto_check: boolean;
  auto_download: boolean;
  channel: UpdateChannel;
  skipped_version: string | null;
  last_checked_at: string | null;
}

export interface UpdateCheckResult {
  current_version: string;
  available: boolean;
  latest_version: string | null;
  release_notes: string | null;
  published_at: string | null;
  download_url: string | null;
  can_auto_install: boolean;
  channel: UpdateChannel;
  checked_at: string;
  error: string | null;
}

export interface UpdateProgressEvent {
  stage: "downloading" | "verifying" | "installing" | "ready" | "error" | string;
  downloaded_bytes: number;
  total_bytes: number | null;
  percent: number | null;
  message: string | null;
}

export interface UpdateStateSnapshot {
  current_version: string;
  preferences: UpdatePreferences;
  last_check: UpdateCheckResult | null;
  active_turns: boolean;
}

export const DEFAULT_UPDATE_PREFERENCES: UpdatePreferences = {
  auto_check: true,
  auto_download: false,
  channel: "stable",
  skipped_version: null,
  last_checked_at: null,
};

export function normalizeVersionTag(version: string | null | undefined): string {
  return (version ?? "").trim().replace(/^v/i, "");
}

export function shouldShowUpdatePill(
  check: UpdateCheckResult | null,
  prefs: UpdatePreferences,
): boolean {
  if (!check || !check.available || !check.latest_version) return false;
  const latest = normalizeVersionTag(check.latest_version);
  if (!latest) return false;
  const skipped = normalizeVersionTag(prefs.skipped_version);
  if (skipped && skipped === latest) return false;
  return true;
}

export function formatByteProgress(downloaded: number, total: number | null): string {
  const fmt = (bytes: number): string => {
    if (bytes >= 1024 * 1024) {
      return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
    }
    if (bytes >= 1024) {
      return `${Math.round(bytes / 1024)} KB`;
    }
    return `${bytes} B`;
  };
  if (total && total > 0) {
    return `${fmt(downloaded)} / ${fmt(total)}`;
  }
  return fmt(downloaded);
}

export function extractReleaseHighlights(notes: string | null | undefined, maxLines = 8): string[] {
  if (!notes) return [];
  return notes
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter((line) => line.length > 0 && !line.startsWith("#"))
    .map((line) => line.replace(/^[-*•]\s+/, ""))
    .slice(0, maxLines);
}
