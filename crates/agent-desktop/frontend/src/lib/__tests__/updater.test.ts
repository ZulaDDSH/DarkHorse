import assert from "node:assert/strict";
import test from "node:test";
import {
  DEFAULT_UPDATE_PREFERENCES,
  extractReleaseHighlights,
  formatByteProgress,
  shouldShowUpdatePill,
  type UpdateCheckResult,
} from "../updater.ts";

function makeCheck(overrides: Partial<UpdateCheckResult> = {}): UpdateCheckResult {
  return {
    current_version: "0.1.1",
    available: true,
    latest_version: "0.1.2",
    release_notes: "## Highlights\n- Signed updates\n- Faster boot",
    published_at: "2026-12-13T22:00:00Z",
    download_url: "https://github.com/ZulaDDSH/DarkHorse/releases/tag/v0.1.2",
    can_auto_install: true,
    channel: "stable",
    checked_at: "2026-12-13T22:05:00Z",
    error: null,
    ...overrides,
  };
}

test("shouldShowUpdatePill respects skipped_version and availability", () => {
  const check = makeCheck();
  assert.equal(shouldShowUpdatePill(check, DEFAULT_UPDATE_PREFERENCES), true);
  assert.equal(
    shouldShowUpdatePill(check, { ...DEFAULT_UPDATE_PREFERENCES, skipped_version: "v0.1.2" }),
    false,
  );
  assert.equal(
    shouldShowUpdatePill(check, { ...DEFAULT_UPDATE_PREFERENCES, skipped_version: "0.1.1" }),
    true,
  );
  assert.equal(
    shouldShowUpdatePill(makeCheck({ available: false }), DEFAULT_UPDATE_PREFERENCES),
    false,
  );
});

test("formatByteProgress formats MB and KB cleanly", () => {
  assert.equal(formatByteProgress(5 * 1024 * 1024, 20 * 1024 * 1024), "5.0 MB / 20.0 MB");
  assert.equal(formatByteProgress(512 * 1024, null), "512 KB");
});

test("extractReleaseHighlights strips headings and bullet markers", () => {
  const lines = extractReleaseHighlights(
    "## DarkHorse v0.1.2\n- Signed auto-updates\n* Faster startup\n\n### Notes\nPlain line",
  );
  assert.deepEqual(lines, ["Signed auto-updates", "Faster startup", "Plain line"]);
});
