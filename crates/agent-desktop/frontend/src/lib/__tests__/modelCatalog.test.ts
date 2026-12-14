import assert from "node:assert/strict";
import test from "node:test";
import {
  buildLiveModelsByProvider,
  mergeProviderModelsCache,
  resolveAvailableModels,
  type ConnectorCatalogEntry,
} from "../modelCatalog.ts";

function makeConnector(
  provider: ConnectorCatalogEntry["provider"],
  overrides: Partial<ConnectorCatalogEntry> = {},
): ConnectorCatalogEntry {
  return {
    provider,
    connected: true,
    model: null,
    available_models: [],
    ...overrides,
  };
}

test("keeps connected Freebuff visible when stored model and live list only contain opaque digests", () => {
  const connectors: ConnectorCatalogEntry[] = [
    makeConnector({ kind: "anthropic" }, { available_models: ["claude-opus-4-6"] }),
    makeConnector(
      { kind: "custom", name: "freebuff" },
      { model: "m-096e75164d", available_models: ["m-096e75164d"] },
    ),
  ];

  const live = buildLiveModelsByProvider(connectors);
  assert.deepEqual(live["custom:freebuff"], []);

  const available = resolveAvailableModels(connectors, live, {});
  assert.ok(available.includes("claude-opus-4-6"));
  assert.ok(available.includes("freebuff/default"));
  assert.ok(!available.includes("m-096e75164d"));
});

test("does not wipe cached provider models when a transient live fetch returns empty", () => {
  const prevCache = {
    "custom:freebuff": ["freebuff/DeepSeek V4.1 Flash", "freebuff/default"],
  };
  const { next, changed } = mergeProviderModelsCache(prevCache, {
    "custom:freebuff": [],
  });
  assert.equal(changed, false);
  assert.deepEqual(next["custom:freebuff"], prevCache["custom:freebuff"]);

  const connectors: ConnectorCatalogEntry[] = [
    makeConnector({ kind: "custom", name: "freebuff" }, { available_models: [] }),
  ];
  const available = resolveAvailableModels(connectors, { "custom:freebuff": [] }, next);
  assert.deepEqual(available, ["freebuff/DeepSeek V4.1 Flash", "freebuff/default"]);
});

test("excludes disconnected providers and non-LLM connectors like github", () => {
  const connectors: ConnectorCatalogEntry[] = [
    makeConnector({ kind: "custom", name: "freebuff" }, { connected: false }),
    makeConnector({ kind: "custom", name: "github" }, { connected: true }),
    makeConnector({ kind: "openai" }, { connected: true, available_models: ["gpt-5.3-codex"] }),
  ];

  const live = buildLiveModelsByProvider(connectors);
  const available = resolveAvailableModels(connectors, live, {
    "custom:freebuff": ["freebuff/default"],
  });
  assert.deepEqual(available, ["gpt-5.3-codex"]);
});

test("normalizes unprefixed Freebuff and OpenCode model IDs", () => {
  const connectors: ConnectorCatalogEntry[] = [
    makeConnector({ kind: "custom", name: "freebuff" }, { available_models: ["Flint 1.1"] }),
    makeConnector({ kind: "custom", name: "opencode" }, { available_models: ["big-pickle"] }),
  ];

  const live = buildLiveModelsByProvider(connectors);
  assert.deepEqual(live["custom:freebuff"], ["freebuff/Flint 1.1"]);
  assert.deepEqual(live["custom:opencode"], ["opencode/big-pickle"]);
});
