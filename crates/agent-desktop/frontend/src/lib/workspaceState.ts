import type { AppSettingsState, StudioViewId } from "./types";

const STORAGE_KEY = "darkhorse.studio.workspace.v1";

export interface PersistedWorkspaceState {
  version: 1;
  activeView: StudioViewId;
  selectedProjectId: string | null;
  selectedSessionId: string | null;
  selectedThreadId: string | null;
  openTabs: string[];
  draftsByThread: Record<string, string>;
  settings: AppSettingsState;
}

export const DEFAULT_APP_SETTINGS: AppSettingsState = {
  default_model: "claude-sonnet-4-20250514",
  allow_mid_turn_model_switch: true,
  prompt_cache_static_pinned_only: true,
  auto_resume_mid_stream_turns: true,
  block_auto_rerun_mutating_tools: true,
  restore_workspace_on_launch: true,
  fork_copy_full_prefix: true,
  fork_show_tree_in_sidebar: true,
  mcp_auto_connect_on_startup: true,
  chat_virtualize_threshold: 40,
  chat_show_jump_pills: true,
  mute: false,
  harness_ws_url: "ws://127.0.0.1:7878/ws",
};

const VALID_VIEWS: ReadonlySet<StudioViewId> = new Set([
  "chat",
  "swarm",
  "diffs",
  "approvals",
  "connectors",
  "settings",
]);

export function createDefaultWorkspaceState(): PersistedWorkspaceState {
  return {
    version: 1,
    activeView: "swarm",
    selectedProjectId: null,
    selectedSessionId: null,
    selectedThreadId: null,
    openTabs: [],
    draftsByThread: {},
    settings: { ...DEFAULT_APP_SETTINGS },
  };
}

function sanitizeOpenTabs(raw: unknown): string[] {
  if (!Array.isArray(raw)) return [];
  const seen = new Set<string>();
  const result: string[] = [];
  for (const entry of raw) {
    if (typeof entry === "string" && entry.length > 0 && !seen.has(entry)) {
      seen.add(entry);
      result.push(entry);
    }
  }
  return result;
}

function sanitizeDrafts(raw: unknown): Record<string, string> {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return {};
  const result: Record<string, string> = {};
  for (const [k, v] of Object.entries(raw as Record<string, unknown>)) {
    if (typeof v === "string" && v.length > 0) {
      result[k] = v;
    }
  }
  return result;
}

export function loadWorkspaceState(): PersistedWorkspaceState {
  const defaults = createDefaultWorkspaceState();
  if (typeof window === "undefined" || !window.localStorage) {
    return defaults;
  }
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY);
    if (!raw) return defaults;
    const parsed = JSON.parse(raw) as Partial<PersistedWorkspaceState>;
    const mergedSettings: AppSettingsState = {
      ...DEFAULT_APP_SETTINGS,
      ...(parsed.settings && typeof parsed.settings === "object" ? parsed.settings : {}),
    };
    if (!mergedSettings.restore_workspace_on_launch) {
      return {
        ...defaults,
        settings: mergedSettings,
      };
    }
    const activeView: StudioViewId =
      typeof parsed.activeView === "string" &&
      VALID_VIEWS.has(parsed.activeView as StudioViewId)
        ? (parsed.activeView as StudioViewId)
        : defaults.activeView;

    return {
      version: 1,
      activeView,
      selectedProjectId:
        typeof parsed.selectedProjectId === "string" ? parsed.selectedProjectId : null,
      selectedSessionId:
        typeof parsed.selectedSessionId === "string" ? parsed.selectedSessionId : null,
      selectedThreadId:
        typeof parsed.selectedThreadId === "string" ? parsed.selectedThreadId : null,
      openTabs: sanitizeOpenTabs(parsed.openTabs),
      draftsByThread: sanitizeDrafts(parsed.draftsByThread),
      settings: mergedSettings,
    };
  } catch {
    return defaults;
  }
}

export function saveWorkspaceState(state: PersistedWorkspaceState): void {
  if (typeof window === "undefined" || !window.localStorage) return;
  try {
    window.localStorage.setItem(STORAGE_KEY, JSON.stringify(state));
  } catch {
    // Ignore storage quota / private mode failures
  }
}
