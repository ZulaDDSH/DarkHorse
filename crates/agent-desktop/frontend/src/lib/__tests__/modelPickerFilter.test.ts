import assert from "node:assert/strict";
import test from "node:test";
import { filterModelsForTab } from "../modelPickerFilter.ts";

const SAMPLE_MODELS = [
  "claude-opus-4-6",
  "claude-sonnet-4-6",
  "freebuff/DeepSeek V4.1 Flash",
  "freebuff/DeepSeek V4.1 Flash Fast",
  "opencode/deepseek-v4.1-flash",
  "opencode-go/deepseek-v4.1-flash",
  "opencode/qwen-3-coder",
];

test("filterModelsForTab scopes search results strictly to the selected provider tab", () => {
  const openCodeDeepSeek = filterModelsForTab(SAMPLE_MODELS, "OpenCode", "deepseek", [], []);
  assert.deepEqual(openCodeDeepSeek, [
    "opencode/deepseek-v4.1-flash",
    "opencode-go/deepseek-v4.1-flash",
  ]);

  const freebuffDeepSeek = filterModelsForTab(SAMPLE_MODELS, "Freebuff", "deepseek", [], []);
  assert.deepEqual(freebuffDeepSeek, [
    "freebuff/DeepSeek V4.1 Flash",
    "freebuff/DeepSeek V4.1 Flash Fast",
  ]);
});

test("filterModelsForTab searches across all providers only when All tab is selected", () => {
  const allDeepSeek = filterModelsForTab(SAMPLE_MODELS, "All", "deepseek", [], []);
  assert.deepEqual(allDeepSeek, [
    "freebuff/DeepSeek V4.1 Flash",
    "freebuff/DeepSeek V4.1 Flash Fast",
    "opencode/deepseek-v4.1-flash",
    "opencode-go/deepseek-v4.1-flash",
  ]);
});

test("filterModelsForTab filters within Favorites when Favorites tab is active", () => {
  const favs = ["claude-opus-4-6", "opencode/deepseek-v4.1-flash"];
  const matched = filterModelsForTab(SAMPLE_MODELS, "Favorites", "deepseek", favs, []);
  assert.deepEqual(matched, ["opencode/deepseek-v4.1-flash"]);
});
