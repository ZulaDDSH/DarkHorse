import assert from "node:assert/strict";
import test from "node:test";
import {
  analyzeSparkySelfLearning,
  appendLearnedBullet,
  extractLearnedBullets,
  removeLearnedBullet,
} from "../sparkyLearning.ts";
import { DEFAULT_SPARKY_VOICE_PREFS } from "../sparkyVoice.ts";

test("analyzeSparkySelfLearning detects talk/chat mode and audio tuning", () => {
  const chatRes = analyzeSparkySelfLearning("switch to chat mode", DEFAULT_SPARKY_VOICE_PREFS);
  assert.equal(chatRes.voicePatch?.response_mode, "chat");

  const talkRes = analyzeSparkySelfLearning(
    "talk to me and speak faster with more bass using Ryan voice",
    { ...DEFAULT_SPARKY_VOICE_PREFS, response_mode: "chat", muted: true },
  );
  assert.equal(talkRes.voicePatch?.response_mode, "talk");
  assert.equal(talkRes.voicePatch?.muted, false);
  assert.equal(talkRes.voicePatch?.rate_percent, 10);
  assert.equal(talkRes.voicePatch?.bass_db, 2);
  assert.equal(talkRes.voicePatch?.voice_id, "piper:en_US-ryan-high");
});

test("analyzeSparkySelfLearning captures durable preferences and rules", () => {
  const memRes = analyzeSparkySelfLearning(
    "Remember that I prefer concise bullet answers.",
    DEFAULT_SPARKY_VOICE_PREFS,
  );
  assert.equal(memRes.learnedEntry?.targetFileId, "memory");

  const ruleRes = analyzeSparkySelfLearning(
    "From now on never use technical jargon when summarizing builds.",
    DEFAULT_SPARKY_VOICE_PREFS,
  );
  assert.equal(ruleRes.learnedEntry?.targetFileId, "rules");
});

test("appendLearnedBullet deduplicates and removeLearnedBullet cleans cleanly", () => {
  const base = "# Sparky Memory\n- Initial item\n";
  const updated = appendLearnedBullet(base, "I prefer concise bullet answers.");
  assert.ok(updated);
  assert.equal(appendLearnedBullet(updated, "i prefer concise bullet answers."), null);
  assert.deepEqual(extractLearnedBullets(updated), ["I prefer concise bullet answers."]);
  const removed = removeLearnedBullet(updated, "I prefer concise bullet answers.");
  assert.deepEqual(extractLearnedBullets(removed), []);
});
