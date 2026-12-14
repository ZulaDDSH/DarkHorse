import assert from "node:assert/strict";
import test from "node:test";
import {
  cleanTextForSpeech,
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
