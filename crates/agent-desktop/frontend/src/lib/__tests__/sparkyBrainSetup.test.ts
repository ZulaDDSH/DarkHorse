import assert from "node:assert/strict";
import test from "node:test";
import {
  detectSparkyBrainCommand,
  formatFriendlyModelName,
  matchAvailableModel,
} from "../sparkyBrainSetup.ts";

const sampleModels = [
  "claude-haiku-4-5",
  "claude-sonnet-4-6",
  "gpt-4o",
  "gemini-3.5-flash-lite",
  "gemini-3.5-pro",
  "groq/llama-3.3-70b-versatile",
  "openrouter/free",
];

test("detectSparkyBrainCommand matches connected models from natural language requests", () => {
  assert.deepEqual(detectSparkyBrainCommand("switch to gemini flash", sampleModels), {
    kind: "switch_model",
    model: "gemini-3.5-flash-lite",
  });
  assert.deepEqual(detectSparkyBrainCommand("Sparky, use claude haiku", sampleModels), {
    kind: "switch_model",
    model: "claude-haiku-4-5",
  });
  assert.deepEqual(detectSparkyBrainCommand("change your model to gpt-4o", sampleModels), {
    kind: "switch_model",
    model: "gpt-4o",
  });
  assert.deepEqual(detectSparkyBrainCommand("switch to groq llama", sampleModels), {
    kind: "switch_model",
    model: "groq/llama-3.3-70b-versatile",
  });
});

test("detectSparkyBrainCommand opens Google AI Studio walkthrough when Gemini is requested but not connected", () => {
  const modelsWithoutGemini = ["claude-sonnet-4-6", "gpt-4o"];
  assert.deepEqual(
    detectSparkyBrainCommand("switch to google ai studio", modelsWithoutGemini),
    {
      kind: "open_setup",
      preferredPath: "google_ai_studio",
    },
  );
  assert.deepEqual(detectSparkyBrainCommand("set up google ai studio for sparky", []), {
    kind: "open_setup",
    preferredPath: "google_ai_studio",
  });
});

test("detectSparkyBrainCommand opens setup menu when user asks to change Sparky's brain", () => {
  assert.deepEqual(detectSparkyBrainCommand("change your brain", sampleModels), {
    kind: "open_setup",
    preferredPath: "choose",
  });
});

test("detectSparkyBrainCommand does not hijack normal git, UI, or coding prompts", () => {
  assert.equal(detectSparkyBrainCommand("switch to main branch", sampleModels), null);
  assert.equal(detectSparkyBrainCommand("switch git worktree to dev", sampleModels), null);
  assert.equal(
    detectSparkyBrainCommand("summarize what all active chats are doing", sampleModels),
    null,
  );
  assert.equal(detectSparkyBrainCommand("use strict mode in tsconfig", sampleModels), null);
});

test("matchAvailableModel prefers gemini-3.5-flash-lite when user says gemini", () => {
  assert.equal(
    matchAvailableModel("gemini", ["gemini-3.5-pro", "gemini-3.5-flash-lite"]),
    "gemini-3.5-flash-lite",
  );
});

test("formatFriendlyModelName formats friendly spoken model names", () => {
  assert.equal(formatFriendlyModelName("gemini-3.5-flash-lite"), "Gemini 3.5 Flash Lite");
  assert.equal(
    formatFriendlyModelName("groq/llama-3.3-70b-versatile"),
    "Llama 3.3 70b Versatile",
  );
});
