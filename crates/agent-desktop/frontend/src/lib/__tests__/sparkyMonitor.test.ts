import test from "node:test";
import assert from "node:assert/strict";
import {
  buildFinishedThreadBriefing,
  resolveRequestedModel,
  stripSparkyContext,
} from "../sparkyMonitor.ts";
import type { ThreadView } from "../types.ts";

function makeThread(overrides: Partial<ThreadView> = {}): ThreadView {
  return {
    summary: {
      thread_id: "t-1",
      title: "Fix Audio Pipeline",
      created_at: "2026-12-14T10:00:00Z",
      updated_at: "2026-12-14T10:05:00Z",
      turn_count: 2,
      workspace_dir: "E:\\AI APP",
    },
    status_label: "Idle",
    items: [],
    active_turn_id: null,
    active_goal: null,
    ...overrides,
  };
}

test("buildFinishedThreadBriefing extracts summary and explicit next steps from assistant markdown", () => {
  const thread = makeThread({
    items: [
      {
        kind: "assistant_text",
        item_id: "a1",
        turn_id: "turn-1",
        timestamp: "2026-12-14T10:04:00Z",
        text: "## Summary\nUpdated the local TTS pipeline to use **Kokoro** cleanly. All 57 tests passed.\n\n### Next Steps\n- Run the desktop app and test voice playback.\n- Open a PR and check CI.",
      },
    ],
  });
  const brief = buildFinishedThreadBriefing(thread);
  assert.equal(brief.title, "Fix Audio Pipeline");
  assert.ok(brief.summary.includes("Updated the local TTS pipeline to use Kokoro cleanly."));
  assert.deepEqual(brief.nextSteps, [
    "Run the desktop app and test voice playback.",
    "Open a PR and check CI.",
  ]);
});

test("buildFinishedThreadBriefing infers diff & test next steps when files were edited", () => {
  const thread = makeThread({
    items: [
      {
        kind: "tool_call",
        item_id: "tc1",
        turn_id: "turn-2",
        timestamp: "2026-12-14T10:04:10Z",
        tool_name: "edit_file",
        arguments: {},
        completed: true,
        is_error: false,
      },
      {
        kind: "assistant_text",
        item_id: "a2",
        turn_id: "turn-2",
        timestamp: "2026-12-14T10:05:00Z",
        text: "I updated the sidebar layout to collapse idle chats.",
      },
    ],
  });
  const brief = buildFinishedThreadBriefing(thread);
  assert.ok(brief.summary.includes("updated the sidebar layout"));
  assert.ok(brief.nextSteps.length > 0);
  assert.ok(/Review the diff/i.test(brief.nextSteps[0]));
});

test("stripSparkyContext strips multiple sparky context blocks cleanly", () => {
  const raw =
    "[SPARKY_SIMPLE_CHAT]meta[/SPARKY_SIMPLE_CHAT]\n\n[SPARKY_SIMPLE_CHAT]extra[/SPARKY_SIMPLE_CHAT]\n\nHello Sparky";
  assert.equal(stripSparkyContext(raw), "Hello Sparky");
});

test("resolveRequestedModel matches DeepSeek variants and refuses silent fallback when unavailable", () => {
  const models = ["claude-sonnet-4-6", "freebuff/deepseek-v4.1-flash", "gemini-3.5-flash-lite"];
  assert.equal(
    resolveRequestedModel("deepseek-chat", models, "gemini-3.5-flash-lite").model,
    "freebuff/deepseek-v4.1-flash",
  );
  assert.equal(
    resolveRequestedModel("DeepSeek", models, "gemini-3.5-flash-lite").model,
    "freebuff/deepseek-v4.1-flash",
  );
  assert.equal(
    resolveRequestedModel("grok-4", models, "gemini-3.5-flash-lite").model,
    null,
  );
});
