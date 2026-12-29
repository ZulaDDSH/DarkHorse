import assert from "node:assert/strict";
import test from "node:test";
import { parseContextWindowPrefs, withContextWindow, withModelWindow } from "../contextWindow.ts";
import { clampCompactTokens } from "../modelLimits.ts";

test("keeps only positive integer windows", () => {
  const raw = JSON.stringify({ a: 4096, b: 0, c: -1, d: "8000", e: 1.5 });
  assert.deepEqual(parseContextWindowPrefs(raw), { a: 4096 });
  assert.deepEqual(parseContextWindowPrefs("not json"), {});
  assert.deepEqual(parseContextWindowPrefs(null), {});
});

test("sets and clears a model window without mutating", () => {
  const set = withModelWindow({}, " llama3.1:8b ", 8192);
  assert.deepEqual(set, { "llama3.1:8b": 8192 });
  assert.deepEqual(withModelWindow(set, "llama3.1:8b", null), {});
  assert.deepEqual(set, { "llama3.1:8b": 8192 });
});

test("sends the model window with turn and goal starts only", () => {
  const prefs = { "qwen3:8b": 32768 };
  const params = { thread_id: "t", model: "qwen3:8b" };
  for (const method of ["turn/start", "goal/start"]) {
    assert.deepEqual(withContextWindow(method, params, prefs), {
      ...params,
      context_window: 32768,
    });
  }
  assert.deepEqual(withContextWindow("turn/start", { model: "other" }, prefs), {
    model: "other",
    context_window: 0,
  });
  assert.equal(withContextWindow("thread/compact", params, prefs), params);
  const noModel = { thread_id: "t" };
  assert.equal(withContextWindow("turn/start", noModel, prefs), noModel);
  assert.equal(withContextWindow("turn/start", null, prefs), null);
});

test("compaction threshold follows a known window", () => {
  assert.equal(clampCompactTokens("llama3.1:8b", null, 4096), 3276);
  assert.equal(clampCompactTokens("llama3.1:8b", 100_000, 4096), 4096);
  assert.equal(clampCompactTokens("llama3.1:8b", 100, 4096), 3276);
  assert.equal(clampCompactTokens("llama3.1:8b", 500_000, 1_000_000), 500_000);
  assert.equal(clampCompactTokens("llama3.1:8b", null), 102_400);
});
