import assert from "node:assert/strict";
import test from "node:test";
import { parseSlashInput } from "../slashCommands.ts";

test("parseSlashInput handles leading slash commands", () => {
  assert.deepEqual(parseSlashInput("/swarm fix all failing tests"), {
    command: "/swarm",
    args: "fix all failing tests",
  });
  assert.deepEqual(parseSlashInput("/help"), {
    command: "/help",
    args: "",
  });
});

test("parseSlashInput detects inline known slash commands like 'use /swarm ...'", () => {
  assert.deepEqual(parseSlashInput("use /swarm to get this work done faster"), {
    command: "/swarm",
    args: "use to get this work done faster",
  });
  assert.deepEqual(parseSlashInput("please run /review on auth"), {
    command: "/review",
    args: "please run on auth",
  });
});

test("parseSlashInput ignores file paths and unknown slash tokens", () => {
  assert.equal(parseSlashInput("check src/components/App.tsx for bugs"), null);
  assert.equal(parseSlashInput("look at /notacommand in this sentence"), null);
});
