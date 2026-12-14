import assert from "node:assert/strict";
import test from "node:test";
import { sanitizeEntityMeta } from "../entityMeta.ts";

test("sanitizeEntityMeta preserves pinned, unread, archived, and deleted flags", () => {
  const parsed = sanitizeEntityMeta({
    customName: "  GardenTools  ",
    pinned: true,
    pinnedAt: "2026-12-13T18:55:00Z",
    unread: true,
    archived: false,
    deleted: true,
  });
  assert.deepEqual(parsed, {
    customName: "GardenTools",
    pinned: true,
    pinnedAt: "2026-12-13T18:55:00Z",
    unread: true,
    deleted: true,
  });
});

test("sanitizeEntityMeta drops false/invalid pin and unread fields", () => {
  const parsed = sanitizeEntityMeta({
    pinned: false,
    pinnedAt: "2026-12-13T18:55:00Z",
    unread: "yes",
    deleted: 0,
  });
  assert.equal(parsed, undefined);
});
