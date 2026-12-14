import assert from "node:assert/strict";
import test from "node:test";
import {
  countConnectedAccounts,
  createDefaultOnboardingState,
  isProviderConnected,
  onboardingProviderKey,
  sanitizeOnboardingState,
} from "../onboarding.ts";
import type { ConnectorStatus } from "../types.ts";

test("sanitizeOnboardingState returns defaults for invalid input", () => {
  assert.deepEqual(sanitizeOnboardingState(null), createDefaultOnboardingState());
  assert.deepEqual(sanitizeOnboardingState("bad"), createDefaultOnboardingState());
  assert.deepEqual(sanitizeOnboardingState([]), createDefaultOnboardingState());
});

test("sanitizeOnboardingState preserves valid completed state and drops orphan skipped flag", () => {
  const completed = sanitizeOnboardingState({
    version: 1,
    completed: true,
    skipped: true,
    completedAt: "2026-12-14T00:00:00.000Z",
  });
  assert.equal(completed.completed, true);
  assert.equal(completed.skipped, true);
  assert.equal(completed.completedAt, "2026-12-14T00:00:00.000Z");

  const orphan = sanitizeOnboardingState({
    version: 1,
    completed: false,
    skipped: true,
    completedAt: "2026-12-14T00:00:00.000Z",
  });
  assert.equal(orphan.completed, false);
  assert.equal(orphan.skipped, false);
  assert.equal(orphan.completedAt, null);
});

test("isProviderConnected and countConnectedAccounts deduplicate providers and check nested accounts", () => {
  const connectors: ConnectorStatus[] = [
    { provider: { kind: "anthropic" }, auth_mode: "o_auth", connected: true },
    {
      provider: { kind: "open_ai" },
      auth_mode: "api_key",
      connected: false,
      accounts: [
        {
          id: "acc-1",
          label: "Work",
          auth_mode: "api_key",
          active: true,
        },
      ],
    },
    { provider: { kind: "custom", name: "Freebuff" }, auth_mode: "cli", connected: false },
    { provider: { kind: "custom", name: "github-mcp" }, auth_mode: "cli", connected: true },
    { provider: { kind: "custom", name: "github" }, auth_mode: "cli", connected: true },
  ];

  assert.equal(onboardingProviderKey({ kind: "custom", name: "github-mcp" }), "custom:github");
  assert.equal(isProviderConnected(connectors, { kind: "anthropic" }), true);
  assert.equal(isProviderConnected(connectors, { kind: "open_ai" }), true);
  assert.equal(isProviderConnected(connectors, { kind: "custom", name: "freebuff" }), false);
  assert.equal(countConnectedAccounts(connectors), 3);
});
