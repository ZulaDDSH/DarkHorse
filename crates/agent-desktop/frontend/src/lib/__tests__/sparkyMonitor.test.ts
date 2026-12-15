import test from "node:test";
import assert from "node:assert/strict";
import {
  buildFinishedThreadBriefing,
  computeSparkyRadar,
  MAX_ACTIVE_ERROR_AGE_MS,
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

test("computeSparkyRadar expires stale tool errors and honors dismissed errors", () => {
  const now = Date.parse("2026-12-14T15:00:00Z");
  const staleIso = new Date(now - MAX_ACTIVE_ERROR_AGE_MS - 60_000).toISOString();
  const freshIso = new Date(now - 2 * 60_000).toISOString();
  const makeSnapshot = (updatedAt: string) =>
    ({
      threads: [
        {
          summary: {
            thread_id: "t-err",
            title: "Build task",
            updated_at: updatedAt,
            turn_count: 1,
          },
          active_turn_id: null,
          items: [
            {
              kind: "tool_call",
              item_id: "tc-1",
              tool_name: "shell_exec",
              completed: true,
              is_error: true,
              output: { stderr: "exit code 1", stdout: "" },
            },
          ],
        },
      ],
      pending_approvals: [],
    }) as unknown as Parameters<typeof computeSparkyRadar>[0];

  const staleRadar = computeSparkyRadar(makeSnapshot(staleIso), new Set(), undefined, {}, now);
  assert.equal(staleRadar.errorCount, 0);
  assert.equal(staleRadar.mood, "idle");

  const freshRadar = computeSparkyRadar(makeSnapshot(freshIso), new Set(), undefined, {}, now);
  assert.equal(freshRadar.errorCount, 1);
  assert.equal(freshRadar.mood, "alert");

  const dismissedRadar = computeSparkyRadar(
    makeSnapshot(freshIso),
    new Set(),
    undefined,
    { "t-err": freshIso },
    now,
  );
  assert.equal(dismissedRadar.errorCount, 0);
  assert.equal(dismissedRadar.mood, "idle");
});

test("computeSparkyRadar tracks Team Mode threads and active subagent workers", () => {
  const now = Date.parse("2026-12-14T15:00:00Z");
  const snap = {
    threads: [
      {
        summary: {
          thread_id: "t-team",
          title: "GardenEngine Parity",
          updated_at: new Date(now - 5_000).toISOString(),
          turn_count: 2,
        },
        active_turn_id: null,
        team_mode: true,
        items: [],
      },
    ],
    pending_approvals: [],
    tasks: [
      {
        id: "swarm-t-team-exp-1",
        thread_id: "t-team",
        title: "explorer: exp-1",
        current_action: "Running grep_search",
        agent: "exp-1",
        role: "explorer",
        status: "running",
        updated_at: new Date(now).toISOString(),
      },
      {
        id: "swarm-t-team-imp-1",
        thread_id: "t-team",
        title: "implementer: imp-1",
        current_action: "Updated combat hook",
        agent: "imp-1",
        role: "implementer",
        status: "done",
        updated_at: new Date(now).toISOString(),
      },
    ],
  } as unknown as Parameters<typeof computeSparkyRadar>[0];

  const radar = computeSparkyRadar(snap, new Set(), undefined, {}, now);
  assert.equal(radar.teamThreadCount, 1);
  assert.equal(radar.activeWorkerCount, 1);
  assert.equal(radar.runningCount, 1);
  assert.equal(radar.mood, "monitoring");
  assert.ok(/1 subagent active/.test(radar.statusLine));
  assert.equal(radar.entries[0]?.teamMode, true);
  assert.equal(radar.entries[0]?.activeWorkers.length, 1);
  assert.equal(radar.entries[0]?.completedWorkerCount, 1);
  assert.ok(/Team · 1 worker/.test(radar.entries[0]?.detail ?? ""));
});
