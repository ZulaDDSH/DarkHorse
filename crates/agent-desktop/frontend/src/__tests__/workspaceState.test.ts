import { beforeEach, describe, expect, it } from "vitest";
import {
  DEFAULT_APP_SETTINGS,
  createDefaultWorkspaceState,
  loadWorkspaceState,
  saveWorkspaceState,
} from "../lib/workspaceState";

const STORAGE_KEY = "darkhorse.studio.workspace.v1";

describe("workspaceState save/load/restore", () => {
  beforeEach(() => {
    window.localStorage.clear();
  });

  it("returns defaults when nothing is stored", () => {
    const loaded = loadWorkspaceState();
    expect(loaded).toEqual(createDefaultWorkspaceState());
    expect(loaded.activeView).toBe("swarm");
    expect(loaded.selectedProjectId).toBeNull();
    expect(loaded.settings).toEqual(DEFAULT_APP_SETTINGS);
  });

  it("round-trips saved selection, drafts, tabs, and settings", () => {
    const state = createDefaultWorkspaceState();
    state.activeView = "connectors";
    state.selectedProjectId = "proj-1";
    state.selectedSessionId = "sess-1";
    state.selectedThreadId = "thread-1";
    state.openTabs = ["thread-1", "thread-2"];
    state.draftsByThread = { "thread-1": "hello draft" };
    state.settings = {
      ...DEFAULT_APP_SETTINGS,
      default_model: "gpt-4.1",
      mute: true,
      chat_virtualize_threshold: 99,
    };
    saveWorkspaceState(state);
    expect(window.localStorage.getItem(STORAGE_KEY)).toContain("proj-1");
    const loaded = loadWorkspaceState();
    expect(loaded.activeView).toBe("connectors");
    expect(loaded.selectedProjectId).toBe("proj-1");
    expect(loaded.selectedSessionId).toBe("sess-1");
    expect(loaded.selectedThreadId).toBe("thread-1");
    expect(loaded.openTabs).toEqual(["thread-1", "thread-2"]);
    expect(loaded.draftsByThread).toEqual({ "thread-1": "hello draft" });
    expect(loaded.settings.default_model).toBe("gpt-4.1");
    expect(loaded.settings.mute).toBe(true);
    expect(loaded.settings.chat_virtualize_threshold).toBe(99);
  });

  it("restores defaults for selection when restore on launch is disabled", () => {
    const state = createDefaultWorkspaceState();
    state.activeView = "chat";
    state.selectedProjectId = "proj-9";
    state.selectedThreadId = "thread-9";
    state.openTabs = ["thread-9"];
    state.draftsByThread = { "thread-9": "draft" };
    state.settings = {
      ...DEFAULT_APP_SETTINGS,
      restore_workspace_on_launch: false,
      default_model: "o3",
    };
    saveWorkspaceState(state);
    const loaded = loadWorkspaceState();
    expect(loaded.activeView).toBe("swarm");
    expect(loaded.selectedProjectId).toBeNull();
    expect(loaded.selectedThreadId).toBeNull();
    expect(loaded.openTabs).toEqual([]);
    expect(loaded.draftsByThread).toEqual({});
    expect(loaded.settings.restore_workspace_on_launch).toBe(false);
    expect(loaded.settings.default_model).toBe("o3");
  });

  it("falls back to the default view for an unknown stored view", () => {
    window.localStorage.setItem(
      STORAGE_KEY,
      JSON.stringify({
        version: 1,
        activeView: "not-a-real-view",
        selectedProjectId: "proj-2",
        settings: { ...DEFAULT_APP_SETTINGS },
      }),
    );
    const loaded = loadWorkspaceState();
    expect(loaded.activeView).toBe("swarm");
    expect(loaded.selectedProjectId).toBe("proj-2");
  });

  it("merges partial stored settings over defaults", () => {
    window.localStorage.setItem(
      STORAGE_KEY,
      JSON.stringify({
        version: 1,
        activeView: "settings",
        settings: { default_model: "gemini-2.5-pro", mute: true },
      }),
    );
    const loaded = loadWorkspaceState();
    expect(loaded.settings.default_model).toBe("gemini-2.5-pro");
    expect(loaded.settings.mute).toBe(true);
    expect(loaded.settings.harness_ws_url).toBe(DEFAULT_APP_SETTINGS.harness_ws_url);
    expect(loaded.settings.allow_mid_turn_model_switch).toBe(
      DEFAULT_APP_SETTINGS.allow_mid_turn_model_switch,
    );
  });

  it("sanitizes open tabs and drafts on load", () => {
    window.localStorage.setItem(
      STORAGE_KEY,
      JSON.stringify({
        version: 1,
        activeView: "chat",
        selectedProjectId: null,
        selectedSessionId: null,
        selectedThreadId: null,
        openTabs: ["t1", "t1", "", "t2", 42, null],
        draftsByThread: { a: "keep", b: "", c: 42, d: "also keep" },
        settings: { ...DEFAULT_APP_SETTINGS },
      }),
    );
    const loaded = loadWorkspaceState();
    expect(loaded.openTabs).toEqual(["t1", "t2"]);
    expect(loaded.draftsByThread).toEqual({ a: "keep", d: "also keep" });
  });

  it("returns defaults for corrupt JSON", () => {
    window.localStorage.setItem(STORAGE_KEY, "{not valid json");
    expect(loadWorkspaceState()).toEqual(createDefaultWorkspaceState());
  });

  it("coerces non-string selection ids to null", () => {
    window.localStorage.setItem(
      STORAGE_KEY,
      JSON.stringify({
        version: 1,
        activeView: "diffs",
        selectedProjectId: 123,
        selectedSessionId: {},
        selectedThreadId: true,
        openTabs: "not-an-array",
        draftsByThread: ["nope"],
        settings: { ...DEFAULT_APP_SETTINGS },
      }),
    );
    const loaded = loadWorkspaceState();
    expect(loaded.selectedProjectId).toBeNull();
    expect(loaded.selectedSessionId).toBeNull();
    expect(loaded.selectedThreadId).toBeNull();
    expect(loaded.openTabs).toEqual([]);
    expect(loaded.draftsByThread).toEqual({});
  });
});
