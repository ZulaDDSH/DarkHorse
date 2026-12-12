import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  DesktopConfig,
  HealthResponse,
  JsonRpcError,
  JsonRpcResponse,
  StudioSnapshot,
  ThreadInfo,
  ThreadRewindResult,
  WorkspaceDiffFile,
} from "./types";

export const HARNESS_EVENT_CHANNEL = "harness-event";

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
    params: params ?? null,
  });
  if (response.error) {
    throw new Error(response.error.message || `RPC error (${response.error.code})`);
  }
  return response;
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
