import { describe, expect, it } from "vitest";
import { SETTINGS_REGISTRY, filterSettings } from "../lib/settingsRegistry";

function ids(query: string, section: Parameters<typeof filterSettings>[2] = "All"): string[] {
  return filterSettings(SETTINGS_REGISTRY, query, section).map((item) => item.id);
}

describe("settingsRegistry search filtering", () => {
  it("returns every item for an empty query", () => {
    expect(filterSettings(SETTINGS_REGISTRY, "")).toHaveLength(SETTINGS_REGISTRY.length);
    expect(filterSettings(SETTINGS_REGISTRY, "   ")).toHaveLength(SETTINGS_REGISTRY.length);
  });

  it("matches by title", () => {
    expect(ids("Mute Interface")).toEqual(["mute"]);
    expect(ids("default active model")).toEqual(["default-model"]);
  });

  it("matches the mute keyword alias", () => {
    expect(ids("mute")).toContain("mute");
    expect(ids("silence")).toContain("mute");
    expect(ids("volume")).toContain("mute");
  });

  it("matches the cache keyword alias", () => {
    expect(ids("cache")).toContain("prompt-cache-static-pinned");
    expect(ids("kv cache")).toContain("prompt-cache-static-pinned");
  });

  it("matches the fork keyword alias", () => {
    expect(ids("fork")).toEqual(
      expect.arrayContaining(["fork-copy-full-prefix", "fork-tree-sidebar"]),
    );
    expect(ids("fork")).toHaveLength(2);
  });

  it("matches the mcp keyword alias", () => {
    expect(ids("mcp")).toContain("mcp-auto-connect");
    expect(ids("mcp")).toContain("harness-ws-url");
  });

  it("matches the resume keyword alias", () => {
    expect(ids("resume")).toEqual(
      expect.arrayContaining([
        "auto-resume-mid-stream",
        "block-auto-rerun-tools",
        "restore-workspace-ui",
      ]),
    );
  });

  it("matches by description text", () => {
    expect(ids("deterministically sorted")).toEqual(["prompt-cache-static-pinned"]);
    expect(ids("byte-for-byte")).toEqual(["fork-copy-full-prefix"]);
  });

  it("requires every token to match", () => {
    expect(ids("fork sidebar")).toEqual(["fork-tree-sidebar"]);
    expect(ids("fork nonexistenttoken")).toEqual([]);
  });

  it("is case insensitive", () => {
    expect(ids("MUTE")).toContain("mute");
    expect(ids("Cache")).toContain("prompt-cache-static-pinned");
    expect(ids("McP")).toContain("mcp-auto-connect");
  });

  it("respects the section filter", () => {
    expect(ids("fork", "Conversations & Forking")).toHaveLength(2);
    expect(ids("fork", "Models & Cache")).toEqual([]);
    expect(ids("", "Connectors & MCP")).toEqual(["mcp-auto-connect", "harness-ws-url"]);
  });

  it("returns no results for an unknown query", () => {
    expect(ids("zzqqxxnope")).toEqual([]);
  });
});
