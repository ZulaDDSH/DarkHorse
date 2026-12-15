import assert from "node:assert/strict";
import test from "node:test";
import {
  EMPTY_MODEL_PREFS,
  getVisibleModels,
  isModelFavorite,
  isModelHidden,
  showAllModels,
  toggleFavoriteModel,
  toggleHiddenModel,
} from "../modelPrefs.ts";

test("toggles favorites without mutating previous state", () => {
  const p1 = toggleFavoriteModel(EMPTY_MODEL_PREFS, "claude-sonnet-4-6");
  assert.equal(isModelFavorite(p1, "claude-sonnet-4-6"), true);
  assert.equal(isModelFavorite(EMPTY_MODEL_PREFS, "claude-sonnet-4-6"), false);

  const p2 = toggleFavoriteModel(p1, "claude-sonnet-4-6");
  assert.equal(isModelFavorite(p2, "claude-sonnet-4-6"), false);
});

test("toggles hidden models and preserves alwaysInclude models", () => {
  const all = ["claude-sonnet-4-6", "freebuff/default", "gpt-5.3-codex"];
  const p1 = toggleHiddenModel(EMPTY_MODEL_PREFS, "gpt-5.3-codex");
  assert.equal(isModelHidden(p1, "gpt-5.3-codex"), true);

  assert.deepEqual(getVisibleModels(all, p1), [
    "claude-sonnet-4-6",
    "freebuff/default",
  ]);

  // The active thread model must stay visible even when hidden.
  assert.deepEqual(getVisibleModels(all, p1, ["gpt-5.3-codex"]), all);

  const p2 = showAllModels(p1);
  assert.deepEqual(getVisibleModels(all, p2), all);
});
