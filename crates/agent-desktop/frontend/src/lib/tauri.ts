import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import {
  DEFAULT_SPARKY_VOICE_PREFS,
  FALLBACK_NEURAL_VOICES,
  type AntigravitySessionAlert,
  type AntigravitySessionSummary,
  type LocalVoicePackProgress,
  type SparkyInboxEntry,
  type SparkyPersonaFile,
  type SparkySynthesizedAudio,
  type SparkyTranscribedSpeech,
  type SparkyVoicePreferences,
  type SparkyVoiceStatus,
  type VoiceDescriptor,
} from "./sparkyVoice";
import {
  DEFAULT_UPDATE_PREFERENCES,
  type UpdateCheckResult,
  type UpdatePreferences,
  type UpdateProgressEvent,
  type UpdateStateSnapshot,
} from "./updater";
import { loadContextWindowPrefs, withContextWindow } from "./contextWindow";
import type {
  BrowserTab,
  BrowserTabList,
  BrowserViewportBounds,
  Commitment,
  CommitmentAction,
  CommitmentStatus,
  DesktopConfig,
  GraphSnapshot,
  HealthResponse,
  JsonRpcError,
  JsonRpcResponse,
  MemoryAskResult,
  MemoryEntry,
  MemoryKind,
  MemoryOrganizeResult,
  MemoryScope,
  MemorySearchHit,
  MemoryVoiceIngestResult,
  PluginInstallResult,
  PluginKind,
  PluginListAvailableResult,
  PluginListInstalledResult,
  PluginRegistrySyncResult,
  PluginSetEnabledResult,
  PluginUninstallResult,
  StudioSnapshot,
  ThreadInfo,
  ThreadRewindResult,
  WorkspaceDiffFile,
} from "./types";

export const HARNESS_EVENT_CHANNEL = "harness-event";
export const HARNESS_PATCH_CHANNEL = "harness-patch";
export const BOARD_UPDATED_CHANNEL = "board-updated";

export type DesktopPatch =
  | {
      kind: "append_delta";
      thread_id: string;
      turn_id: string;
      item_id: string;
      delta: string;
    }
  | {
      kind: "tool_chunk";
      thread_id: string;
      item_id: string;
      tail: string;
    };

declare global {
  interface Window {
    __TAURI_INTERNALS__?: unknown;
  }
}

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && typeof window.__TAURI_INTERNALS__ !== "undefined";
}

export function createOfflineSnapshot(reason?: string): StudioSnapshot {
  return {
    harness_url: "ws://127.0.0.1:7878/ws",
    harness_connected: false,
    harness_status: "disconnected",
    last_error:
      reason ??
      "Running outside Tauri desktop runtime — launch darkhorse-desktop to connect to agent-harness.",
    workspace: null,
    goal: {
      title: "DarkHorse Studio",
      subtitle:
        "Connect to agent-harness to stream live projects, sessions, threads, swarm tasks, diffs, and approvals.",
    },
    threads: [],
    tasks: [],
    board_messages: [],
    members: [],
    pending_approvals: [],
    connectors: [
      {
        provider: { kind: "anthropic" },
        auth_mode: "o_auth",
        connected: false,
        error: "Harness offline — cannot query connector status",
      },
      {
        provider: { kind: "open_ai" },
        auth_mode: "api_key",
        connected: false,
        error: "Harness offline — cannot query connector status",
      },
      {
        provider: { kind: "open_ai_compatible" },
        auth_mode: "api_key",
        connected: false,
        error: "Harness offline — cannot query connector status",
      },
      {
        provider: { kind: "custom", name: "github" },
        auth_mode: "cli",
        connected: false,
        error: "Harness offline — cannot query connector status",
      },
    ],
    mcp_servers: [],
    diffs: [],
    plan_markdown: "",
    hierarchy: { projects: [] },
    access_mode: "workspace_write",
    model_usage: [],
  };
}

export async function getSnapshot(): Promise<StudioSnapshot> {
  if (!isTauriRuntime()) {
    return createOfflineSnapshot();
  }
  return invoke<StudioSnapshot>("get_snapshot");
}

export async function getHealth(): Promise<HealthResponse> {
  if (!isTauriRuntime()) {
    return {
      status: "offline",
      version: "0.1.0",
      harness_url: "ws://127.0.0.1:7878/ws",
      harness_connected: false,
      harness_status: "disconnected",
      last_error: "Tauri IPC unavailable in standalone browser preview",
      workspace: null,
      uptime_secs: 0,
    };
  }
  return invoke<HealthResponse>("get_health");
}

export async function getConfig(): Promise<DesktopConfig> {
  if (!isTauriRuntime()) {
    return {
      harness_url: "ws://127.0.0.1:7878/ws",
      workspace: null,
      spawn_harness: false,
    };
  }
  return invoke<DesktopConfig>("get_config");
}

export async function pickFolder(): Promise<string | null> {
  if (!isTauriRuntime()) {
    return null;
  }
  return invoke<string | null>("pick_folder");
}

export interface BackendAppLogEntry {
  id: number;
  timestamp: string;
  level: string;
  source: string;
  target: string;
  message: string;
}

export async function getAppLogs(): Promise<BackendAppLogEntry[]> {
  if (!isTauriRuntime()) {
    return [];
  }
  return invoke<BackendAppLogEntry[]>("get_app_logs");
}

export async function clearAppLogs(): Promise<void> {
  if (!isTauriRuntime()) {
    return;
  }
  await invoke<void>("clear_app_logs");
}

export async function uploadLogsGithubIssue(title: string, body: string): Promise<string> {
  if (!isTauriRuntime()) {
    throw new Error("GitHub CLI upload requires the desktop runtime.");
  }
  return invoke<string>("upload_logs_github_issue", { title, body });
}

export async function openExternalUrl(url: string): Promise<void> {
  if (!url.startsWith("https://") && !url.startsWith("http://")) {
    throw new Error("Only http:// and https:// URLs can be opened externally.");
  }
  if (!isTauriRuntime()) {
    window.open(url, "_blank", "noopener,noreferrer");
    return;
  }
  await invoke<void>("open_external_url", { url });
}

export async function sendRpc(
  method: string,
  params?: Record<string, unknown> | null,
): Promise<JsonRpcResponse> {
  if (!isTauriRuntime()) {
    throw new Error(
      `Harness Offline / Disconnected: cannot execute "${method}" in browser preview mode.`,
    );
  }
  const response = await invoke<JsonRpcResponse>("send_rpc", {
    method,
    params: withContextWindow(method, params ?? null, loadContextWindowPrefs()),
  });
  if (response.error) {
    throw new Error(response.error.message || `RPC error (${response.error.code})`);
  }
  return response;
}

export async function listenHarnessPatches(
  onPatch: (patch: DesktopPatch) => void,
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) {
    return () => {};
  }
  return listen<DesktopPatch>(HARNESS_PATCH_CHANNEL, (event) => {
    if (event.payload) {
      onPatch(event.payload);
    }
  });
}

export async function listenHarnessEvents(
  onSnapshot: (snapshot: StudioSnapshot) => void,
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) {
    return () => {};
  }
  return listen<StudioSnapshot>(HARNESS_EVENT_CHANNEL, (event) => {
    if (event.payload) {
      onSnapshot(event.payload);
    }
  });
}

export interface BoardUpdatedPayload {
  project_id: string;
  card: import("./types").BoardCard;
}

export async function listenBoardUpdates(
  onUpdate: (payload: BoardUpdatedPayload) => void,
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) {
    return () => {};
  }
  return listen<BoardUpdatedPayload>(BOARD_UPDATED_CHANNEL, (event) => {
    if (event.payload?.card) {
      onUpdate(event.payload);
    }
  });
}

export interface ThreadForkResult {
  thread?: ThreadInfo & { thread_id?: string };
  copied_frames?: number;
}

export const DIRTY_WORKSPACE_CONFLICT_CODE = -32010;

export class ThreadRewindConflictError extends Error {
  readonly conflictingFiles: string[];

  constructor(message: string, conflictingFiles: string[]) {
    super(message);
    this.name = "ThreadRewindConflictError";
    this.conflictingFiles = conflictingFiles;
  }
}

function parseRewindConflictError(err: JsonRpcError): ThreadRewindConflictError | null {
  const data = err.data as { code?: unknown; conflicting_files?: unknown } | undefined;
  const isConflict =
    err.code === DIRTY_WORKSPACE_CONFLICT_CODE ||
    data?.code === "dirty_workspace_conflict" ||
    err.message.includes("dirty_workspace_conflict");
  if (!isConflict) return null;
  const files = Array.isArray(data?.conflicting_files)
    ? data.conflicting_files.filter((f): f is string => typeof f === "string")
    : [];
  return new ThreadRewindConflictError(err.message, files);
}

export async function threadFork(params: {
  thread_id: string;
  fork_from_frame_id: string;
  title?: string;
}): Promise<ThreadForkResult | null> {
  if (!isTauriRuntime()) {
    throw new Error("Harness Offline / Disconnected: cannot fork thread in browser preview mode.");
  }
  try {
    const res = await invoke<JsonRpcResponse | ThreadForkResult>("thread_fork", {
      thread_id: params.thread_id,
      fork_from_frame_id: params.fork_from_frame_id,
      title: params.title ?? null,
    });
    if (res && "jsonrpc" in res) {
      if (res.error) throw new Error(res.error.message);
      return (res.result as ThreadForkResult) ?? null;
    }
    return (res as ThreadForkResult) ?? null;
  } catch {
    const res = await sendRpc("thread/fork", {
      thread_id: params.thread_id,
      fork_from_frame_id: params.fork_from_frame_id,
      title: params.title ?? undefined,
    });
    return (res.result as ThreadForkResult) ?? null;
  }
}

export interface ThreadSetModelResult {
  thread_id: string;
  active_model?: string | null;
  pending_model?: string | null;
  applied_immediately: boolean;
}

export async function threadSetModel(params: {
  thread_id: string;
  model: string;
}): Promise<ThreadSetModelResult | null> {
  if (!isTauriRuntime()) {
    throw new Error(
      "Harness Offline / Disconnected: cannot switch model in browser preview mode.",
    );
  }
  try {
    const res = await invoke<JsonRpcResponse | ThreadSetModelResult>("thread_set_model", params);
    if (res && "jsonrpc" in res) {
      if (res.error) throw new Error(res.error.message);
      return (res.result as ThreadSetModelResult) ?? null;
    }
    return (res as ThreadSetModelResult) ?? null;
  } catch {
    const res = await sendRpc("thread/set_model", params);
    return (res.result as ThreadSetModelResult) ?? null;
  }
}

export async function threadRewind(params: {
  thread_id: string;
  frame_id: number;
  force?: boolean;
}): Promise<ThreadRewindResult | null> {
  if (!isTauriRuntime()) {
    throw new Error("Harness Offline / Disconnected: cannot rewind thread in browser preview mode.");
  }
  const response = await invoke<JsonRpcResponse>("thread_rewind", {
    thread_id: params.thread_id,
    frame_id: params.frame_id,
    force: params.force ?? false,
  });
  if (response.error) {
    const conflict = parseRewindConflictError(response.error);
    if (conflict) throw conflict;
    throw new Error(response.error.message || `RPC error (${response.error.code})`);
  }
  return (response.result as ThreadRewindResult) ?? null;
}

export async function gitWorkspaceDiffs(workspace?: string | null): Promise<WorkspaceDiffFile[]> {
  if (!isTauriRuntime()) {
    throw new Error("Tauri desktop runtime is required to inspect live git workspace diffs.");
  }
  return invoke<WorkspaceDiffFile[]>("git_workspace_diffs", {
    workspace: workspace ?? null,
  });
}

export async function gitAcceptFile(path: string, workspace?: string | null): Promise<string> {
  if (!isTauriRuntime()) {
    throw new Error("Tauri desktop runtime is required to accept workspace diffs.");
  }
  return invoke<string>("git_accept_file", {
    workspace: workspace ?? null,
    path,
  });
}

export async function gitRevertFile(
  path: string,
  untracked: boolean,
  workspace?: string | null,
): Promise<string> {
  if (!isTauriRuntime()) {
    throw new Error("Tauri desktop runtime is required to revert workspace diffs.");
  }
  return invoke<string>("git_revert_file", {
    workspace: workspace ?? null,
    path,
    untracked,
  });
}

export interface WorktreeInfo {
  path: string;
  branch: string | null;
  head_sha: string;
  is_main: boolean;
  is_detached: boolean;
  is_prunable: boolean;
  is_locked: boolean;
  exists: boolean;
  is_dirty: boolean;
  dirty_count: number;
  dirty_files: string[];
  merged_into_main: boolean;
  category: "main" | "merged_clean" | "clean" | "dirty" | "prunable" | string;
  last_commit_subject: string;
  last_commit_age: string;
}

export interface WorktreeCleanupResult {
  removed: string[];
  failed: string[];
  pruned: boolean;
}

export async function gitWorktreeList(workspace?: string | null): Promise<WorktreeInfo[]> {
  if (!isTauriRuntime()) {
    return [];
  }
  return invoke<WorktreeInfo[]>("git_worktree_list", {
    workspace: workspace ?? null,
  });
}

export async function gitWorktreeRemove(
  path: string,
  force: boolean,
  deleteBranch: boolean,
  workspace?: string | null,
): Promise<string> {
  if (!isTauriRuntime()) {
    throw new Error("Tauri desktop runtime is required to remove git worktrees.");
  }
  return invoke<string>("git_worktree_remove", {
    workspace: workspace ?? null,
    path,
    force,
    delete_branch: deleteBranch,
  });
}

export async function gitWorktreePrune(workspace?: string | null): Promise<string> {
  if (!isTauriRuntime()) {
    throw new Error("Tauri desktop runtime is required to prune git worktrees.");
  }
  return invoke<string>("git_worktree_prune", {
    workspace: workspace ?? null,
  });
}

export async function gitWorktreeCleanupMerged(
  deleteBranches: boolean,
  workspace?: string | null,
): Promise<WorktreeCleanupResult> {
  if (!isTauriRuntime()) {
    throw new Error("Tauri desktop runtime is required to clean merged git worktrees.");
  }
  return invoke<WorktreeCleanupResult>("git_worktree_cleanup_merged", {
    workspace: workspace ?? null,
    delete_branches: deleteBranches,
  });
}

export interface AgentInstructionFile {
  id: string;
  scope: "project" | "global" | string;
  tool: string;
  label: string;
  path: string;
  exists: boolean;
  size_bytes: number;
  line_count: number;
  modified_epoch_secs: number | null;
  content: string;
  read_only: boolean;
  read_error: string | null;
}

export async function agentInstructionsList(
  workspace?: string | null,
): Promise<AgentInstructionFile[]> {
  if (!isTauriRuntime()) {
    return [];
  }
  return invoke<AgentInstructionFile[]>("agent_instructions_list", {
    workspace: workspace ?? null,
  });
}

export async function agentInstructionsSave(
  id: string,
  content: string,
  workspace?: string | null,
): Promise<AgentInstructionFile> {
  if (!isTauriRuntime()) {
    throw new Error("Tauri desktop runtime is required to save instruction files.");
  }
  return invoke<AgentInstructionFile>("agent_instructions_save", {
    workspace: workspace ?? null,
    id,
    content,
  });
}

export async function agentInstructionsDelete(
  id: string,
  workspace?: string | null,
): Promise<string> {
  if (!isTauriRuntime()) {
    throw new Error("Tauri desktop runtime is required to delete instruction files.");
  }
  return invoke<string>("agent_instructions_delete", {
    workspace: workspace ?? null,
    id,
  });
}

export interface ComputerUseSettings {
  enabled: boolean;
  allow_input: boolean;
  require_confirmation: boolean;
  screenshot_retention: number;
}

export interface ComputerUseStatus {
  platform: string;
  available: boolean;
  settings: ComputerUseSettings;
}

export interface OsWindowInfo {
  pid: number;
  process_name: string;
  title: string;
}

export interface ComputerScreenshotResult {
  path: string;
  width: number;
  height: number;
  size_bytes: number;
  data_url: string | null;
}

export async function computerUseStatus(): Promise<ComputerUseStatus> {
  if (!isTauriRuntime()) {
    return {
      platform: "web",
      available: false,
      settings: {
        enabled: false,
        allow_input: false,
        require_confirmation: true,
        screenshot_retention: 10,
      },
    };
  }
  return invoke<ComputerUseStatus>("computer_use_status");
}

export async function computerUseSetSettings(
  settings: ComputerUseSettings,
): Promise<ComputerUseSettings> {
  if (!isTauriRuntime()) {
    return settings;
  }
  return invoke<ComputerUseSettings>("computer_use_set_settings", { settings });
}

export async function computerUseListWindows(): Promise<OsWindowInfo[]> {
  if (!isTauriRuntime()) {
    return [];
  }
  return invoke<OsWindowInfo[]>("computer_use_list_windows");
}

export async function computerUseFocusWindow(pid: number): Promise<string> {
  if (!isTauriRuntime()) {
    throw new Error("Tauri desktop runtime is required for Computer Use.");
  }
  return invoke<string>("computer_use_focus_window", { pid });
}

export async function computerUseScreenshot(): Promise<ComputerScreenshotResult> {
  if (!isTauriRuntime()) {
    throw new Error("Tauri desktop runtime is required for Computer Use.");
  }
  return invoke<ComputerScreenshotResult>("computer_use_screenshot");
}

export interface RepoAgentsInspection {
  has_skills: boolean;
  has_mcp: boolean;
  skill_count: number;
}

export async function inspectRepoAgentsDir(
  workspace?: string | null,
): Promise<RepoAgentsInspection> {
  if (!isTauriRuntime() || !workspace?.trim()) {
    return { has_skills: false, has_mcp: false, skill_count: 0 };
  }
  return invoke<RepoAgentsInspection>("inspect_repo_agents_dir", {
    workspace: workspace ?? null,
  });
}

export async function workspaceListFiles(
  workspace?: string | null,
  query?: string | null,
): Promise<string[]> {
  if (!isTauriRuntime()) return [];
  return invoke<string[]>("workspace_list_files", {
    workspace: workspace ?? null,
    query: query ?? null,
  });
}

export async function browserListTabs(): Promise<BrowserTabList> {
  if (!isTauriRuntime()) {
    return { tabs: [], active_tab_id: null };
  }
  const res = await invoke<BrowserTabList | BrowserTab[]>("browser_list_tabs");
  if (Array.isArray(res)) {
    return { tabs: res, active_tab_id: res[0]?.id ?? null };
  }
  return { tabs: res?.tabs ?? [], active_tab_id: res?.active_tab_id ?? null };
}

export async function browserOpenTab(
  url: string,
  title?: string,
): Promise<BrowserTab> {
  if (!isTauriRuntime()) {
    return {
      id: `tab-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`,
      title: title?.trim() || url,
      url,
      is_muted: false,
      is_playing_audio: false,
    };
  }
  return invoke<BrowserTab>("browser_open_tab", { url, title: title ?? null });
}

export async function browserCloseTab(id: string): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>("browser_close_tab", { id });
}

export async function browserFocusTab(id: string): Promise<BrowserTab | null> {
  if (!isTauriRuntime()) return null;
  return invoke<BrowserTab>("browser_focus_tab", { id });
}

export async function browserNavigateTab(
  id: string,
  url: string,
): Promise<BrowserTab | null> {
  if (!isTauriRuntime()) return null;
  return invoke<BrowserTab>("browser_navigate_tab", { id, url });
}

export async function browserReloadTab(id: string): Promise<BrowserTab> {
  if (!isTauriRuntime()) {
    throw new Error(
      "Native WebView reload is unavailable outside the DarkHorse desktop runtime.",
    );
  }
  return invoke<BrowserTab>("browser_reload_tab", { id });
}

export async function browserDockActiveTab(
  bounds: BrowserViewportBounds,
): Promise<BrowserTab> {
  if (!isTauriRuntime()) {
    throw new Error(
      "Native WebView docking is unavailable outside the DarkHorse desktop runtime.",
    );
  }
  return invoke<BrowserTab>("browser_dock_active_tab", { bounds });
}

export const browserSetBounds = browserDockActiveTab;

export async function browserHideAllTabs(): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>("browser_hide_all_tabs");
}

export async function browserSetMuted(
  id: string,
  muted: boolean,
): Promise<BrowserTab> {
  if (!isTauriRuntime()) {
    throw new Error(
      "Native WebView audio mute is unavailable outside the DarkHorse desktop runtime.",
    );
  }
  return invoke<BrowserTab>("browser_set_muted", { id, muted });
}

// ---------------------------------------------------------------------------
// Memory Store Commands
// ---------------------------------------------------------------------------

function unwrapRpcResult<T>(res: JsonRpcResponse): T {
  if (res.error) {
    throw new Error(res.error.message || `RPC error (${res.error.code})`);
  }
  return res.result as T;
}

export async function memoryList(
  scope: MemoryScope,
  projectId?: string | null,
): Promise<MemoryEntry[]> {
  if (!isTauriRuntime()) {
    return [];
  }
  const args = {
    scope,
    project_id: scope === "project" ? (projectId ?? null) : null,
  };
  try {
    const res = await invoke<JsonRpcResponse | MemoryEntry[]>("memory_list", args);
    if (Array.isArray(res)) return res;
    const result = unwrapRpcResult<{ entries?: MemoryEntry[] } | MemoryEntry[] | undefined>(res);
    if (Array.isArray(result)) return result;
    return result?.entries ?? [];
  } catch (invokeErr) {
    if (invokeErr instanceof Error && invokeErr.message.startsWith("RPC error")) {
      throw invokeErr;
    }
    const res = await sendRpc("memory/list", args);
    const result = res.result as { entries?: MemoryEntry[] } | MemoryEntry[] | undefined;
    if (Array.isArray(result)) return result;
    return result?.entries ?? [];
  }
}

export async function memorySearch(
  scope: MemoryScope,
  query: string,
  projectId?: string | null,
): Promise<MemorySearchHit[]> {
  if (!isTauriRuntime()) {
    return [];
  }
  const args = {
    scope,
    query,
    project_id: scope === "project" ? (projectId ?? null) : null,
  };
  try {
    const res = await invoke<JsonRpcResponse | MemorySearchHit[]>("memory_search", args);
    if (Array.isArray(res)) return res;
    const result = unwrapRpcResult<{ hits?: MemorySearchHit[] } | MemorySearchHit[] | undefined>(
      res,
    );
    if (Array.isArray(result)) return result;
    return result?.hits ?? [];
  } catch (invokeErr) {
    if (invokeErr instanceof Error && invokeErr.message.startsWith("RPC error")) {
      throw invokeErr;
    }
    const res = await sendRpc("memory/search", args);
    const result = res.result as { hits?: MemorySearchHit[] } | MemorySearchHit[] | undefined;
    if (Array.isArray(result)) return result;
    return result?.hits ?? [];
  }
}

export async function memorySave(params: {
  id?: string;
  scope: MemoryScope;
  project_id?: string | null;
  title: string;
  content: string;
  tags: string[];
  pinned: boolean;
  kind?: MemoryKind;
  topic?: string | null;
  links?: string[];
  supersedes?: string | null;
  source_thread_id?: string | null;
}): Promise<MemoryEntry | null> {
  if (!isTauriRuntime()) {
    throw new Error("Harness Offline / Disconnected: cannot save memory in browser preview mode.");
  }
  const args = {
    ...params,
    project_id: params.scope === "project" ? (params.project_id ?? null) : null,
  };
  const res = await invoke<JsonRpcResponse | MemoryEntry>("memory_save", args);
  if (res && "id" in res && "title" in res) return res as MemoryEntry;
  const result = unwrapRpcResult<{ entry?: MemoryEntry } | MemoryEntry | undefined>(
    res as JsonRpcResponse,
  );
  if (result && "id" in result) return result as MemoryEntry;
  return (result as { entry?: MemoryEntry } | undefined)?.entry ?? null;
}

export async function memoryDelete(
  scope: MemoryScope,
  id: string,
  projectId?: string | null,
): Promise<void> {
  if (!isTauriRuntime()) {
    throw new Error(
      "Harness Offline / Disconnected: cannot delete memory in browser preview mode.",
    );
  }
  const args = {
    scope,
    id,
    project_id: scope === "project" ? (projectId ?? null) : null,
  };
  const res = await invoke<JsonRpcResponse>("memory_delete", args);
  if (res && typeof res === "object" && "error" in res && res.error) {
    throw new Error(res.error.message || `RPC error (${res.error.code})`);
  }
}

export async function memoryPin(
  scope: MemoryScope,
  id: string,
  pinned: boolean,
  projectId?: string | null,
): Promise<void> {
  if (!isTauriRuntime()) {
    throw new Error("Harness Offline / Disconnected: cannot pin memory in browser preview mode.");
  }
  const args = {
    scope,
    id,
    pinned,
    project_id: scope === "project" ? (projectId ?? null) : null,
  };
  const res = await invoke<JsonRpcResponse>("memory_pin", args);
  if (res && typeof res === "object" && "error" in res && res.error) {
    throw new Error(res.error.message || `RPC error (${res.error.code})`);
  }
}

export async function memoryGraph(projectId?: string | null): Promise<GraphSnapshot> {
  if (!isTauriRuntime()) {
    return { nodes: [], edges: [], projects: [] };
  }
  const args = { project_id: projectId ?? null };
  const res = await invoke<JsonRpcResponse>("memory_graph", args);
  const result = unwrapRpcResult<{ snapshot?: GraphSnapshot } | undefined>(res);
  return result?.snapshot ?? { nodes: [], edges: [], projects: [] };
}

export async function memoryAsk(
  question: string,
  projectId?: string | null,
  limit?: number,
): Promise<MemoryAskResult> {
  if (!isTauriRuntime()) {
    throw new Error("Harness Offline / Disconnected: cannot ask Second Brain in browser preview.");
  }
  const res = await invoke<JsonRpcResponse>("memory_ask", {
    question,
    project_id: projectId ?? null,
    limit: limit ?? null,
  });
  const result = unwrapRpcResult<MemoryAskResult | undefined>(res);
  return result ?? { answer: "", citations: [] };
}

export async function memoryOrganize(params: {
  apply?: boolean;
  use_llm?: boolean;
  undo_snapshot_id?: string | null;
  project_id?: string | null;
}): Promise<MemoryOrganizeResult> {
  if (!isTauriRuntime()) {
    throw new Error("Harness Offline / Disconnected: cannot organize memory in browser preview.");
  }
  const res = await invoke<JsonRpcResponse>("memory_organize", {
    apply: params.apply ?? false,
    use_llm: params.use_llm ?? false,
    undo_snapshot_id: params.undo_snapshot_id ?? null,
    project_id: params.project_id ?? null,
  });
  const result = unwrapRpcResult<MemoryOrganizeResult | undefined>(res);
  return result ?? { applied: false, suggestions: [], rollback_snapshot_id: null, undone_notes: 0 };
}

export async function memoryCommitmentsList(params?: {
  project_id?: string | null;
  status?: CommitmentStatus | null;
  include_snoozed?: boolean;
}): Promise<Commitment[]> {
  if (!isTauriRuntime()) {
    return [];
  }
  const res = await invoke<JsonRpcResponse>("memory_commitments_list", {
    project_id: params?.project_id ?? null,
    status: params?.status ?? null,
    include_snoozed: params?.include_snoozed ?? false,
  });
  const result = unwrapRpcResult<{ commitments?: Commitment[] } | undefined>(res);
  return result?.commitments ?? [];
}

export async function memoryCommitmentsUpdate(params: {
  id: string;
  action: CommitmentAction;
  snooze_days?: number;
  project_id?: string | null;
}): Promise<Commitment | null> {
  if (!isTauriRuntime()) {
    throw new Error("Harness Offline / Disconnected: cannot update commitment in browser preview.");
  }
  const res = await invoke<JsonRpcResponse>("memory_commitments_update", {
    id: params.id,
    action: params.action,
    snooze_days: params.snooze_days ?? null,
    project_id: params.project_id ?? null,
  });
  const result = unwrapRpcResult<{ commitment?: Commitment } | undefined>(res);
  return result?.commitment ?? null;
}

export async function memoryVoiceIngest(params: {
  audio_path?: string | null;
  audio_base64?: string | null;
  mime_type?: string | null;
  project_id?: string | null;
  title?: string | null;
  source_thread_id?: string | null;
}): Promise<MemoryVoiceIngestResult> {
  if (!isTauriRuntime()) {
    throw new Error("Harness Offline / Disconnected: cannot ingest voice note in browser preview.");
  }
  const res = await invoke<JsonRpcResponse>("memory_voice_ingest", {
    audio_path: params.audio_path ?? null,
    audio_base64: params.audio_base64 ?? null,
    mime_type: params.mime_type ?? null,
    project_id: params.project_id ?? null,
    title: params.title ?? null,
    source_thread_id: params.source_thread_id ?? null,
  });
  const result = unwrapRpcResult<MemoryVoiceIngestResult | undefined>(res);
  if (!result) {
    throw new Error("Voice ingest returned empty response");
  }
  return result;
}

function assertTauriForPlugin(command: string): void {
  if (!isTauriRuntime()) {
    throw new Error(
      `Harness Offline / Disconnected: cannot execute "${command}" in browser preview mode.`,
    );
  }
}

export async function pluginRegistrySync(
  registryUrl?: string | null,
): Promise<PluginRegistrySyncResult> {
  assertTauriForPlugin("plugin/registry_sync");
  return invoke<PluginRegistrySyncResult>("plugin_registry_sync", {
    registryUrl: registryUrl?.trim() ? registryUrl.trim() : null,
  });
}

export async function pluginListAvailable(
  kind?: PluginKind | null,
  query?: string | null,
): Promise<PluginListAvailableResult> {
  assertTauriForPlugin("plugin/list_available");
  return invoke<PluginListAvailableResult>("plugin_list_available", {
    kind: kind ?? null,
    query: query?.trim() ? query.trim() : null,
  });
}

export async function pluginListInstalled(
  includeDisabled = true,
): Promise<PluginListInstalledResult> {
  assertTauriForPlugin("plugin/list_installed");
  return invoke<PluginListInstalledResult>("plugin_list_installed", {
    includeDisabled,
  });
}

export async function pluginInstall(pluginId: string): Promise<PluginInstallResult> {
  assertTauriForPlugin("plugin/install");
  return invoke<PluginInstallResult>("plugin_install", { pluginId });
}

export async function pluginUninstall(pluginId: string): Promise<PluginUninstallResult> {
  assertTauriForPlugin("plugin/uninstall");
  return invoke<PluginUninstallResult>("plugin_uninstall", { pluginId });
}

export async function pluginSetEnabled(
  pluginId: string,
  enabled: boolean,
): Promise<PluginSetEnabledResult> {
  assertTauriForPlugin("plugin/set_enabled");
  return invoke<PluginSetEnabledResult>("plugin_set_enabled", { pluginId, enabled });
}

export interface ExternalChatSummary {
  id: string;
  source: string;
  title: string;
  workspace_dir?: string | null;
  message_count: number;
  updated_at: string;
  file_path: string;
}

export interface ExternalChatMessage {
  role: string;
  content: string;
}

export async function discoverExternalChats(): Promise<ExternalChatSummary[]> {
  if (!isTauriRuntime()) return [];
  return invoke<ExternalChatSummary[]>("discover_external_chats");
}

export async function readExternalChat(
  source: string,
  idOrPath: string,
): Promise<ExternalChatMessage[]> {
  if (!isTauriRuntime()) return [];
  return invoke<ExternalChatMessage[]>("read_external_chat", {
    source,
    id_or_path: idOrPath,
  });
}

const LOCAL_HOOKS_KEY = "darkhorse.hooks.v1";

function readLocalHooks(): import("./types").HookConfig[] {
  try {
    const raw = localStorage.getItem(LOCAL_HOOKS_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed) ? parsed : [];
  } catch {
    return [];
  }
}

function writeLocalHooks(hooks: import("./types").HookConfig[]): void {
  try {
    localStorage.setItem(LOCAL_HOOKS_KEY, JSON.stringify(hooks));
  } catch {
    void 0;
  }
}

export async function hooksList(): Promise<import("./types").HookConfig[]> {
  if (!isTauriRuntime()) return readLocalHooks();
  return invoke<import("./types").HookConfig[]>("hooks_list");
}

export async function hooksDiscover(
  workspace?: string | null,
): Promise<import("./types").HookConfig[]> {
  if (!isTauriRuntime()) return [];
  return invoke<import("./types").HookConfig[]>("hooks_discover", {
    workspace: workspace ?? null,
  });
}

export async function hooksSave(
  hook: import("./types").HookConfig,
): Promise<import("./types").HookConfig[]> {
  if (!isTauriRuntime()) {
    const list = readLocalHooks();
    const next = list.some((h) => h.id === hook.id)
      ? list.map((h) => (h.id === hook.id ? hook : h))
      : [...list, hook];
    writeLocalHooks(next);
    return next;
  }
  return invoke<import("./types").HookConfig[]>("hooks_save", { hook });
}

export async function hooksImport(
  hooks: import("./types").HookConfig[],
): Promise<import("./types").HookConfig[]> {
  if (!isTauriRuntime()) {
    const list = readLocalHooks();
    const seen = new Set(list.map((h) => `${h.event}:${h.matcher ?? ""}:${h.command}`));
    const merged = [...list];
    for (const h of hooks) {
      const k = `${h.event}:${h.matcher ?? ""}:${h.command}`;
      if (!seen.has(k)) {
        seen.add(k);
        merged.push(h);
      }
    }
    writeLocalHooks(merged);
    return merged;
  }
  return invoke<import("./types").HookConfig[]>("hooks_import", { hooks });
}

export async function hooksToggle(
  id: string,
  enabled: boolean,
): Promise<import("./types").HookConfig[]> {
  if (!isTauriRuntime()) {
    const next = readLocalHooks().map((h) => (h.id === id ? { ...h, enabled } : h));
    writeLocalHooks(next);
    return next;
  }
  return invoke<import("./types").HookConfig[]>("hooks_toggle", { id, enabled });
}

export async function hooksDelete(id: string): Promise<import("./types").HookConfig[]> {
  if (!isTauriRuntime()) {
    const next = readLocalHooks().filter((h) => h.id !== id);
    writeLocalHooks(next);
    return next;
  }
  return invoke<import("./types").HookConfig[]>("hooks_delete", { id });
}

export async function profileStatus(): Promise<import("./types").ProfileStatusSummary> {
  if (!isTauriRuntime()) {
    return {
      active: "default",
      profiles: ["default"],
      execution_backend: { kind: "local" },
    };
  }
  return invoke<import("./types").ProfileStatusSummary>("profile_status");
}

export async function profileUse(name: string): Promise<import("./types").ProfileStatusSummary> {
  if (!isTauriRuntime()) {
    return { active: name, profiles: ["default", name], execution_backend: { kind: "local" } };
  }
  return invoke<import("./types").ProfileStatusSummary>("profile_use", { name });
}

export async function profileSetExecutionBackend(
  backend: import("./types").ExecutionBackendConfig,
): Promise<import("./types").ProfileStatusSummary> {
  if (!isTauriRuntime()) {
    return { active: "default", profiles: ["default"], execution_backend: backend };
  }
  return invoke<import("./types").ProfileStatusSummary>("profile_set_execution_backend", {
    backend,
  });
}

export async function scheduleList(
  projectId?: string,
): Promise<import("./types").ScheduledJob[]> {
  if (!isTauriRuntime()) return [];
  const res = await invoke<JsonRpcResponse>("schedule_list", {
    project_id: projectId ?? null,
  });
  return unwrapRpcResult<{ jobs: import("./types").ScheduledJob[] }>(res).jobs ?? [];
}

export async function scheduleAdd(params: {
  name: string;
  cron: string;
  prompt: string;
  project_id?: string;
  target?: import("./types").ScheduleTarget;
}): Promise<import("./types").ScheduledJob> {
  const res = await invoke<JsonRpcResponse>("schedule_add", {
    name: params.name,
    cron: params.cron,
    prompt: params.prompt,
    project_id: params.project_id ?? null,
    target: params.target ?? "thread",
    enabled: true,
  });
  return unwrapRpcResult<{ job: import("./types").ScheduledJob }>(res).job;
}

export async function scheduleRemove(id: string): Promise<boolean> {
  const res = await invoke<JsonRpcResponse>("schedule_remove", { id });
  return unwrapRpcResult<{ removed: boolean }>(res).removed;
}

export async function scheduleSetEnabled(
  id: string,
  enabled: boolean,
): Promise<import("./types").ScheduledJob> {
  const res = await invoke<JsonRpcResponse>("schedule_set_enabled", { id, enabled });
  return unwrapRpcResult<{ job: import("./types").ScheduledJob }>(res).job;
}

export async function scheduleRunNow(
  id: string,
): Promise<{ job: import("./types").ScheduledJob; output: string }> {
  const res = await invoke<JsonRpcResponse>("schedule_run_now", { id });
  return unwrapRpcResult(res);
}

export async function skillList(
  includeDisabled = true,
): Promise<import("./types").SkillSummary[]> {
  if (!isTauriRuntime()) return [];
  const res = await invoke<JsonRpcResponse>("skill_list", {
    include_disabled: includeDisabled,
  });
  return unwrapRpcResult<{ skills: import("./types").SkillSummary[] }>(res).skills ?? [];
}

export async function skillRead(
  name: string,
): Promise<{ skill: import("./types").SkillSummary; body: string; raw_markdown?: string }> {
  const res = await invoke<JsonRpcResponse>("skill_read", { name });
  return unwrapRpcResult(res);
}

export async function skillDraftFromThread(
  threadId: string,
  name?: string,
): Promise<import("./types").SkillDraft> {
  const res = await invoke<JsonRpcResponse>("skill_draft_from_thread", {
    thread_id: threadId,
    name: name ?? null,
  });
  return unwrapRpcResult<{ draft: import("./types").SkillDraft }>(res).draft;
}

export async function skillSave(params: {
  name: string;
  scope: import("./types").SkillScope;
  markdown: string;
  thread_id?: string | null;
  project_id?: string | null;
}): Promise<import("./types").SkillSummary> {
  const res = await invoke<JsonRpcResponse>("skill_save", params);
  return unwrapRpcResult<{ skill: import("./types").SkillSummary }>(res).skill;
}

export async function skillSetEnabled(
  name: string,
  enabled: boolean,
): Promise<import("./types").SkillSummary> {
  const res = await invoke<JsonRpcResponse>("skill_set_enabled", { name, enabled });
  return unwrapRpcResult<{ skill: import("./types").SkillSummary }>(res).skill;
}

export async function boardList(params?: {
  project_id?: string;
  column?: import("./types").BoardColumn;
}): Promise<import("./types").BoardCard[]> {
  if (!isTauriRuntime()) return [];
  const res = await invoke<JsonRpcResponse>("board_list", {
    project_id: params?.project_id ?? null,
    column: params?.column ?? null,
  });
  return unwrapRpcResult<{ cards: import("./types").BoardCard[] }>(res).cards ?? [];
}

export async function boardCardCreate(params: {
  title: string;
  description?: string;
  project_id?: string;
  parent_card_id?: string;
  column?: import("./types").BoardColumn;
}): Promise<import("./types").BoardCard> {
  const res = await invoke<JsonRpcResponse>("board_card_create", {
    title: params.title,
    description: params.description ?? "",
    project_id: params.project_id ?? null,
    parent_card_id: params.parent_card_id ?? null,
    column: params.column ?? null,
  });
  return unwrapRpcResult<{ card: import("./types").BoardCard }>(res).card;
}

export async function boardCardMove(params: {
  card_id: string;
  column: import("./types").BoardColumn;
  project_id?: string;
}): Promise<import("./types").BoardCard> {
  const res = await invoke<JsonRpcResponse>("board_card_move", {
    card_id: params.card_id,
    column: params.column,
    project_id: params.project_id ?? null,
  });
  return unwrapRpcResult<{ card: import("./types").BoardCard }>(res).card;
}

export async function boardCardApproveMerge(params: {
  card_id: string;
  project_id?: string;
}): Promise<{ card: import("./types").BoardCard; merged: boolean; merge_output?: string | null }> {
  const res = await invoke<JsonRpcResponse>("board_card_approve_merge", {
    card_id: params.card_id,
    project_id: params.project_id ?? null,
  });
  return unwrapRpcResult(res);
}

export async function boardCardReject(params: {
  card_id: string;
  reason?: string;
  target_column?: import("./types").BoardColumn;
  project_id?: string;
}): Promise<import("./types").BoardCard> {
  const res = await invoke<JsonRpcResponse>("board_card_reject", {
    card_id: params.card_id,
    reason: params.reason ?? null,
    target_column: params.target_column ?? null,
    project_id: params.project_id ?? null,
  });
  return unwrapRpcResult<{ card: import("./types").BoardCard }>(res).card;
}

export async function budgetStatus(
  provider?: string,
): Promise<import("./types").ProviderQuotaSnapshot[]> {
  if (!isTauriRuntime()) return [];
  const res = await invoke<JsonRpcResponse>("budget_status", {
    provider: provider ?? null,
  });
  return unwrapRpcResult<{ quotas: import("./types").ProviderQuotaSnapshot[] }>(res).quotas ?? [];
}

export async function budgetSetLimit(
  limit: import("./types").ProviderBudgetLimit,
): Promise<import("./types").ProviderQuotaSnapshot> {
  const res = await invoke<JsonRpcResponse>("budget_set_limit", { limit });
  return unwrapRpcResult<{ quota: import("./types").ProviderQuotaSnapshot }>(res).quota;
}

export async function budgetAcknowledge(
  provider: string,
): Promise<import("./types").ProviderQuotaSnapshot> {
  const res = await invoke<JsonRpcResponse>("budget_acknowledge", { provider });
  return unwrapRpcResult<{ quota: import("./types").ProviderQuotaSnapshot }>(res).quota;
}

export async function budgetReset(
  provider?: string,
): Promise<import("./types").ProviderQuotaSnapshot[]> {
  const res = await invoke<JsonRpcResponse>("budget_reset", {
    provider: provider ?? null,
  });
  return unwrapRpcResult<{ quotas: import("./types").ProviderQuotaSnapshot[] }>(res).quotas ?? [];
}

export async function getNotificationPrefs(): Promise<import("./types").NotificationPreferences> {
  if (!isTauriRuntime()) {
    return {
      enabled: true,
      on_approval_needed: true,
      on_card_in_testing: true,
      on_quota_or_stall: true,
    };
  }
  return invoke<import("./types").NotificationPreferences>("get_notification_prefs");
}

export async function setNotificationPrefs(
  prefs: import("./types").NotificationPreferences,
): Promise<import("./types").NotificationPreferences> {
  if (!isTauriRuntime()) return prefs;
  return invoke<import("./types").NotificationPreferences>("set_notification_prefs", { prefs });
}

export async function sendNativeNotification(title: string, body: string): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>("send_native_notification", { title, body });
}

export interface TerminalOutputEvent {
  session_id: string;
  data: string;
}

export interface TerminalExitEvent {
  session_id: string;
}

export interface TerminalSpawnResult {
  created: boolean;
  replay: string;
}

export async function terminalSpawn(params: {
  sessionId: string;
  cwd?: string | null;
  cols?: number;
  rows?: number;
  command?: string;
}): Promise<TerminalSpawnResult> {
  if (!isTauriRuntime()) return { created: false, replay: "" };
  return invoke<TerminalSpawnResult>("terminal_spawn", {
    sessionId: params.sessionId,
    cwd: params.cwd ?? null,
    cols: params.cols ?? 120,
    rows: params.rows ?? 32,
    command: params.command ?? "freebuff",
  });
}

export async function getThreadSessionPath(
  threadId: string,
  fallbackWorkspace?: string | null,
): Promise<string> {
  if (!isTauriRuntime()) {
    const base = (fallbackWorkspace ?? "").replace(/[\\/]+$/, "");
    return base ? `${base}/.darkhorse/sessions/${threadId}.jsonl` : threadId;
  }
  return invoke<string>("thread_session_path", { threadId });
}

export async function terminalWrite(sessionId: string, data: string): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>("terminal_write", { sessionId, data });
}

export async function terminalResize(
  sessionId: string,
  cols: number,
  rows: number,
): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>("terminal_resize", { sessionId, cols, rows });
}

export async function terminalKill(sessionId: string): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>("terminal_kill", { sessionId });
}

export async function listenTerminalOutput(
  onData: (ev: TerminalOutputEvent) => void,
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) return () => {};
  return listen<TerminalOutputEvent>("terminal://output", (event) => {
    onData(event.payload);
  });
}

export async function listenTerminalExit(
  onExit: (ev: TerminalExitEvent) => void,
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) return () => {};
  return listen<TerminalExitEvent>("terminal://exit", (event) => {
    onExit(event.payload);
  });
}

export async function updaterGetState(): Promise<UpdateStateSnapshot> {
  if (!isTauriRuntime()) {
    return {
      current_version: "0.1.1",
      preferences: DEFAULT_UPDATE_PREFERENCES,
      last_check: null,
      active_turns: false,
    };
  }
  return invoke<UpdateStateSnapshot>("updater_get_state");
}

export async function updaterSetPreferences(
  preferences: UpdatePreferences,
): Promise<UpdatePreferences> {
  if (!isTauriRuntime()) return preferences;
  return invoke<UpdatePreferences>("updater_set_preferences", { preferences });
}

export async function updaterCheck(manual = true): Promise<UpdateCheckResult> {
  if (!isTauriRuntime()) {
    return {
      current_version: "0.1.1",
      available: false,
      latest_version: "0.1.1",
      release_notes: null,
      published_at: null,
      download_url: "https://github.com/ZulaDDSH/DarkHorse/releases",
      can_auto_install: false,
      channel: "stable",
      checked_at: new Date().toISOString(),
      error: null,
    };
  }
  return invoke<UpdateCheckResult>("updater_check", { manual });
}

export async function updaterDownloadAndInstall(
  force = false,
  automatic = false,
): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>("updater_download_and_install", { force, automatic });
}

export async function listenUpdaterProgress(
  onProgress: (ev: UpdateProgressEvent) => void,
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) return () => {};
  return listen<UpdateProgressEvent>("updater-progress", (event) => {
    onProgress(event.payload);
  });
}

export async function sparkyVoiceGetPrefs(): Promise<SparkyVoicePreferences> {
  if (!isTauriRuntime()) return DEFAULT_SPARKY_VOICE_PREFS;
  return invoke<SparkyVoicePreferences>("sparky_voice_get_prefs");
}

export async function sparkyVoiceSetPrefs(
  preferences: SparkyVoicePreferences,
): Promise<SparkyVoicePreferences> {
  if (!isTauriRuntime()) return preferences;
  return invoke<SparkyVoicePreferences>("sparky_voice_set_prefs", { preferences });
}

export async function sparkyVoiceListVoices(): Promise<VoiceDescriptor[]> {
  if (!isTauriRuntime()) return FALLBACK_NEURAL_VOICES;
  return invoke<VoiceDescriptor[]>("sparky_voice_list_voices");
}

export async function sparkyVoiceSynthesize(
  text: string,
  voiceId?: string,
  ratePercent?: number,
): Promise<SparkySynthesizedAudio> {
  if (!isTauriRuntime()) {
    throw new Error("Neural voice synthesis requires the DarkHorse desktop app.");
  }
  return invoke<SparkySynthesizedAudio>("sparky_voice_synthesize", {
    text,
    voiceId: voiceId ?? null,
    ratePercent: ratePercent ?? null,
  });
}

export async function sparkyVoiceTranscribe(
  audioBase64: string,
): Promise<SparkyTranscribedSpeech> {
  if (!isTauriRuntime()) {
    throw new Error("Voice transcription requires the DarkHorse desktop app.");
  }
  return invoke<SparkyTranscribedSpeech>("sparky_voice_transcribe", {
    audio_base64: audioBase64,
  });
}

export async function sparkyVoiceStatus(): Promise<SparkyVoiceStatus> {
  if (!isTauriRuntime()) {
    return {
      installed: false,
      tts_installed: false,
      stt_installed: false,
      install_dir: "",
      tts_label: "Not Installed (Click Install Local Voice Pack)",
      stt_provider: "whisper_local",
      stt_label: "Not Installed (Click Install Local Voice Pack)",
      installed_piper_voices: [],
    };
  }
  return invoke<SparkyVoiceStatus>("sparky_voice_status");
}

export async function sparkyVoiceInstallPack(): Promise<SparkyVoiceStatus> {
  if (!isTauriRuntime()) {
    throw new Error("Local Voice Pack installation requires the DarkHorse desktop app.");
  }
  return invoke<SparkyVoiceStatus>("sparky_voice_install_pack");
}

export async function sparkyVoiceInstallPiper(voiceId: string): Promise<SparkyVoiceStatus> {
  if (!isTauriRuntime()) {
    throw new Error("Piper voice installation requires the DarkHorse desktop app.");
  }
  return invoke<SparkyVoiceStatus>("sparky_voice_install_piper", { voice_id: voiceId });
}

export interface SparkyLiveStateEvent {
  state: "connecting" | "listening" | "thinking" | "speaking" | "interrupted" | "closed";
  model: string;
  voice_name: string;
  detail?: string | null;
}

export interface SparkyLiveAudioEvent {
  pcm24_base64: string;
  sample_rate: number;
}

export interface SparkyLiveTranscriptEvent {
  role: "user" | "assistant";
  text: string;
  finished: boolean;
}

export interface SparkyLiveToolEvent {
  id: string;
  name: string;
  args: Record<string, unknown>;
  status: "running" | "done" | "error";
  summary: string;
  needs_frontend: boolean;
}

export async function sparkyLiveStart(
  voiceName?: string,
  systemInstruction?: string,
  knownProjects?: Array<{ name: string; path: string }>,
): Promise<SparkyLiveStateEvent> {
  if (!isTauriRuntime()) {
    throw new Error("Gemini Live voice requires the DarkHorse desktop app.");
  }
  return invoke<SparkyLiveStateEvent>("sparky_live_start", {
    voice_name: voiceName ?? null,
    system_instruction: systemInstruction ?? null,
    known_projects: knownProjects ?? null,
  });
}

export async function sparkyLiveSendAudio(pcm16Base64: string): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>("sparky_live_send_audio", { pcm16_base64: pcm16Base64 });
}

export async function sparkyLiveSendText(text: string): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>("sparky_live_send_text", { text });
}

export async function sparkyLiveSendToolResponse(
  id: string,
  name: string,
  response: Record<string, unknown>,
): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>("sparky_live_send_tool_response", { id, name, response });
}

export async function sparkyLiveStop(): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>("sparky_live_stop");
}

export async function listenSparkyLiveAudio(
  onAudio: (payload: SparkyLiveAudioEvent) => void,
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) return () => {};
  return listen<SparkyLiveAudioEvent>("sparky-live-audio", (event) => {
    onAudio(event.payload);
  });
}

export async function listenSparkyLiveTranscript(
  onTranscript: (payload: SparkyLiveTranscriptEvent) => void,
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) return () => {};
  return listen<SparkyLiveTranscriptEvent>("sparky-live-transcript", (event) => {
    onTranscript(event.payload);
  });
}

export async function listenSparkyLiveState(
  onState: (payload: SparkyLiveStateEvent) => void,
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) return () => {};
  return listen<SparkyLiveStateEvent>("sparky-live-state", (event) => {
    onState(event.payload);
  });
}

export async function listenSparkyLiveTool(
  onTool: (payload: SparkyLiveToolEvent) => void,
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) return () => {};
  return listen<SparkyLiveToolEvent>("sparky-live-tool", (event) => {
    onTool(event.payload);
  });
}

export async function listenSparkyVoicePackProgress(
  onProgress: (progress: LocalVoicePackProgress) => void,
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) return () => {};
  return listen<LocalVoicePackProgress>("sparky-voice-pack-progress", (event) => {
    onProgress(event.payload);
  });
}

export async function antigravityListSessions(): Promise<AntigravitySessionSummary[]> {
  if (!isTauriRuntime()) return [];
  return invoke<AntigravitySessionSummary[]>("antigravity_list_sessions");
}

export async function listenSparkyInbox(
  onEntry: (entry: SparkyInboxEntry) => void,
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) return () => {};
  return listen<SparkyInboxEntry>("sparky-inbox-message", (event) => {
    onEntry(event.payload);
  });
}

export async function listenAntigravitySessions(
  onSessions: (sessions: AntigravitySessionSummary[]) => void,
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) return () => {};
  return listen<AntigravitySessionSummary[]>("antigravity-sessions-updated", (event) => {
    onSessions(event.payload);
  });
}

export async function listenAntigravityAlerts(
  onAlert: (alert: AntigravitySessionAlert) => void,
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) return () => {};
  return listen<AntigravitySessionAlert>("antigravity-session-alert", (event) => {
    onAlert(event.payload);
  });
}

export async function sparkyPersonaList(): Promise<SparkyPersonaFile[]> {
  if (!isTauriRuntime()) return [];
  return invoke<SparkyPersonaFile[]>("sparky_persona_list");
}

export async function sparkyPersonaSave(
  id: string,
  content: string,
): Promise<SparkyPersonaFile> {
  if (!isTauriRuntime()) {
    return { id, filename: `${id.toUpperCase()}.md`, title: id, description: "", path: "", content };
  }
  return invoke<SparkyPersonaFile>("sparky_persona_save", { id, content });
}

export async function sparkyPersonaReset(id: string): Promise<SparkyPersonaFile> {
  if (!isTauriRuntime()) {
    return { id, filename: `${id.toUpperCase()}.md`, title: id, description: "", path: "", content: "" };
  }
  return invoke<SparkyPersonaFile>("sparky_persona_reset", { id });
}

export async function sparkyPersonaContext(): Promise<string> {
  if (!isTauriRuntime()) return "";
  return invoke<string>("sparky_persona_context");
}
