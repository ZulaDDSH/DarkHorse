import assert from "node:assert/strict";
import test from "node:test";

import {
  extractedToolsToToolCallItems,
  parseRichTranscript,
} from "../cliTranscriptParser.ts";

test("extracts Freebuff shell commands, reads, thinking, and TODOs into structured blocks", () => {
  const sample = [
    '$ cd "e:/AI APP" && cargo fmt --all -- --check; echo "FMT_EXIT=$?"',
    "FMT_EXIT=0",
    "",
    "• Thinking",
    "We're on branch feat/studio-power-controls-goal-btw-hooks.",
    "Let me audit the repo and set up a todo list.",
    "",
    "• TODOs",
    "☑ Audit repo and collect the concrete defects to fix",
    "☐ Fix each defect",
    "☐ Run fmt, clippy and tests",
    "",
    'command: cd "e:/AI APP" && cargo clippy --workspace',
    "processId: 11960",
    "backgroundProcessStatus: running",
    "Show 8 more lines",
    "• Read crates/agent-protocol/src/codec/mod.rs, crates/agent-core/src/truncation/mod.rs",
    "",
    "## Summary",
    "Found 2 issues in the workspace.",
  ].join("\n");

  const { blocks, tools } = parseRichTranscript(sample, "item-1");

  assert.equal(tools.length, 3);
  assert.equal(tools[0].toolName, "Shell");
  assert.equal(tools[0].status, "done");
  assert.equal(tools[1].toolName, "Shell");
  assert.equal(tools[1].status, "running");
  assert.equal(tools[2].toolName, "Read");

  const thinking = blocks.find((b) => b.type === "thinking");
  assert.ok(thinking && thinking.type === "thinking");
  assert.ok(thinking.content.includes("audit the repo"));

  const todoBlock = blocks.find((b) => b.type === "todo_list");
  assert.ok(todoBlock && todoBlock.type === "todo_list");
  assert.equal(todoBlock.items.length, 3);
  assert.equal(todoBlock.items[0].status, "done");
  assert.equal(todoBlock.items[1].status, "pending");

  const mdBlocks = blocks.filter((b) => b.type === "markdown");
  assert.ok(mdBlocks.some((b) => b.type === "markdown" && b.content.includes("## Summary")));
  assert.ok(
    !mdBlocks.some((b) => b.type === "markdown" && b.content.includes("processId: 11960")),
  );

  const toolItems = extractedToolsToToolCallItems(tools, "2026-12-13T04:00:00Z", "turn-1");
  assert.equal(toolItems.length, 3);
  assert.equal(toolItems[1].completed, false);
  assert.equal(toolItems[0].completed, true);
});
