import assert from "node:assert/strict";
import test from "node:test";
import {
  getReasoningSpecForModel,
  resolveReasoningLevelForModel,
} from "../modelReasoning.ts";

test("Claude models expose Fast and Ultracode (Max) reasoning levels", () => {
  const opus46 = getReasoningSpecForModel("claude-opus-4-6");
  assert.ok(opus46);
  assert.deepEqual(
    opus46.levels.map((l) => l.id),
    ["fast", "low", "medium", "high", "xhigh", "ultracode"],
  );

  const haiku = getReasoningSpecForModel("claude-haiku-4-5");
  assert.ok(haiku);
  assert.equal(haiku.defaultLevel, "fast");
  assert.deepEqual(
    haiku.levels.map((l) => l.id),
    ["fast", "low", "medium", "high"],
  );
});

test("OpenCode models use OpenCode variant levels per model family", () => {
  const deepseek = getReasoningSpecForModel("opencode/deepseek-v4.1-flash-free");
  assert.ok(deepseek);
  assert.equal(deepseek.systemLabel, "OpenCode Variant");
  assert.deepEqual(
    deepseek.levels.map((l) => l.id),
    ["low", "high", "max"],
  );

  const codex = getReasoningSpecForModel("opencode/gpt-5.1-codex");
  assert.ok(codex);
  assert.deepEqual(
    codex.levels.map((l) => l.id),
    ["minimal", "low", "medium", "high", "xhigh"],
  );
});

test("OpenAI ChatGPT models expose real reasoning_effort and hide it for non-reasoning GPT-4o", () => {
  const gpt5 = getReasoningSpecForModel("gpt-5.3-codex");
  assert.ok(gpt5);
  assert.deepEqual(
    gpt5.levels.map((l) => l.id),
    ["minimal", "low", "medium", "high", "xhigh"],
  );

  const o3 = getReasoningSpecForModel("o3");
  assert.ok(o3);
  assert.deepEqual(
    o3.levels.map((l) => l.id),
    ["low", "medium", "high"],
  );

  assert.equal(getReasoningSpecForModel("gpt-4o"), null);
  assert.equal(getReasoningSpecForModel("gpt-4.1"), null);
  assert.equal(getReasoningSpecForModel("freebuff/default"), null);
});

test("resolveReasoningLevelForModel validates saved level against the model spec", () => {
  assert.equal(
    resolveReasoningLevelForModel("claude-opus-4-6", { "claude-opus-4-6": "ultracode" }),
    "ultracode",
  );
  assert.equal(
    resolveReasoningLevelForModel("o3", { o3: "ultracode" }),
    "medium",
  );
});
