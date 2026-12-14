import assert from "node:assert/strict";
import test from "node:test";
import {
  ADHD_SKILL_TAG_OPEN,
  applyAdhdPromptPrefix,
  createDefaultAdhdPrefs,
  sanitizeAdhdPrefs,
} from "../adhdMode.ts";

test("sanitizeAdhdPrefs returns defaults for malformed values", () => {
  assert.deepEqual(sanitizeAdhdPrefs(null), createDefaultAdhdPrefs());
  assert.deepEqual(sanitizeAdhdPrefs(42), createDefaultAdhdPrefs());
});

test("applyAdhdPromptPrefix injects skill only when enabled and avoids double-wrapping", () => {
  const off = createDefaultAdhdPrefs();
  assert.equal(applyAdhdPromptPrefix("Help me fix tests", off), "Help me fix tests");

  const on = { ...off, enabled: true, injectAdhdSkill: true };
  const wrapped = applyAdhdPromptPrefix("Help me fix tests", on);
  assert.ok(wrapped.startsWith(ADHD_SKILL_TAG_OPEN));
  assert.ok(wrapped.endsWith("Help me fix tests"));
  assert.equal(applyAdhdPromptPrefix(wrapped, on), wrapped);
});
