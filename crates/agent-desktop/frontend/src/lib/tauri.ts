import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  DesktopConfig,
  HealthResponse,
  JsonRpcResponse,
  StudioSnapshot,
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
