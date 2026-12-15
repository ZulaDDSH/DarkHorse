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
  const all = ["claude-sonnet-5-5", "freebuff/default", "gpt-6.3-astra"];
  const p1 = toggleHiddenModel(EMPTY_MODEL_PREFS, "gpt-6.3-astra");
  assert.equal(isModelHidden(p1, "gpt-6.3-astra"), true);

  assert.deepEqual(getVisibleModels(all, p1), [
    "claude-sonnet-5-5",
    "freebuff/default",
  ]);

  assert.deepEqual(getVisibleModels(all, p1, ["gpt-6.3-astra"]), all);

  const p2 = showAllModels(p1, all);
  assert.deepEqual(getVisibleModels(all, p2), all);
});

test("legacy models are hidden by default while latest generation stays enabled", () => {
  const catalog = [
    "claude-fable-5-2",
    "claude-opus-5-5",
    "claude-sonnet-5-5",
    "claude-opus-4-6",
    "gpt-6.3-astra",
    "gpt-6.1-terra",
    "gpt-5.3-codex",
    "gpt-4o",
    "deepseek-flash",
    "deepseek-v4.1-flash-1214",
    "deepseek-r1",
  ];
  assert.deepEqual(getVisibleModels(catalog, EMPTY_MODEL_PREFS), [
    "claude-fable-5-2",
    "claude-opus-5-5",
    "claude-sonnet-5-5",
    "gpt-6.3-astra",
    "gpt-6.1-terra",
    "deepseek-flash",
    "deepseek-v4.1-flash-1214",
  ]);
  const reenabled = toggleHiddenModel(EMPTY_MODEL_PREFS, "claude-opus-4-6");
  assert.equal(isModelHidden(reenabled, "claude-opus-4-6"), false);
});
