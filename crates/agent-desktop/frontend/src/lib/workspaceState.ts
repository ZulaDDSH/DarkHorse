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

export const AUTO_CONTEXT_LEVEL_TOKENS: Record<AppSettingsState["auto_context_level"], number> = {
  compact: 32_000,
  balanced: 100_000,
  deep: 160_000,
  max: 200_000,
};

export const AUTO_CONTEXT_LEVEL_OPTIONS: { value: AppSettingsState["auto_context_level"]; label: string }[] = [
  { value: "compact", label: "Compact · 32k" },
  { value: "balanced", label: "Balanced · 100k" },
  { value: "deep", label: "Deep · 160k" },
  { value: "max", label: "Max · 200k" },
];

export function autoContextTokensForLevel(level: AppSettingsState["auto_context_level"] | string | undefined | null): number {
  return AUTO_CONTEXT_LEVEL_TOKENS[level as AppSettingsState["auto_context_level"]] ?? AUTO_CONTEXT_LEVEL_TOKENS.balanced;
}

export function sanitizeAutoContextLevel(raw: unknown): AppSettingsState["auto_context_level"] {
  return raw === "compact" || raw === "balanced" || raw === "deep" || raw === "max" ? raw : "balanced";
}

export function sanitizeAutoCompactThreshold(raw: unknown): number {
  const parsed = typeof raw === "number" ? raw : Number(raw);
  if (!Number.isFinite(parsed)) return 80;
  return Math.min(95, Math.max(50, Math.round(parsed)));
}

export const DEFAULT_APP_SETTINGS: AppSettingsState = {
  default_model: "",
  auto_context_level: "balanced",
  auto_compact_threshold_pct: 80,
  allow_mid_turn_model_switch: true,
  prompt_cache_static_pinned_only: true,
  auto_resume_mid_stream_turns: true,
  block_auto_rerun_mutating_tools: true,
  restore_workspace_on_launch: true,
  git_commit_user_only: true,
  fork_copy_full_prefix: true,
  fork_show_tree_in_sidebar: true,
  mcp_auto_connect_on_startup: true,
  chat_virtualize_threshold: 40,
  chat_show_jump_pills: true,
  mute: false,
  harness_ws_url: "ws://127.0.0.1:7878/ws",
  swarm_max_concurrency: 4,
  swarm_max_steps_per_agent: 32,
  swarm_max_total_tokens: 400_000,
  swarm_timeout_seconds: 600,
  swarm_auto_submodels: true,
  swarm_default_team_mode: false,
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
    const legacyPlaceholders = new Set([
      "claude-sonnet-4-20250514",
      "claude-sonnet-4",
      "gpt-4o",
      "gpt-5",
    ]);
    if (
      legacyPlaceholders.has(mergedSettings.default_model.trim()) ||
      /^m-[0-9a-f]{6,}$/i.test(mergedSettings.default_model.trim())
    ) {
      mergedSettings.default_model = "";
    }
    mergedSettings.auto_context_level = sanitizeAutoContextLevel(mergedSettings.auto_context_level);
    mergedSettings.auto_compact_threshold_pct = sanitizeAutoCompactThreshold(mergedSettings.auto_compact_threshold_pct);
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
