import assert from "node:assert/strict";
import test from "node:test";
import {
  cleanTextForSpeech,
  encodeMonoPcm16Wav,
  extractReadyStreamingSentences,
  matchesHotkey,
  splitSpeechSentences,
} from "../sparkyVoice.ts";

test("cleanTextForSpeech strips markdown, code fences, URLs, and SPARKY tags", () => {
  const raw = [
    "[SPARKY_ALL_CHATS_CONTEXT]internal[/SPARKY_ALL_CHATS_CONTEXT]",
    "## Update",
    "- **Done** in `voice/mod.rs` — see [PR #35](https://github.com/ZulaDDSH/DarkHorse/pull/35) and https://example.com.",
    "```ts",
    "console.log('hidden');",
    "```",
    "Ready!",
  ].join("\n");
  const cleaned = cleanTextForSpeech(raw);
  assert.ok(!cleaned.includes("SPARKY_"));
  assert.ok(!cleaned.includes("console.log"));
  assert.ok(!cleaned.includes("https://"));
  assert.ok(cleaned.includes("Done in voice/mod.rs"));
  assert.ok(cleaned.includes("PR #35"));
  assert.ok(cleaned.includes("code snippet."));
  assert.ok(cleaned.includes("Ready!"));
});

test("splitSpeechSentences chunks sentences cleanly", () => {
  const sentences = splitSpeechSentences("First sentence. Second one! Third?");
  assert.deepEqual(sentences, ["First sentence.", "Second one!", "Third?"]);
});

test("matchesHotkey matches Alt+V accurately", () => {
  assert.equal(
    matchesHotkey(
      { key: "v", altKey: true, ctrlKey: false, metaKey: false, shiftKey: false },
      "Alt+V",
    ),
    true,
  );
  assert.equal(
    matchesHotkey(
      { key: "v", altKey: false, ctrlKey: true, metaKey: false, shiftKey: false },
      "Alt+V",
    ),
    false,
  );
});

test("encodeMonoPcm16Wav builds valid 16kHz RIFF/WAVE bytes", () => {
  const chunk = new Float32Array(480);
  chunk.fill(0.25);
  const wav = encodeMonoPcm16Wav([chunk], 48000, 16000);
  const header = String.fromCharCode(...wav.slice(0, 4));
  const format = String.fromCharCode(...wav.slice(8, 12));
  const view = new DataView(wav.buffer, wav.byteOffset, wav.byteLength);
  assert.equal(header, "RIFF");
  assert.equal(format, "WAVE");
  assert.equal(view.getUint16(22, true), 1);
  assert.equal(view.getUint32(24, true), 16000);
  assert.equal(view.getUint16(34, true), 16);
  assert.equal(wav.length, 44 + 160 * 2);
});

test("extractReadyStreamingSentences yields completed sentences incrementally without duplicating", () => {
  assert.deepEqual(extractReadyStreamingSentences("Hello there", 0, false), []);
  assert.deepEqual(extractReadyStreamingSentences("Hello there. How are", 0, false), [
    "Hello there.",
  ]);
  assert.deepEqual(extractReadyStreamingSentences("Hello there. How are you?", 1, false), [
    "How are you?",
  ]);
  assert.deepEqual(extractReadyStreamingSentences("Hello there. How are you? Almost done", 2, true), [
    "Almost done",
  ]);
});
