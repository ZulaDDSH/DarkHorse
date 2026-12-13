import assert from "node:assert/strict";
import test from "node:test";
import type { GraphSnapshot } from "../../../lib/types.ts";
import { parseMemoryCitations, splitTextWithCitations } from "../citations.ts";
import { computeLayout, lerpPoint } from "../layouts.ts";

function sampleSnapshot(): GraphSnapshot {
  return {
    projects: [
      { id: "proj-a", name: "Alpha", note_count: 2 },
      { id: "proj-b", name: "Beta", note_count: 1 },
    ],
    nodes: [
      {
        id: "n-old",
        title: "Old Foundation",
        project_id: "proj-a",
        project_name: "Alpha",
        topic: "architecture",
        kind: "decision",
        created_at: "2026-01-01T00:00:00Z",
        link_count: 1,
        pinned: true,
      },
      {
        id: "n-new",
        title: "New Revision",
        project_id: "proj-a",
        project_name: "Alpha",
        topic: "architecture",
        kind: "decision",
        created_at: "2026-12-01T00:00:00Z",
        link_count: 1,
        pinned: false,
      },
      {
        id: "n-beta",
        title: "Beta Note",
        project_id: "proj-b",
        project_name: "Beta",
        topic: "ui",
        kind: "note",
        created_at: "2026-06-01T00:00:00Z",
        link_count: 0,
        pinned: false,
      },
      {
        id: "n-inbox",
        title: "Unlinked Inbox",
        project_id: null,
        project_name: null,
        topic: null,
        kind: "voice",
        created_at: "2026-09-01T00:00:00Z",
        link_count: 0,
        pinned: false,
      },
    ],
    edges: [
      { src_id: "n-new", dst_id: "n-old", kind: "supersedes", weight: 1.0 },
    ],
  };
}

test("clusters layout places unlinked inbox nodes on outer orbital ring", () => {
  const snap = sampleSnapshot();
  const layout = computeLayout(snap, "clusters", 1000, 800);
  const cx = 500;
  const cy = 400;
  const inboxPos = layout.positions["n-inbox"];
  assert.ok(inboxPos);
  const inboxDist = Math.hypot(inboxPos.x - cx, inboxPos.y - cy);
  const orbitRadius = layout.orbitRadius;
  assert.ok(orbitRadius !== undefined);
  assert.ok(Math.abs(inboxDist - orbitRadius) < 1.5);

  const oldPos = layout.positions["n-old"];
  const oldDist = Math.hypot(oldPos.x - cx, oldPos.y - cy);
  assert.ok(oldDist < inboxDist);
});

test("folders layout groups nodes into labeled project regions", () => {
  const snap = sampleSnapshot();
  const layout = computeLayout(snap, "folders", 1200, 800);
  assert.equal(Object.keys(layout.positions).length, 4);
  assert.ok(layout.labels.some((l) => l.label.startsWith("Alpha")));
  assert.ok(layout.labels.some((l) => l.label.startsWith("Beta")));
  assert.ok(layout.labels.some((l) => l.label.startsWith("Inbox")));
});

test("timeline layout orders nodes chronologically along X and separates project swimlanes on Y", () => {
  const snap = sampleSnapshot();
  const layout = computeLayout(snap, "timeline", 1000, 600);
  assert.ok(layout.positions["n-old"].x < layout.positions["n-beta"].x);
  assert.ok(layout.positions["n-beta"].x < layout.positions["n-new"].x);
  assert.notEqual(
    Math.round(layout.positions["n-old"].y / 50),
    Math.round(layout.positions["n-beta"].y / 50),
  );
});

test("wheel layout places older foundational notes closer to center than newer notes", () => {
  const snap = sampleSnapshot();
  const layout = computeLayout(snap, "wheel", 1000, 800);
  const cx = 500;
  const cy = 400;
  const oldR = Math.hypot(layout.positions["n-old"].x - cx, layout.positions["n-old"].y - cy);
  const newR = Math.hypot(layout.positions["n-new"].x - cx, layout.positions["n-new"].y - cy);
  assert.ok(oldR < newR);
});

test("lerpPoint interpolates coordinates smoothly", () => {
  const mid = lerpPoint({ x: 10, y: 20 }, { x: 30, y: 60 }, 0.5);
  assert.deepEqual(mid, { x: 20, y: 40 });
});

test("parseMemoryCitations and splitTextWithCitations extract bracket citation chips", () => {
  const text =
    "Use Canvas 2D [canvas-choice | Canvas Decision | 2026-12-13] and see [proto-v2 | Protocol Framing].";
  const parsed = parseMemoryCitations(text);
  assert.equal(parsed.length, 2);
  assert.equal(parsed[0].noteId, "canvas-choice");
  assert.equal(parsed[0].title, "Canvas Decision");
  assert.equal(parsed[0].date, "2026-12-13");
  assert.equal(parsed[1].noteId, "proto-v2");
  assert.equal(parsed[1].date, undefined);

  const segments = splitTextWithCitations(text);
  assert.equal(segments.filter((s) => s.kind === "citation").length, 2);
});
