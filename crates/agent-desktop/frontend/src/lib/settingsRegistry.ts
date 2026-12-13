import type { AppSettingsState } from "./types";

export type SettingSection =
  | "Models & Cache"
  | "Conversations & Forking"
  | "Recovery & Workspace"
  | "Connectors & MCP"
  | "Transcript & Navigation";

export type SettingControl =
  | {
      type: "toggle";
      key: keyof AppSettingsState;
    }
  | {
      type: "select";
      key: keyof AppSettingsState;
      options: { value: string; label: string }[];
    }
  | {
      type: "number";
      key: keyof AppSettingsState;
      min: number;
      max: number;
      step?: number;
      unit?: string;
    }
  | {
      type: "text";
      key: keyof AppSettingsState;
      placeholder: string;
    };

export interface SettingSchemaItem {
  id: string;
  section: SettingSection;
  title: string;
  description: string;
  keywords: string[];
  control: SettingControl;
}

export const SETTINGS_SECTIONS: SettingSection[] = [
  "Models & Cache",
  "Conversations & Forking",
  "Recovery & Workspace",
  "Connectors & MCP",
  "Transcript & Navigation",
];

export const AUTO_CONTEXT_OPTIONS: { value: string; label: string }[] = [
  { value: "compact", label: "Compact · 32k" },
  { value: "balanced", label: "Balanced · 100k" },
  { value: "deep", label: "Deep · 160k" },
  { value: "max", label: "Max · 200k" },
];

export const MODEL_OPTIONS: { value: string; label: string }[] = [
  { value: "claude-sonnet-4-20250514", label: "Claude Sonnet 4" },
  { value: "claude-opus-4-20250514", label: "Claude Opus 4" },
  { value: "gpt-4.1", label: "GPT-4.1" },
  { value: "o3", label: "OpenAI o3" },
  { value: "o4-mini", label: "OpenAI o4-mini" },
  { value: "freebuff/default", label: "Freebuff CLI (Default)" },
  { value: "freebuff/deepseek-v4.1-flash", label: "Freebuff · DeepSeek V4.1 Flash" },
  { value: "gemini-2.5-pro", label: "Gemini 2.5 Pro" },
];

export const SETTINGS_REGISTRY: SettingSchemaItem[] = [
  {
    id: "default-model",
    section: "Models & Cache",
    title: "Default Active Model",
    description:
      "Initial model assigned to newly created threads before any mid-turn model switch.",
    keywords: ["model", "llm", "provider", "claude", "openai", "gpt", "default"],
    control: {
      type: "select",
      key: "default_model",
      options: MODEL_OPTIONS,
    },
  },
  {
    id: "auto-context-level",
    section: "Models & Cache",
    title: "Auto Context Level",
    description:
      "Context window budget for automatic compaction. Compact 32k, Balanced 100k, Deep 160k, or Max 200k — the composer telemetry bar updates immediately.",
    keywords: ["context", "compaction", "auto", "memory", "tokens", "window", "compact", "compacto", "level", "budget", "32k", "100k", "160k", "200k"],
    control: {
      type: "select",
      key: "auto_context_level",
      options: AUTO_CONTEXT_OPTIONS,
    },
  },
  {
    id: "auto-compact-threshold",
    section: "Models & Cache",
    title: "Auto-Compact Threshold",
    description:
      "Compact automatically when context reaches this percentage of the chosen level window. Lower values compact earlier and keep prompts leaner.",
    keywords: ["context", "compaction", "auto", "memory", "tokens", "window", "compact", "threshold", "percent", "pct"],
    control: {
      type: "number",
      key: "auto_compact_threshold_pct",
      min: 50,
      max: 95,
      step: 5,
      unit: "%",
    },
  },
  {
    id: "mid-turn-model-switch",
    section: "Models & Cache",
    title: "Mid-Turn Model Switching",
    description:
      "Keep the model picker unlocked while streaming. Changes queue as pending_model and apply on the next user turn without canceling the active stream.",
    keywords: ["model", "switch", "mid-turn", "pending", "stream", "next turn", "queue"],
    control: {
      type: "toggle",
      key: "allow_mid_turn_model_switch",
    },
  },
  {
    id: "prompt-cache-static-pinned",
    section: "Models & Cache",
    title: "Prompt-Cache Safe Pinned Prefix",
    description:
      "Include only deterministically sorted Pinned memories in the static system-prompt prefix. Dynamic RAG search results are never injected into the cached prefix.",
    keywords: ["cache", "prompt cache", "prefix", "pinned", "memory", "kv cache", "rag"],
    control: {
      type: "toggle",
      key: "prompt_cache_static_pinned_only",
    },
  },
  {
    id: "fork-copy-full-prefix",
    section: "Conversations & Forking",
    title: "Byte-Exact Prefix Copy on Fork",
    description:
      "Copy parent JSONL frames byte-for-byte up through the selected message when branching a conversation via thread/fork.",
    keywords: ["fork", "branch", "clone", "conversation", "jsonl", "history", "split"],
    control: {
      type: "toggle",
      key: "fork_copy_full_prefix",
    },
  },
  {
    id: "fork-tree-sidebar",
    section: "Conversations & Forking",
    title: "Indent Forked Threads in Sidebar",
    description:
      "Display branched conversations nested underneath their parent thread in the workspace sidebar.",
    keywords: ["fork", "branch", "sidebar", "tree", "indent", "parent", "thread"],
    control: {
      type: "toggle",
      key: "fork_show_tree_in_sidebar",
    },
  },
  {
    id: "auto-resume-mid-stream",
    section: "Recovery & Workspace",
    title: "Auto-Resume Interrupted Streams",
    description:
      "On restart, mark partial mid-stream frames as interrupted and automatically resume from the last committed journal frame.",
    keywords: ["resume", "restart", "recovery", "journal", "crash", "stream", "interrupted"],
    control: {
      type: "toggle",
      key: "auto_resume_mid_stream_turns",
    },
  },
  {
    id: "block-auto-rerun-tools",
    section: "Recovery & Workspace",
    title: "Guard Mutating Tools After Restart",
    description:
      "Never blindly re-execute in-flight shell or file tools after a restart. Mark them interrupted_by_restart so workspace state is verified first.",
    keywords: ["resume", "restart", "safety", "tool", "interrupted_by_restart", "recovery"],
    control: {
      type: "toggle",
      key: "block_auto_rerun_mutating_tools",
    },
  },
  {
    id: "restore-workspace-ui",
    section: "Recovery & Workspace",
    title: "Restore Active Workspace & Drafts",
    description:
      "Persist active project, session, thread, and unsent composer drafts locally so relaunching restores your exact state.",
    keywords: ["resume", "restore", "workspace", "draft", "localStorage", "session"],
    control: {
      type: "toggle",
      key: "restore_workspace_on_launch",
    },
  },
  {
    id: "mcp-auto-connect",
    section: "Connectors & MCP",
    title: "Auto-Connect Enabled MCP Servers",
    description:
      "Automatically initialize enabled stdio and Streamable HTTP MCP servers when agent-harness boots.",
    keywords: ["mcp", "connector", "server", "stdio", "http", "tools", "plugin"],
    control: {
      type: "toggle",
      key: "mcp_auto_connect_on_startup",
    },
  },
  {
    id: "harness-ws-url",
    section: "Connectors & MCP",
    title: "Harness WebSocket Endpoint",
    description:
      "Local WebSocket URL used by DarkHorse Studio to stream JSON-RPC 2.0 events from agent-harness.",
    keywords: ["mcp", "harness", "websocket", "ws", "url", "connection", "rpc"],
    control: {
      type: "text",
      key: "harness_ws_url",
      placeholder: "ws://127.0.0.1:7878/ws",
    },
  },
  {
    id: "chat-virtualize-threshold",
    section: "Transcript & Navigation",
    title: "Transcript Virtualization Threshold",
    description:
      "Item count above which the chat transcript activates windowed list virtualization for instant top/bottom jumps at 500+ turns.",
    keywords: ["scroll", "virtualize", "performance", "top", "latest", "chat", "transcript"],
    control: {
      type: "number",
      key: "chat_virtualize_threshold",
      min: 10,
      max: 200,
      step: 10,
      unit: "items",
    },
  },
  {
    id: "chat-jump-pills",
    section: "Transcript & Navigation",
    title: "Floating Top / Latest Jump Pill",
    description:
      "Display the bottom-right ↑ Top (after 600px scroll) and ↓ Latest jump pill without fighting manual scroll during live streaming.",
    keywords: ["scroll", "top", "latest", "bottom", "pill", "jump", "navigation"],
    control: {
      type: "toggle",
      key: "chat_show_jump_pills",
    },
  },
  {
    id: "mute",
    section: "Transcript & Navigation",
    title: "Mute Interface Sounds",
    description:
      "Silence all desktop UI sounds — completion chimes, approval alerts, and error tones — while leaving streaming and notifications visually unchanged.",
    keywords: ["mute", "muted", "sound", "audio", "silent", "silence", "chime", "alert", "volume"],
    control: {
      type: "toggle",
      key: "mute",
    },
  },
];

export function filterSettings(
  items: readonly SettingSchemaItem[],
  query: string,
  sectionFilter: SettingSection | "All" = "All",
): SettingSchemaItem[] {
  const normalized = query.trim().toLowerCase();
  const tokens = normalized ? normalized.split(/\s+/).filter(Boolean) : [];

  return items.filter((item) => {
    if (sectionFilter !== "All" && item.section !== sectionFilter) {
      return false;
    }
    if (tokens.length === 0) return true;
    const haystack = [
      item.title,
      item.description,
      item.section,
      item.id,
      ...item.keywords,
    ]
      .join(" ")
      .toLowerCase();
    return tokens.every((tok) => haystack.includes(tok));
  });
}
