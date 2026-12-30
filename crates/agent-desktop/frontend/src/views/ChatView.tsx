import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import {
  Activity,
  AlertTriangle,
  ArrowDownToLine,
  ChevronDown,
  ChevronRight,
  Clock,
  Database,
  DollarSign,
  FileEdit,
  FileText,
  Folder,
  GitBranch,
  GitFork,
  Globe,
  History,
  Layers,
  Loader2,
  MessageSquare,
  Mic,
  Network,
  Paperclip,
  PhoneOff,
  Play,
  Plus,
  RotateCcw,
  Search,
  Send,
  Square,
  Terminal,
  Wand2,
  Wrench,
  X,
  Zap,
} from "lucide-react";
import { AccessControlPicker } from "../components/AccessControlPicker";
import {
  AttachmentStrip,
  AtFileMenu,
  CheckeredFlagIcon,
  formatAttachmentsForPrompt,
  readUploadedFiles,
  useAtFileMention,
  type ComposerAttachment,
} from "../components/ComposerAttachments";
import { ComposerCard, type ComposerMode } from "../components/ComposerCard";
import { EmbeddedTerminal } from "../components/EmbeddedTerminal";
import { FileEditsBubble } from "../components/FileEditsBubble";
import { MarkdownBlock } from "../components/MarkdownBlock";
import {
  extractedToolsToToolCallItems,
  parseRichTranscript,
} from "../lib/cliTranscriptParser";
import { ModelPicker } from "../components/ModelPicker";
import { ReasoningLevelPicker } from "../components/ReasoningLevelPicker";
import {
  resolveReasoningLevelForModel,
  type ReasoningPrefsMap,
} from "../lib/modelReasoning";
import { SkillDraftModal } from "../components/SkillDraftModal";
import { ThreadHooksButton, ThreadMcpButton } from "../components/ThreadToolsPopover";
import { skillDraftFromThread } from "../lib/tauri";
import { VirtualMessageList } from "../components/VirtualMessageList";
import {
  getEntityColorDef,
  getEntityIconDef,
  type EntityMetaStore,
} from "../lib/entityMeta";
import {
  clampCompactTokens,
  formatTokenCount,
  modelMaxContextTokens,
} from "../lib/modelLimits";
import {
  loadContextWindowPrefs,
  saveContextWindowPrefs,
  withModelWindow,
} from "../lib/contextWindow";
import {
  SLASH_COMMANDS,
  detectActiveSlashProvider,
  filterSlashCommands,
  parseSlashInput,
  scopeLabel,
  type SlashCommandDef,
} from "../lib/slashCommands";
import type {
  AccessMode,
  AutoContextLevel,
  Commitment,
  ConnectorStatus,
  HookConfig,
  McpServerConfig,
  ProviderKind,
  SessionView,
  SkillDraft,
  SwarmTaskItem,
  ThreadItem,
  ThreadView,
} from "../lib/types";
import { parseMemoryCitations } from "./memory/citations";
import { OpenLoopsStrip } from "./memory/OpenLoopsStrip";

interface ChatViewProps {
  thread: ThreadView | null;
  threads?: ThreadView[];
  selectedThreadId?: string | null;
  activeSession: SessionView | null;
  connectors?: ConnectorStatus[];
  defaultWorkspace?: string | null;
  workspaceLabel?: string | null;
  defaultModel: string;
  availableModels: string[];
  favoriteModels?: string[];
  hiddenModels?: string[];
  onToggleFavoriteModel?: (model: string) => void;
  onToggleHiddenModel?: (model: string) => void;
  onShowAllModels?: () => void;
  connectorsLoading?: boolean;
  allowMidTurnModelSwitch: boolean;
  autoContextLevel?: AutoContextLevel;
  autoContextTokens?: number;
  autoCompactThresholdPct?: number;
  compactAtTokens?: number | null;
  onSetCompactAtTokens?: (tokens: number | null) => void;
  entityMetaStore?: EntityMetaStore;
  virtualizeThreshold: number;
  showJumpPills: boolean;
  draftText: string;
  onDraftChange: (threadKey: string, text: string) => void;
  onSelectThread: (threadId: string) => void;
  onCreateThread: () => void;
  onOpenProjectPicker?: () => void;
  onModelChange?: (model: string) => void;
  modelReasoningPrefs?: ReasoningPrefsMap;
  onReasoningLevelChange?: (model: string, level: string) => void;
  onSendPrompt: (threadId: string, prompt: string, model?: string) => Promise<void>;
  onSendMessage?: (prompt: string, mode: ComposerMode) => Promise<void>;
  onCancelTurn: (threadId: string, turnId: string) => Promise<void>;
  onForkThread: (threadId: string, frameId: string) => Promise<void>;
  onRewindThread: (threadId: string, frameId: number) => Promise<void>;
  onCompactThread?: (
    threadId: string,
    instructions?: string,
  ) => Promise<{ compacted: boolean; before_tokens: number; after_tokens: number; summary?: string | null }>;
  onSetThreadModel: (threadId: string, model: string) => Promise<void>;
  onPlanDag: (prompt: string) => Promise<void>;
  onRunControl: () => Promise<void>;
  onRefreshConnectors?: () => Promise<void>;
  onOpenSettings?: (section?: string) => void;
  onRunSwarm?: (objective: string) => Promise<void>;
  onStartOAuth?: (provider: ProviderKind) => Promise<void>;
  onLogoutConnector?: (provider: ProviderKind) => Promise<void>;
  accessMode: AccessMode;
  onAccessModeChange: (mode: AccessMode) => void;
  diffRefreshSignal?: number;
  onOpenFileDiff?: (filePath: string) => void;
  onDiffCountChange?: (count: number) => void;
  onOpenBtw?: (initialPrompt?: string) => Promise<void> | void;
  onStartGoal?: (goal: string) => Promise<void>;
  onStopGoal?: (threadId: string) => Promise<void>;
  onSetTeamMode?: (threadId: string, enabled: boolean) => Promise<void>;
  threadWorkers?: SwarmTaskItem[];
  onEnhancePrompt?: (draft: string, model?: string) => Promise<string | null>;
  hooks?: HookConfig[];
  onToggleHook?: (id: string, enabled: boolean) => Promise<void>;
  onRefreshHooks?: () => Promise<void>;
  mcpServers?: McpServerConfig[];
  onToggleMcp?: (name: string, enabled: boolean) => Promise<void>;
  onRefreshMcp?: () => Promise<void>;
  swarmPanel?: ReactNode;
  swarmCounts?: { active: number; total: number };
  browserPanel?: ReactNode;
  browserTabCount?: number;
  openCommitments?: Commitment[];
  onStartCommitmentThread?: (commitment: Commitment) => void;
  onMarkCommitmentDone?: (commitment: Commitment) => void;
  onSnoozeCommitment?: (commitment: Commitment) => void;
  onOpenMemoryNote?: (noteId: string) => void;
  onOpenMemoryView?: () => void;
  liveVoiceActive?: boolean;
  onToggleLiveVoice?: () => void;
  liveVoiceBanner?: ReactNode;
}

const STARTER_PROMPTS = [
  "Audit this repository and summarize the architecture",
  "Find and fix failing tests in this workspace",
  "Plan a safe refactor for the main entry module",
  "Review recent git changes for bugs and edge cases",
];

function resolveFrameId(item: ThreadItem): number | null {
  const fid = item.frame_id;
  if (typeof fid === "number" && Number.isSafeInteger(fid) && fid >= 0) {
    return fid;
  }
  return null;
}

function RecoveryBadge({ status }: { status?: string | null }) {
  if (status === "interrupted_by_restart") {
    return (
      <span
        title="This tool was in-flight during a restart and was NOT automatically re-run for safety. Verify workspace state before retrying."
        className="inline-flex items-center gap-1 rounded-full border border-rose-500/40 bg-rose-500/15 px-2 py-0.5 font-mono text-[10px] font-semibold text-rose-200"
      >
        <AlertTriangle className="h-3 w-3" />
        interrupted_by_restart · verify before retry
      </span>
    );
  }
  if (status === "interrupted") {
    return (
      <span
        title="This turn was interrupted mid-stream and recovered from the execution journal."
        className="inline-flex items-center gap-1 rounded-full border border-amber-500/40 bg-amber-500/15 px-2 py-0.5 font-mono text-[10px] font-semibold text-amber-200"
      >
        <RotateCcw className="h-3 w-3" />
        interrupted · journal recovery
      </span>
    );
  }
  return null;
}

type ToolCallItem = Extract<ThreadItem, { kind: "tool_call" }>;
type ToolFilterStatus = "all" | "running" | "done" | "failed";

const TOOL_ARGS_INLINE_MAX = 60;
const TOOL_ARGS_EXPANDED_MAX_CHARS = 1200;
const TOOL_ARGS_EXPANDED_MAX_LINES = 24;
const TOOL_OUTPUT_EXPANDED_MAX_CHARS = 1600;
const TOOL_OUTPUT_EXPANDED_MAX_LINES = 28;

function getToolStatus(item: ToolCallItem): Exclude<ToolFilterStatus, "all"> {
  if (item.status === "interrupted_by_restart") return "failed";
  if (!item.completed && item.status !== "interrupted") return "running";
  if (item.is_error || item.status === "interrupted") return "failed";
  return "done";
}

function formatToolDuration(ms?: number | null): string {
  if (ms == null || !Number.isFinite(ms)) return "";
  if (ms < 1000) return `${Math.round(ms)}ms`;
  return `${(ms / 1000).toFixed(1)}s`;
}

function clampInlineText(raw: string, maxLen: number): string {
  const normalized = raw.replace(/\s+/g, " ").trim();
  if (normalized.length <= maxLen) return normalized;
  return `${normalized.slice(0, Math.max(1, maxLen - 1)).trimEnd()}…`;
}

function formatToolArgsPreview(args: unknown, maxLen = TOOL_ARGS_INLINE_MAX): string {
  if (args == null) return "";
  if (typeof args === "string") {
    return clampInlineText(args, maxLen);
  }
  if (typeof args === "object" && !Array.isArray(args)) {
    const rec = args as Record<string, unknown>;
    const keys = Object.keys(rec);
    if (keys.length === 0) return "";
    if (Array.isArray(rec.invocations)) {
      const names = rec.invocations
        .map((inv) =>
          inv && typeof inv === "object" && "tool_name" in inv
            ? String((inv as { tool_name?: unknown }).tool_name ?? "")
            : "",
        )
        .filter(Boolean);
      const summary =
        names.length > 0
          ? `${rec.invocations.length} calls: ${names.join(", ")}`
          : `${rec.invocations.length} calls`;
      return clampInlineText(summary, maxLen);
    }
    const priorityKeys = [
      "path",
      "file_path",
      "file",
      "command",
      "cmd",
      "query",
      "pattern",
      "url",
      "glob",
      "directory",
      "dir",
      "target",
    ];
    for (const k of priorityKeys) {
      const val = rec[k];
      if (typeof val === "string" && val.trim().length > 0) {
        return clampInlineText(val, maxLen);
      }
    }
    const pairs: string[] = [];
    for (const k of keys.slice(0, 3)) {
      const val = rec[k];
      const valStr =
        typeof val === "string"
          ? val
          : typeof val === "number" || typeof val === "boolean"
            ? String(val)
            : Array.isArray(val)
              ? `[${val.length}]`
              : val && typeof val === "object"
                ? "{…}"
                : "";
      if (valStr) pairs.push(`${k}=${valStr}`);
    }
    if (pairs.length > 0) {
      return clampInlineText(pairs.join(", "), maxLen);
    }
  }
  try {
    return clampInlineText(JSON.stringify(args), maxLen);
  } catch {
    return "";
  }
}

function truncateTextBlock(
  text: string,
  maxChars: number,
  maxLines: number,
): { display: string; isTruncated: boolean; totalLines: number; totalChars: number } {
  const lines = text.split(/\r?\n/);
  const totalLines = lines.length;
  const totalChars = text.length;
  if (totalChars <= maxChars && totalLines <= maxLines) {
    return { display: text, isTruncated: false, totalLines, totalChars };
  }
  let sliced = totalLines > maxLines ? lines.slice(0, maxLines).join("\n") : text;
  if (sliced.length > maxChars) {
    sliced = sliced.slice(0, maxChars);
  }
  return { display: `${sliced}\n…`, isTruncated: true, totalLines, totalChars };
}

function renderToolIcon(toolName: string) {
  const lower = toolName.toLowerCase();
  if (lower.includes("batch")) return <Layers className="h-3.5 w-3.5 shrink-0 text-violet-400" />;
  if (lower.includes("read") || lower.includes("cat") || lower.includes("view")) {
    return <FileText className="h-3.5 w-3.5 shrink-0 text-sky-400" />;
  }
  if (
    lower.includes("write") ||
    lower.includes("edit") ||
    lower.includes("patch") ||
    lower.includes("replace")
  ) {
    return <FileEdit className="h-3.5 w-3.5 shrink-0 text-amber-400" />;
  }
  if (
    lower.includes("search") ||
    lower.includes("grep") ||
    lower.includes("glob") ||
    lower.includes("find")
  ) {
    return <Search className="h-3.5 w-3.5 shrink-0 text-indigo-400" />;
  }
  if (lower.includes("list") || lower.includes("dir") || lower.includes("tree")) {
    return <Folder className="h-3.5 w-3.5 shrink-0 text-sky-300" />;
  }
  if (lower.includes("git")) {
    return <GitBranch className="h-3.5 w-3.5 shrink-0 text-emerald-400" />;
  }
  if (lower.includes("http") || lower.includes("web") || lower.includes("fetch")) {
    return <Globe className="h-3.5 w-3.5 shrink-0 text-cyan-400" />;
  }
  if (lower.includes("shell") || lower.includes("bash") || lower.includes("exec") || lower.includes("run")) {
    return <Terminal className="h-3.5 w-3.5 shrink-0 text-sky-400" />;
  }
  return <Wrench className="h-3.5 w-3.5 shrink-0 text-sky-400" />;
}

function ToolBodyDetails({ item }: { item: ToolCallItem }) {
  const [showFullArgs, setShowFullArgs] = useState(false);
  const [showFullStdout, setShowFullStdout] = useState(false);
  const [showFullStderr, setShowFullStderr] = useState(false);
  const out = item.output;

  const formattedArgs = useMemo(() => {
    if (item.arguments == null) return "";
    if (typeof item.arguments === "string") return item.arguments;
    try {
      return JSON.stringify(item.arguments, null, 2);
    } catch {
      return String(item.arguments);
    }
  }, [item.arguments]);

  const argsTrunc = useMemo(
    () => truncateTextBlock(formattedArgs, TOOL_ARGS_EXPANDED_MAX_CHARS, TOOL_ARGS_EXPANDED_MAX_LINES),
    [formattedArgs],
  );
  const stdoutTrunc = useMemo(
    () =>
      out?.stdout
        ? truncateTextBlock(out.stdout, TOOL_OUTPUT_EXPANDED_MAX_CHARS, TOOL_OUTPUT_EXPANDED_MAX_LINES)
        : null,
    [out?.stdout],
  );
  const stderrTrunc = useMemo(
    () =>
      out?.stderr
        ? truncateTextBlock(out.stderr, TOOL_OUTPUT_EXPANDED_MAX_CHARS, TOOL_OUTPUT_EXPANDED_MAX_LINES)
        : null,
    [out?.stderr],
  );

  return (
    <div className="space-y-2 border-t border-[#2D313A] bg-[#141518] p-3 font-mono text-[11.5px]">
      {formattedArgs && (
        <div>
          <div className="mb-1 flex items-center justify-between text-[10.5px] uppercase tracking-wider text-[#687080]">
            <span>Arguments</span>
            {argsTrunc.isTruncated && (
              <button
                type="button"
                onClick={() => setShowFullArgs((v) => !v)}
                className="font-sans text-[10.5px] normal-case tracking-normal text-indigo-300 hover:text-indigo-200"
              >
                {showFullArgs ? "Show less" : `Show full (${argsTrunc.totalLines} lines)`}
              </button>
            )}
          </div>
          <pre className="max-h-56 overflow-auto whitespace-pre-wrap break-words rounded border border-[#2D313A] bg-[#191B1F] p-2 text-[#ECEEF2]">
            {showFullArgs || !argsTrunc.isTruncated ? formattedArgs : argsTrunc.display}
          </pre>
        </div>
      )}

      {out && (
        <div className="flex flex-wrap items-center gap-2 text-[10.5px] text-[#7D8596]">
          <span className="rounded border border-[#2D313A] bg-[#191B1F] px-1.5 py-0.5 text-[#C5CBD6]">
            exit {out.exit_code ?? "n/a"}
          </span>
          <span>{formatToolDuration(out.duration_ms)}</span>
          <span>
            {out.total_lines} line{out.total_lines === 1 ? "" : "s"} · {out.total_bytes.toLocaleString()} B
          </span>
          {out.truncated && (
            <span className="rounded bg-amber-500/15 px-1.5 py-0.5 text-amber-300">
              harness truncated
            </span>
          )}
        </div>
      )}

      {out?.stdout && stdoutTrunc && (
        <div>
          <div className="mb-1 flex items-center justify-between text-[10.5px] uppercase tracking-wider text-[#687080]">
            <span>stdout</span>
            {stdoutTrunc.isTruncated && (
              <button
                type="button"
                onClick={() => setShowFullStdout((v) => !v)}
                className="font-sans text-[10.5px] normal-case tracking-normal text-indigo-300 hover:text-indigo-200"
              >
                {showFullStdout
                  ? "Show less"
                  : `Show full (${stdoutTrunc.totalLines} lines · ${(stdoutTrunc.totalChars / 1024).toFixed(1)} KB)`}
              </button>
            )}
          </div>
          <pre className="max-h-72 overflow-auto whitespace-pre-wrap break-words rounded border border-[#2D313A] bg-[#191B1F] p-2 text-[#ECEEF2]">
            {showFullStdout || !stdoutTrunc.isTruncated ? out.stdout : stdoutTrunc.display}
          </pre>
        </div>
      )}

      {out?.stderr && stderrTrunc && (
        <div>
          <div className="mb-1 flex items-center justify-between text-[10.5px] uppercase tracking-wider text-rose-400">
            <span>stderr</span>
            {stderrTrunc.isTruncated && (
              <button
                type="button"
                onClick={() => setShowFullStderr((v) => !v)}
                className="font-sans text-[10.5px] normal-case tracking-normal text-rose-300 hover:text-rose-200"
              >
                {showFullStderr ? "Show less" : `Show full (${stderrTrunc.totalLines} lines)`}
              </button>
            )}
          </div>
          <pre className="max-h-60 overflow-auto whitespace-pre-wrap break-words rounded border border-rose-500/25 bg-rose-950/20 p-2 text-rose-200">
            {showFullStderr || !stderrTrunc.isTruncated ? out.stderr : stderrTrunc.display}
          </pre>
        </div>
      )}

      {!out && !item.completed && (
        <div className="flex items-center gap-2 text-[11px] text-indigo-300">
          <span className="spinner-ring h-3 w-3" />
          <span>Running tool…</span>
        </div>
      )}
    </div>
  );
}

function ToolExecutionCard({
  item,
  onFork,
  onRewind,
  canRewind,
}: {
  item: ToolCallItem;
  onFork: () => void;
  onRewind: () => void;
  canRewind: boolean;
}) {
  const [open, setOpen] = useState(false);
  const out = item.output;
  const isRestartInterrupted = item.status === "interrupted_by_restart";
  const isInterrupted = item.status === "interrupted";
  const status = getToolStatus(item);
  const argsPreview = useMemo(() => formatToolArgsPreview(item.arguments, TOOL_ARGS_INLINE_MAX), [item.arguments]);
  const durationLabel = formatToolDuration(out?.duration_ms);

  const statusMeta =
    status === "running"
      ? {
          label: "running",
          dotClass: "bg-indigo-400 animate-pulse",
          badgeClass: "text-indigo-200 border-indigo-500/30 bg-indigo-500/10",
        }
      : status === "failed"
        ? {
            label: isRestartInterrupted ? "halted" : "failed",
            dotClass: "bg-rose-400",
            badgeClass: "text-rose-200 border-rose-500/35 bg-rose-500/10",
          }
        : {
            label: "done",
            dotClass: "bg-emerald-400",
            badgeClass: "text-emerald-200 border-emerald-500/30 bg-emerald-500/10",
          };

  return (
    <div
      className={`group w-full overflow-hidden rounded-lg border bg-[#191B1F] transition-colors ${
        isRestartInterrupted
          ? "border-rose-500/40"
          : isInterrupted
            ? "border-amber-500/35"
            : open
              ? "border-[#3B4252]"
              : "border-[#2D313A] hover:border-[#3A404D]"
      }`}
    >
      <div className="flex w-full items-center gap-1 pr-1.5">
        <button
          type="button"
          aria-expanded={open}
          onClick={() => setOpen((v) => !v)}
          className="flex min-w-0 flex-1 items-center justify-between gap-3 px-3 py-1.5 text-left transition hover:bg-[#202329]"
        >
          <div className="flex min-w-0 flex-1 items-center gap-2 overflow-hidden">
            {renderToolIcon(item.tool_name)}
            <span className="shrink-0 font-mono text-[12px] font-medium text-[#ECEEF2]">
              {item.tool_name}
            </span>
            {argsPreview && (
              <span
                className="min-w-0 truncate font-mono text-[11.5px] text-[#7D8596]"
                title={argsPreview}
              >
                {argsPreview}
              </span>
            )}
            <RecoveryBadge status={item.status} />
          </div>
          <div className="flex shrink-0 items-center gap-2 font-mono text-[11px]">
            <span
              className={`inline-flex items-center gap-1.5 rounded-full border px-2 py-0.5 text-[10.5px] ${statusMeta.badgeClass}`}
            >
              <span className={`h-1.5 w-1.5 rounded-full ${statusMeta.dotClass}`} />
              <span>{statusMeta.label}</span>
            </span>
            {durationLabel && <span className="text-[#9AA2B1]">{durationLabel}</span>}
            {open ? (
              <ChevronDown className="h-3.5 w-3.5 text-[#9AA2B1]" />
            ) : (
              <ChevronRight className="h-3.5 w-3.5 text-[#9AA2B1]" />
            )}
          </div>
        </button>
        <div className="flex shrink-0 items-center gap-0.5">
          <button
            type="button"
            onClick={onFork}
            title="Fork conversation from this tool step"
            className="rounded-md p-1 text-[#9AA2B1] opacity-0 transition hover:bg-[#262A32] hover:text-indigo-300 focus:opacity-100 group-hover:opacity-100"
          >
            <GitBranch className="h-3 w-3" />
          </button>
          <button
            type="button"
            onClick={onRewind}
            disabled={!canRewind}
            title={
              canRewind
                ? "Rewind workspace and transcript to this step"
                : "No persisted frame for this item yet — rewind unavailable"
            }
            className="rounded-md p-1 text-[#9AA2B1] opacity-0 transition hover:bg-[#262A32] hover:text-amber-300 focus:opacity-100 group-hover:opacity-100 disabled:cursor-not-allowed disabled:opacity-30"
          >
            <History className="h-3 w-3" />
          </button>
        </div>
      </div>

      {isRestartInterrupted && (
        <div className="border-t border-rose-500/20 bg-rose-950/20 px-3 py-1.5 text-[11.5px] text-rose-200">
          In-flight tool execution was interrupted by restart and was not blindly re-run. Verify
          workspace state before retrying.
        </div>
      )}

      {open && <ToolBodyDetails item={item} />}
    </div>
  );
}

function ThreadToolsPanel({
  toolCalls,
  onForkFromItem,
  onRewindToItem,
}: {
  toolCalls: ToolCallItem[];
  onForkFromItem?: (item: ToolCallItem) => void;
  onRewindToItem?: (item: ToolCallItem) => void;
}) {
  const [search, setSearch] = useState("");
  const [filter, setFilter] = useState<ToolFilterStatus>("all");
  const [expandedIds, setExpandedIds] = useState<Record<string, boolean>>({});

  const counts = useMemo(() => {
    let running = 0;
    let done = 0;
    let failed = 0;
    let totalDurationMs = 0;
    for (const tc of toolCalls) {
      const s = getToolStatus(tc);
      if (s === "running") running += 1;
      else if (s === "failed") failed += 1;
      else done += 1;
      if (tc.output?.duration_ms) totalDurationMs += tc.output.duration_ms;
    }
    return { all: toolCalls.length, running, done, failed, totalDurationMs };
  }, [toolCalls]);

  const filtered = useMemo(() => {
    const q = search.trim().toLowerCase();
    return toolCalls
      .map((item, idx) => ({ item, index: idx + 1 }))
      .filter(({ item }) => {
        if (filter !== "all" && getToolStatus(item) !== filter) return false;
        if (!q) return true;
        if (item.tool_name.toLowerCase().includes(q)) return true;
        const preview = formatToolArgsPreview(item.arguments, 240).toLowerCase();
        if (preview.includes(q)) return true;
        if (item.output?.stdout?.toLowerCase().includes(q)) return true;
        if (item.output?.stderr?.toLowerCase().includes(q)) return true;
        return false;
      });
  }, [filter, search, toolCalls]);

  const allExpanded =
    filtered.length > 0 && filtered.every(({ item }) => Boolean(expandedIds[item.item_id]));

  const toggleAll = () => {
    if (allExpanded) {
      setExpandedIds({});
    } else {
      const next: Record<string, boolean> = {};
      for (const { item } of filtered) {
        next[item.item_id] = true;
      }
      setExpandedIds(next);
    }
  };

  return (
    <div className="flex min-h-0 w-full flex-1 flex-col overflow-hidden bg-[#141518]">
      <div className="flex w-full flex-wrap items-center justify-between gap-2.5 border-b border-[#2D313A] bg-[#16181D] px-6 py-2.5">
        <div className="relative min-w-[220px] flex-1 max-w-md">
          <Search className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-[#687080]" />
          <input
            type="text"
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            placeholder="Search tool name, arguments, or output…"
            className="w-full rounded-lg border border-[#2D313A] bg-[#101216] py-1.5 pl-8 pr-7 text-xs text-[#ECEEF2] outline-none placeholder:text-[#687080] focus:border-indigo-500/60"
          />
          {search && (
            <button
              type="button"
              onClick={() => setSearch("")}
              title="Clear search"
              className="absolute right-2 top-1/2 -translate-y-1/2 rounded p-0.5 text-[#9AA2B1] hover:text-[#ECEEF2]"
            >
              <X className="h-3 w-3" />
            </button>
          )}
        </div>

        <div className="flex flex-wrap items-center gap-1.5">
          {(
            [
              { id: "all", label: "All", count: counts.all },
              { id: "running", label: "Running", count: counts.running },
              { id: "done", label: "Done", count: counts.done },
              { id: "failed", label: "Failed", count: counts.failed },
            ] as const
          ).map((tab) => {
            const active = filter === tab.id;
            return (
              <button
                key={tab.id}
                type="button"
                onClick={() => setFilter(tab.id)}
                className={`inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1 text-[11.5px] font-medium transition ${
                  active
                    ? "border-indigo-500/50 bg-indigo-500/15 text-indigo-200"
                    : "border-[#2D313A] bg-[#191B1F] text-[#9AA2B1] hover:bg-[#202329] hover:text-[#ECEEF2]"
                }`}
              >
                <span>{tab.label}</span>
                <span className="rounded bg-black/25 px-1 font-mono text-[10px]">{tab.count}</span>
              </button>
            );
          })}
        </div>

        <div className="flex items-center gap-2 text-[11px] font-mono text-[#7D8596]">
          {counts.totalDurationMs > 0 && (
            <span>Total {formatToolDuration(counts.totalDurationMs)}</span>
          )}
          {filtered.length > 0 && (
            <button
              type="button"
              onClick={toggleAll}
              className="rounded-md border border-[#2D313A] bg-[#191B1F] px-2 py-1 font-sans text-[11px] font-medium text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
            >
              {allExpanded ? "Collapse all" : "Expand all"}
            </button>
          )}
        </div>
      </div>

      <div className="min-h-0 w-full flex-1 overflow-y-auto px-6 py-4">
        {toolCalls.length === 0 ? (
          <div className="flex h-full min-h-[220px] w-full flex-col items-center justify-center rounded-xl border border-dashed border-[#2D313A] p-8 text-center">
            <Wrench className="mb-2 h-6 w-6 text-[#687080]" />
            <p className="text-sm font-medium text-[#ECEEF2]">No tool calls in this thread yet</p>
            <p className="mt-1 text-xs text-[#9AA2B1]">
              Tool executions will appear here with searchable arguments, stdout/stderr, exit codes, and timings.
            </p>
          </div>
        ) : filtered.length === 0 ? (
          <div className="flex min-h-[180px] w-full flex-col items-center justify-center rounded-xl border border-dashed border-[#2D313A] p-8 text-center">
            <p className="text-sm font-medium text-[#ECEEF2]">No matching tool calls</p>
            <p className="mt-1 text-xs text-[#9AA2B1]">
              Try clearing your search query or switching the status filter.
            </p>
            <button
              type="button"
              onClick={() => {
                setSearch("");
                setFilter("all");
              }}
              className="mt-3 rounded-lg border border-[#2D313A] bg-[#191B1F] px-3 py-1.5 text-xs font-medium text-[#ECEEF2] transition hover:bg-[#262A32]"
            >
              Reset filters
            </button>
          </div>
        ) : (
          <div className="w-full space-y-2">
            {filtered.map(({ item, index }) => {
              const isOpen = Boolean(expandedIds[item.item_id]);
              const status = getToolStatus(item);
              const out = item.output;
              const argsPreview = formatToolArgsPreview(item.arguments, TOOL_ARGS_INLINE_MAX);
              const durationLabel = formatToolDuration(out?.duration_ms);
              const statusMeta =
                status === "running"
                  ? {
                      label: "running",
                      dotClass: "bg-indigo-400 animate-pulse",
                      badgeClass: "text-indigo-200 border-indigo-500/30 bg-indigo-500/10",
                    }
                  : status === "failed"
                    ? {
                        label: item.status === "interrupted_by_restart" ? "halted" : "failed",
                        dotClass: "bg-rose-400",
                        badgeClass: "text-rose-200 border-rose-500/35 bg-rose-500/10",
                      }
                    : {
                        label: "done",
                        dotClass: "bg-emerald-400",
                        badgeClass: "text-emerald-200 border-emerald-500/30 bg-emerald-500/10",
                      };

              return (
                <div
                  key={item.item_id}
                  className={`w-full overflow-hidden rounded-lg border bg-[#191B1F] transition-colors ${
                    isOpen ? "border-[#3B4252]" : "border-[#2D313A] hover:border-[#3A404D]"
                  }`}
                >
                  <button
                    type="button"
                    aria-expanded={isOpen}
                    onClick={() =>
                      setExpandedIds((prev) => ({
                        ...prev,
                        [item.item_id]: !prev[item.item_id],
                      }))
                    }
                    className="flex w-full items-center justify-between gap-3 px-3.5 py-2 text-left transition hover:bg-[#202329]"
                  >
                    <div className="flex min-w-0 flex-1 items-center gap-2.5 overflow-hidden">
                      <span className="shrink-0 font-mono text-[11px] text-[#687080]">
                        #{index}
                      </span>
                      {renderToolIcon(item.tool_name)}
                      <span className="shrink-0 font-mono text-[12.5px] font-medium text-[#ECEEF2]">
                        {item.tool_name}
                      </span>
                      {argsPreview && (
                        <span
                          className="min-w-0 truncate font-mono text-[11.5px] text-[#7D8596]"
                          title={argsPreview}
                        >
                          {argsPreview}
                        </span>
                      )}
                      <RecoveryBadge status={item.status} />
                    </div>
                    <div className="flex shrink-0 items-center gap-2 font-mono text-[11px]">
                      <span
                        className={`inline-flex items-center gap-1.5 rounded-full border px-2 py-0.5 text-[10.5px] ${statusMeta.badgeClass}`}
                      >
                        <span className={`h-1.5 w-1.5 rounded-full ${statusMeta.dotClass}`} />
                        <span>{statusMeta.label}</span>
                      </span>
                      {out && (
                        <span className="rounded border border-[#2D313A] bg-[#141518] px-1.5 py-0.5 text-[10.5px] text-[#9AA2B1]">
                          exit {out.exit_code ?? "n/a"}
                        </span>
                      )}
                      {durationLabel && <span className="text-[#9AA2B1]">{durationLabel}</span>}
                      {onForkFromItem && (
                        <span
                          role="button"
                          tabIndex={0}
                          onClick={(e) => {
                            e.stopPropagation();
                            onForkFromItem(item);
                          }}
                          onKeyDown={(e) => {
                            if (e.key === "Enter" || e.key === " ") {
                              e.preventDefault();
                              e.stopPropagation();
                              onForkFromItem(item);
                            }
                          }}
                          title="Fork thread from this tool step"
                          className="rounded border border-[#2D313A] bg-[#141518] px-1.5 py-0.5 text-[10.5px] text-[#9AA2B1] transition hover:border-indigo-400/50 hover:text-indigo-200"
                        >
                          Fork
                        </span>
                      )}
                      {onRewindToItem && resolveFrameId(item) !== null && (
                        <span
                          role="button"
                          tabIndex={0}
                          onClick={(e) => {
                            e.stopPropagation();
                            onRewindToItem(item);
                          }}
                          onKeyDown={(e) => {
                            if (e.key === "Enter" || e.key === " ") {
                              e.preventDefault();
                              e.stopPropagation();
                              onRewindToItem(item);
                            }
                          }}
                          title="Rewind thread and files to this tool step"
                          className="rounded border border-[#2D313A] bg-[#141518] px-1.5 py-0.5 text-[10.5px] text-[#9AA2B1] transition hover:border-amber-400/50 hover:text-amber-200"
                        >
                          Rewind
                        </span>
                      )}
                      {isOpen ? (
                        <ChevronDown className="h-3.5 w-3.5 text-[#9AA2B1]" />
                      ) : (
                        <ChevronRight className="h-3.5 w-3.5 text-[#9AA2B1]" />
                      )}
                    </div>
                  </button>
                  {isOpen && <ToolBodyDetails item={item} />}
                </div>
              );
            })}
          </div>
        )}
      </div>
    </div>
  );
}

function estimateThreadItemHeight(item: ThreadItem): number {
  if (item.kind === "user_message") {
    return Math.min(260, 68 + Math.ceil(item.text.length / 100) * 20);
  }
  if (item.kind === "assistant_text") {
    return Math.min(480, 96 + Math.ceil(item.text.length / 95) * 22);
  }
  if (item.kind === "tool_call") {
    return item.status === "interrupted_by_restart" ? 76 : 38;
  }
  return 34;
}

export function ChatView({
  thread,
  threads = [],
  selectedThreadId,
  activeSession,
  connectors = [],
  defaultWorkspace,
  workspaceLabel,
  defaultModel,
  availableModels,
  favoriteModels = [],
  hiddenModels = [],
  onToggleFavoriteModel,
  onToggleHiddenModel,
  onShowAllModels,
  connectorsLoading = false,
  allowMidTurnModelSwitch,
  entityMetaStore,
  virtualizeThreshold,
  showJumpPills,
  draftText,
  onDraftChange,
  onSelectThread,
  onCreateThread,
  onOpenProjectPicker,
  onModelChange,
  modelReasoningPrefs = {},
  onReasoningLevelChange,
  onSendPrompt,
  onSendMessage,
  onCancelTurn,
  onForkThread,
  onRewindThread,
  onCompactThread,
  compactAtTokens,
  onSetCompactAtTokens,
  onSetThreadModel,
  onPlanDag,
  onRunControl,
  onRefreshConnectors,
  onOpenSettings,
  onRunSwarm,
  onStartOAuth,
  onLogoutConnector,
  accessMode,
  onAccessModeChange,
  diffRefreshSignal = 0,
  onOpenFileDiff,
  onDiffCountChange,
  onOpenBtw,
  onStartGoal,
  onStopGoal,
  onSetTeamMode,
  threadWorkers,
  onEnhancePrompt,
  hooks = [],
  onToggleHook,
  onRefreshHooks,
  mcpServers = [],
  onToggleMcp,
  onRefreshMcp,
  swarmPanel,
  swarmCounts,
  browserPanel,
  browserTabCount = 0,
  openCommitments = [],
  onStartCommitmentThread,
  onMarkCommitmentDone,
  onSnoozeCommitment,
  onOpenMemoryNote,
  onOpenMemoryView,
  liveVoiceActive = false,
  onToggleLiveVoice,
  liveVoiceBanner,
}: ChatViewProps) {
  const [chatSubtab, setChatSubtab] = useState<"chat" | "tools">("chat");
  const [followChat, setFollowChat] = useState<boolean>(() => {
    try {
      const saved = window.localStorage.getItem("darkhorse.chat.follow.v1");
      return saved === null ? true : saved === "1";
    } catch {
      return true;
    }
  });
  const toggleFollowChat = useCallback((checked: boolean) => {
    setFollowChat(checked);
    try {
      window.localStorage.setItem("darkhorse.chat.follow.v1", checked ? "1" : "0");
    } catch {
      void 0;
    }
  }, []);
  const [swarmOpen, setSwarmOpen] = useState(false);
  const [browserOpen, setBrowserOpen] = useState(false);
  const [compactPopoverOpen, setCompactPopoverOpen] = useState(false);
  const compactPopoverRef = useRef<HTMLDivElement | null>(null);
  const [busy, setBusy] = useState(false);
  const [mode, setMode] = useState<ComposerMode>("chat");
  const [slashNotice, setSlashNotice] = useState<{ title: string; body: string } | null>(null);
  const [activeSlashDismissed, setActiveSlashDismissed] = useState(false);
  const [activeSlashIndex, setActiveSlashIndex] = useState(0);
  const [activeAtDismissed, setActiveAtDismissed] = useState(false);
  const [activeAtIndex, setActiveAtIndex] = useState(0);
  const [attachments, setAttachments] = useState<ComposerAttachment[]>([]);
  const [goalMode, setGoalMode] = useState(false);
  const [skillDraft, setSkillDraft] = useState<{ draft: SkillDraft; threadId: string } | null>(
    null,
  );
  const [draftingSkill, setDraftingSkill] = useState(false);
  const [stoppingGoal, setStoppingGoal] = useState(false);
  const [autoResponder, setAutoResponder] = useState(false);
  const [showAutoResponderModal, setShowAutoResponderModal] = useState(false);
  const [enhancingPrompt, setEnhancingPrompt] = useState(false);
  const [activeDrag, setActiveDrag] = useState(false);
  const activeFileInputRef = useRef<HTMLInputElement | null>(null);
  const prevStreamingRef = useRef(false);
  const userCancelledRef = useRef(false);
  const autoResponderStepsRef = useRef(0);
  const activeThread = thread;
  const items = activeThread?.items ?? [];
  const activeTurnId = activeThread?.active_turn_id ?? null;
  const threadToolCalls = useMemo(() => {
    const combined: ToolCallItem[] = [];
    for (const item of items) {
      if (item.kind === "tool_call") {
        combined.push(item);
      } else if (item.kind === "assistant_text" && item.text) {
        const { tools } = parseRichTranscript(item.text, item.item_id);
        if (tools.length > 0) {
          combined.push(
            ...extractedToolsToToolCallItems(tools, item.timestamp, item.turn_id),
          );
        }
      }
    }
    return combined;
  }, [items]);
  const chatVisibleItems = useMemo(
    () => items.filter((item) => item.kind !== "tool_call"),
    [items],
  );
  const activeTurnToolCalls = useMemo(
    () =>
      activeTurnId
        ? threadToolCalls.filter((tc) => tc.turn_id === activeTurnId)
        : threadToolCalls,
    [activeTurnId, threadToolCalls],
  );
  const runningToolCount = useMemo(
    () => activeTurnToolCalls.filter((tc) => getToolStatus(tc) === "running").length,
    [activeTurnToolCalls],
  );
  const latestRunningTool = useMemo(
    () =>
      [...activeTurnToolCalls].reverse().find((tc) => getToolStatus(tc) === "running") ?? null,
    [activeTurnToolCalls],
  );
  const draftKey = activeThread?.summary.thread_id ?? selectedThreadId ?? "__default__";
  const isStreaming = Boolean(activeThread?.active_turn_id);
  const awaitingAssistantText =
    isStreaming && chatVisibleItems[chatVisibleItems.length - 1]?.kind === "user_message";

  const threadModel = (
    activeThread?.active_model ||
    activeThread?.summary.active_model ||
    ""
  ).trim();
  const fallbackModel = (
    (defaultModel && availableModels.includes(defaultModel) ? defaultModel : "") ||
    availableModels[0] ||
    defaultModel ||
    ""
  ).trim();
  const hasRealModels = availableModels.length > 0 || Boolean(threadModel);
  const activeModel = threadModel || fallbackModel;
  const [windowPrefs, setWindowPrefs] = useState(loadContextWindowPrefs);
  const pendingModel = hasRealModels
    ? activeThread?.pending_model || activeThread?.summary.pending_model || null
    : null;

  const modelChoices = useMemo(() => {
    const map = new Map<string, string>();
    for (const m of availableModels) {
      const trimmed = m?.trim();
      if (trimmed && !map.has(trimmed)) map.set(trimmed, trimmed);
    }
    if (activeModel?.trim() && !map.has(activeModel)) map.set(activeModel, activeModel);
    if (pendingModel?.trim() && !map.has(pendingModel)) map.set(pendingModel, pendingModel);
    return Array.from(map.entries()).map(([value, label]) => ({ value, label }));
  }, [activeModel, availableModels, pendingModel]);

  const freebuffConnector = useMemo(
    () =>
      connectors.find(
        (c) =>
          c.provider.kind === "custom" &&
          c.provider.name.trim().toLowerCase() === "freebuff",
      ) ?? null,
    [connectors],
  );
  const freebuffUsage = freebuffConnector?.connected ? freebuffConnector.usage ?? null : null;
  const activeSlashProvider = useMemo(
    () => detectActiveSlashProvider(pendingModel || activeModel),
    [activeModel, pendingModel],
  );
  const activeWorkspace = activeThread?.summary.workspace_dir ?? defaultWorkspace ?? null;
  const effectiveActiveModel = (pendingModel || activeModel || "").trim();
  const effectiveModelLower = effectiveActiveModel.toLowerCase();
  const isFreebuffActive = useMemo(() => {
    if (!freebuffConnector?.connected || !effectiveActiveModel) return false;
    if (
      effectiveModelLower.startsWith("freebuff") ||
      effectiveModelLower.includes("fbc/")
    ) {
      return true;
    }
    const freebuffModels = new Set(
      [
        freebuffConnector.model,
        ...(freebuffConnector.available_models ?? []),
      ]
        .filter((m): m is string => Boolean(m && m.trim()))
        .map((m) => m.trim().toLowerCase()),
    );
    if (!freebuffModels.has(effectiveModelLower)) return false;
    const ownedByOther = connectors.some((c) => {
      if (!c.connected) return false;
      if (c.provider.kind === "custom" && c.provider.name.trim().toLowerCase() === "freebuff") {
        return false;
      }
      return (
        c.model?.trim().toLowerCase() === effectiveModelLower ||
        (c.available_models ?? []).some((m) => m.trim().toLowerCase() === effectiveModelLower)
      );
    });
    return !ownedByOther;
  }, [connectors, effectiveActiveModel, effectiveModelLower, freebuffConnector]);
  const visibleFreebuffUsage = isFreebuffActive ? freebuffUsage : null;
  const terminalModelLower = (isStreaming ? activeModel : effectiveActiveModel)
    .trim()
    .toLowerCase();
  const isFreebuffTerminalMode =
    Boolean(freebuffConnector?.connected) &&
    ((isFreebuffActive && !isStreaming) ||
      terminalModelLower.startsWith("freebuff/") ||
      terminalModelLower === "freebuff" ||
      terminalModelLower.includes("fbc/"));
  const [freebuffEndsAtMs, setFreebuffEndsAtMs] = useState<number | null>(null);
  const [freebuffCountdownLabel, setFreebuffCountdownLabel] = useState<string | null>(null);

  useEffect(() => {
    const mins = visibleFreebuffUsage?.active_mins_left;
    const activeCount = visibleFreebuffUsage?.active_sessions ?? 0;
    if (activeCount > 0 && mins != null && mins > 0) {
      setFreebuffEndsAtMs(Date.now() + mins * 60_000);
    } else if (isFreebuffActive && isStreaming && !freebuffEndsAtMs) {
      setFreebuffEndsAtMs(Date.now() + 60 * 60_000);
    } else if (activeCount === 0 && !isStreaming) {
      setFreebuffEndsAtMs(null);
      setFreebuffCountdownLabel(null);
    }
  }, [
    freebuffEndsAtMs,
    isFreebuffActive,
    isStreaming,
    visibleFreebuffUsage?.active_mins_left,
    visibleFreebuffUsage?.active_sessions,
  ]);

  useEffect(() => {
    if (!freebuffEndsAtMs) {
      setFreebuffCountdownLabel(null);
      return;
    }
    const tick = () => {
      const secs = Math.max(0, Math.floor((freebuffEndsAtMs - Date.now()) / 1000));
      const m = Math.floor(secs / 60);
      const s = secs % 60;
      setFreebuffCountdownLabel(`${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`);
    };
    tick();
    const id = window.setInterval(tick, 1000);
    return () => window.clearInterval(id);
  }, [freebuffEndsAtMs]);

  const lastFreebuffRefreshTurnRef = useRef<string | null>(null);
  useEffect(() => {
    if (!isFreebuffActive || !isStreaming) return;
    const turnKey = activeTurnId ?? "__active__";
    if (lastFreebuffRefreshTurnRef.current === turnKey) return;
    lastFreebuffRefreshTurnRef.current = turnKey;
    void onRefreshConnectors?.();
  }, [activeTurnId, isFreebuffActive, isStreaming, onRefreshConnectors]);

  const { mention: activeAtMention, matches: activeAtMatches } = useAtFileMention(
    draftText,
    activeWorkspace,
    activeAtDismissed ||
      (draftText.trimStart().startsWith("/") && !draftText.trimStart().includes("\n")),
  );
  const showActiveAtMenu = Boolean(activeAtMention) && activeAtMatches.length > 0;

  const applyActiveAt = (relPath: string) => {
    if (!activeAtMention) return;
    const before = draftText.slice(0, activeAtMention.startIndex);
    onDraftChange(draftKey, `${before}@${relPath} `);
    setActiveAtDismissed(true);
    setActiveAtIndex(0);
  };

  const handleAddAttachments = useCallback((items: ComposerAttachment[]) => {
    setAttachments((prev) => [...prev, ...items]);
  }, []);

  const handleRemoveAttachment = useCallback((id: string) => {
    setAttachments((prev) => prev.filter((item) => item.id !== id));
  }, []);

  const handleActiveFiles = async (files: FileList | File[]) => {
    if (files.length === 0) return;
    const parsed = await readUploadedFiles(files);
    if (parsed.length > 0) handleAddAttachments(parsed);
  };

  const handleToggleAutoResponder = useCallback((nextChecked: boolean) => {
    if (!nextChecked) {
      setAutoResponder(false);
      autoResponderStepsRef.current = 0;
      return;
    }
    let alreadySeen = false;
    try {
      alreadySeen = localStorage.getItem("darkhorse.autoResponderNoticeSeen") === "1";
    } catch {
      alreadySeen = false;
    }
    setAutoResponder(true);
    autoResponderStepsRef.current = 0;
    if (!alreadySeen) {
      setShowAutoResponderModal(true);
    }
  }, []);

  const handleConfirmAutoResponderModal = () => {
    try {
      localStorage.setItem("darkhorse.autoResponderNoticeSeen", "1");
    } catch {
      void 0;
    }
    setShowAutoResponderModal(false);
    setAutoResponder(true);
  };

  const handleCancelAutoResponderModal = () => {
    setShowAutoResponderModal(false);
    setAutoResponder(false);
  };

  const handleEnhanceCurrentPrompt = useCallback(async () => {
    const trimmed = draftText.trim();
    if (!trimmed || !onEnhancePrompt || enhancingPrompt) return;
    setEnhancingPrompt(true);
    try {
      const enhanced = await onEnhancePrompt(trimmed, effectiveActiveModel || undefined);
      if (enhanced && enhanced.trim()) {
        onDraftChange(draftKey, enhanced.trim());
      }
    } finally {
      setEnhancingPrompt(false);
    }
  }, [draftKey, draftText, effectiveActiveModel, enhancingPrompt, onDraftChange, onEnhancePrompt]);

  useEffect(() => {
    const wasStreaming = prevStreamingRef.current;
    prevStreamingRef.current = isStreaming;
    if (!wasStreaming || isStreaming) return;
    if (userCancelledRef.current) {
      userCancelledRef.current = false;
      return;
    }
    if (!autoResponder || !activeThread) return;
    const activeGoalStatus = activeThread.active_goal?.status;
    if (activeGoalStatus === "running" || activeGoalStatus === "reviewing") return;
    if (autoResponderStepsRef.current >= 10) {
      setAutoResponder(false);
      return;
    }
    autoResponderStepsRef.current += 1;
    const tid = activeThread.summary.thread_id;
    const modelForContinue = effectiveActiveModel || undefined;
    const timer = window.setTimeout(() => {
      void onSendPrompt(
        tid,
        "Continue working on the remaining steps from your last response. Verify your changes with tests or checks, and if everything is fully complete, state clearly that the task is finished.",
        modelForContinue,
      );
    }, 600);
    return () => window.clearTimeout(timer);
  }, [activeThread, autoResponder, effectiveActiveModel, isStreaming, onSendPrompt]);
  const activeSlashTyping = useMemo(() => {
    const trimmed = draftText.trimStart();
    return trimmed.startsWith("/") && !trimmed.includes("\n") && !/\s/.test(trimmed);
  }, [draftText]);
  const activeSlashMatches = useMemo(
    () =>
      activeSlashTyping && !activeSlashDismissed
        ? filterSlashCommands(draftText, activeSlashProvider).slice(0, 8)
        : [],
    [activeSlashDismissed, activeSlashProvider, activeSlashTyping, draftText],
  );
  const showActiveSlashMenu = activeSlashMatches.length > 0;

  const activeProviderKind = useMemo((): ProviderKind => {
    switch (activeSlashProvider) {
      case "freebuff":
        return { kind: "custom", name: "freebuff" };
      case "open_ai":
        return { kind: "open_ai" };
      case "open_ai_compatible":
        return { kind: "open_ai_compatible" };
      default:
        return { kind: "anthropic" };
    }
  }, [activeSlashProvider]);

  const applyActiveSlash = (cmd: SlashCommandDef) => {
    const next = cmd.takesArgs ? `${cmd.command} ` : cmd.command;
    onDraftChange(draftKey, next);
    setActiveSlashDismissed(true);
    setActiveSlashIndex(0);
  };

  const executeSlashCommand = async (raw: string): Promise<boolean> => {
    const parsed = parseSlashInput(raw);
    if (!parsed) return false;
    const { command, args } = parsed;

    if (command === "/help") {
      const visible =
        activeSlashProvider === "all"
          ? SLASH_COMMANDS
          : SLASH_COMMANDS.filter((c) => c.scope === "all" || c.scope === activeSlashProvider);
      const lines = visible.map(
        (c) => `${c.usage.padEnd(22)} [${scopeLabel(c.scope)}] ${c.description}`,
      );
      setSlashNotice({
        title: `Slash Commands · Active provider: ${scopeLabel(activeSlashProvider)}`,
        body: lines.join("\n"),
      });
      return true;
    }

    if (command === "/usage" || command === "/cost") {
      if (onRefreshConnectors) {
        await onRefreshConnectors().catch(() => {});
      }
      const lines: string[] = [];
      if (freebuffUsage) {
        lines.push(
          `Freebuff Today: ${freebuffUsage.daily_left_label ?? "n/a"}${freebuffUsage.daily_limit_hours != null ? ` / ${freebuffUsage.daily_limit_hours}h` : ""} left${freebuffUsage.daily_reset_at ? ` (resets ${new Date(freebuffUsage.daily_reset_at).toLocaleString()})` : ""}`,
        );
        if (freebuffUsage.monthly_left_hours != null && freebuffUsage.monthly_limit_hours != null) {
          lines.push(`Freebuff Monthly: ${freebuffUsage.monthly_left_hours} / ${freebuffUsage.monthly_limit_hours} hours left`);
        }
        if (freebuffUsage.active_sessions != null) {
          lines.push(
            `Freebuff Running: ${freebuffUsage.active_sessions} session(s)${freebuffUsage.active_mins_left != null ? ` (${freebuffUsage.active_mins_left} min left)` : ""}`,
          );
        }
        if (freebuffUsage.plan_status) {
          lines.push(`Freebuff Plan: ${freebuffUsage.plan_status}`);
        }
      } else {
        lines.push("Freebuff usage: not connected or offline (connect Freebuff CLI in Settings → Connectors & MCP).");
      }
      if (telemetry) {
        lines.push(
          `Thread Tokens: ${telemetry.input_tokens.toLocaleString()} in · ${telemetry.output_tokens.toLocaleString()} out · ${telemetry.cached_input_tokens.toLocaleString()} cached`,
        );
        if (telemetry.cost_micro_usd != null) {
          lines.push(`Estimated Cost: $${(telemetry.cost_micro_usd / 1_000_000).toFixed(4)}`);
        }
      }
      setSlashNotice({ title: "Usage & Quota", body: lines.join("\n") });
      return true;
    }

    if (command === "/status") {
      const conn = connectors.find(
        (c) =>
          (activeProviderKind.kind === "custom" &&
            c.provider.kind === "custom" &&
            c.provider.name.toLowerCase() === activeProviderKind.name.toLowerCase()) ||
          c.provider.kind === activeProviderKind.kind,
      );
      const lines = [
        `Active Model: ${activeModel}${pendingModel ? ` (next turn: ${pendingModel})` : ""}`,
        `Provider: ${scopeLabel(activeSlashProvider)} · ${conn?.connected ? `Connected (${conn.account_label ?? conn.auth_mode})` : "Not connected"}`,
        `Context: ${contextTokens.toLocaleString()} / ${Math.round(maxContextTokens / 1000)}k tok`,
        freebuffUsage?.summary_text ? `Freebuff: ${freebuffUsage.summary_text}` : null,
      ].filter(Boolean);
      setSlashNotice({ title: "Session Status", body: lines.join("\n") });
      return true;
    }

    if (command === "/goal") {
      if (!args) {
        setSlashNotice({
          title: "Goal Mode Usage",
          body: "Usage: /goal <objective>\nRuns autonomously, reviewing after each turn and sending follow-ups until the goal is complete.\nUse /goal stop to halt an active goal.",
        });
        return true;
      }
      if (args.toLowerCase() === "stop") {
        if (activeThread && onStopGoal) {
          await onStopGoal(activeThread.summary.thread_id);
        } else {
          setSlashNotice({ title: "No Active Goal", body: "There is no active thread to stop." });
        }
        return true;
      }
      if (onStartGoal) {
        await onStartGoal(args);
      }
      return true;
    }

    if (command === "/btw") {
      await onOpenBtw?.(args || undefined);
      return true;
    }

    if (command === "/models") {
      setSlashNotice({
        title: "Available Models",
        body:
          modelChoices.length > 0
            ? modelChoices.map((m) => `${m.value === activeModel ? "• " : "  "}${m.value} — ${m.label}`).join("\n")
            : "Connect a provider in Settings",
      });
      return true;
    }

    if (command === "/model") {
      if (!args) {
        setSlashNotice({
          title: "Current Model",
          body: `Active: ${activeModel}. Usage: /model <model-id>`,
        });
        return true;
      }
      await handleModelChange(args);
      setSlashNotice({
        title: "Model Updated",
        body: isStreaming
          ? `Queued model switch to ${args} for your next turn.`
          : `Switched active model to ${args}.`,
      });
      return true;
    }

    if (command === "/fork") {
      const lastItem = activeThread?.items[activeThread.items.length - 1];
      if (!activeThread || !lastItem) {
        setSlashNotice({ title: "Fork Unavailable", body: "Send at least one message before forking." });
        return true;
      }
      await onForkThread(activeThread.summary.thread_id, lastItem.item_id);
      setSlashNotice({ title: "Thread Forked", body: "Created a branched thread from the latest message." });
      return true;
    }

    if (command === "/new" || command === "/clear") {
      onDraftChange(draftKey, "");
      if (command === "/new") {
        onCreateThread();
      } else {
        setSlashNotice({ title: "Cleared", body: "Composer cleared." });
      }
      return true;
    }

    if (command === "/plan") {
      if (!args) {
        setSlashNotice({ title: "Usage", body: "Usage: /plan <goal>" });
        return true;
      }
      await onPlanDag(args);
      return true;
    }

    if (command === "/team") {
      if (!activeThread) {
        setSlashNotice({
          title: "Team Mode Unavailable",
          body: "Open or create a chat thread before toggling Team Mode.",
        });
        return true;
      }
      const lowerArg = args.trim().toLowerCase();
      const nextEnabled =
        lowerArg === "off" || lowerArg === "false" || lowerArg === "disable"
          ? false
          : lowerArg === "on" || lowerArg === "true" || lowerArg === "enable"
            ? true
            : !activeThread.team_mode;
      if (onSetTeamMode) {
        await onSetTeamMode(activeThread.summary.thread_id, nextEnabled);
      }
      if (nextEnabled) {
        setSwarmOpen(true);
      }
      setSlashNotice({
        title: nextEnabled ? "Team Mode Enabled" : "Team Mode Disabled",
        body: nextEnabled
          ? "This chat is now a Team Lead and can spawn subagents in parallel."
          : "Returned this chat to single-agent mode.",
      });
      return true;
    }

    if (command === "/swarm") {
      setSwarmOpen(true);
      if (activeThread && onSetTeamMode && !activeThread.team_mode) {
        await onSetTeamMode(activeThread.summary.thread_id, true);
      }
      if (!args) {
        setSlashNotice({
          title: "Team Mode Enabled",
          body: "Team Mode is active. Send a prompt or use /swarm <goal> to delegate work to subagents.",
        });
        return true;
      }
      if (activeThread) {
        await onSendPrompt(
          activeThread.summary.thread_id,
          `[TEAM MODE — USE SUBAGENTS]\n${args}\n\nDecompose this work and use spawn_team / spawn_subagent to delegate parallel exploration, implementation, and verification across subagents, then synthesize the final result here.`,
          activeModel || undefined,
        );
      } else if (onRunSwarm) {
        await onRunSwarm(args);
      }
      return true;
    }

    if (command === "/memory") {
      onOpenSettings?.("memory");
      return true;
    }

    if (command === "/compact") {
      if (!activeThread) {
        setSlashNotice({
          title: "Compact Unavailable",
          body: "Open a thread with messages before compacting context.",
        });
        return true;
      }
      if (!onCompactThread) {
        setSlashNotice({
          title: "Compact Unavailable",
          body: "Compaction RPC is not connected.",
        });
        return true;
      }
      try {
        const res = await onCompactThread(activeThread.summary.thread_id, args || undefined);
        setSlashNotice({
          title: res.compacted ? "Context Compacted" : "Nothing to Compact",
          body: res.compacted
            ? `Reduced thread context from ${res.before_tokens.toLocaleString()} → ${res.after_tokens.toLocaleString()} tokens.${res.summary ? `\n${res.summary}` : ""}`
            : `Thread currently uses ${res.before_tokens.toLocaleString()} tokens (too short to compact further).`,
        });
      } catch (err) {
        setSlashNotice({
          title: "Compact Failed",
          body: err instanceof Error ? err.message : String(err),
        });
      }
      return true;
    }

    if (command === "/permissions" || command === "/approvals" || command === "/diff") {
      onOpenSettings?.("diffs");
      return true;
    }

    if (command === "/import") {
      onOpenSettings?.("connectors");
      return true;
    }

    if (command === "/review") {
      const target = args ? ` focusing on ${args}` : "";
      const prompt = `Review the recent git changes in this workspace${target} and report any bugs, regressions, or edge cases.`;
      if (activeThread) {
        await onSendPrompt(activeThread.summary.thread_id, prompt, activeModel || undefined);
      } else if (onSendMessage) {
        await onSendMessage(prompt, mode);
      }
      return true;
    }

    if (command === "/init") {
      const prompt = "Inspect this repository and summarize or initialize project instructions (AGENTS.md / CLAUDE.md).";
      if (activeThread) {
        await onSendPrompt(activeThread.summary.thread_id, prompt, activeModel || undefined);
      } else if (onSendMessage) {
        await onSendMessage(prompt, mode);
      }
      return true;
    }

    if (command === "/settings" || command === "/endpoint") {
      onOpenSettings?.("connectors");
      return true;
    }

    if (command === "/login") {
      if (onStartOAuth) {
        await onStartOAuth(activeProviderKind);
        setSlashNotice({
          title: "Browser Sign-In Started",
          body: `Started sign-in for ${scopeLabel(activeSlashProvider)}.`,
        });
      }
      return true;
    }

    if (command === "/logout") {
      if (onLogoutConnector) {
        await onLogoutConnector(activeProviderKind);
        setSlashNotice({
          title: "Signed Out",
          body: `Signed out ${scopeLabel(activeSlashProvider)}.`,
        });
      }
      return true;
    }

    if (command === "/doctor") {
      if (onRefreshConnectors) {
        await onRefreshConnectors().catch(() => {});
      }
      const lines = connectors.map((c) => {
        const name = c.provider.kind === "custom" ? c.provider.name : c.provider.kind;
        const usageStr = c.usage?.summary_text ? ` · ${c.usage.summary_text}` : "";
        return `${c.connected ? "✓" : "✗"} ${name}: ${c.connected ? c.account_label ?? c.auth_mode : c.error ?? "not connected"}${usageStr}`;
      });
      setSlashNotice({
        title: "Provider Diagnostics",
        body: lines.length > 0 ? lines.join("\n") : "No connectors loaded yet.",
      });
      return true;
    }

    return false;
  };

  const handleSend = async () => {
    const text = draftText.trim();
    if (!text && attachments.length === 0) return;
    setBusy(true);
    try {
      if (attachments.length === 0 && parseSlashInput(text)) {
        const handledLocally = await executeSlashCommand(text);
        if (handledLocally) {
          onDraftChange(draftKey, "");
          return;
        }
      }
      const attachmentBlock = formatAttachmentsForPrompt(attachments);
      const finalPrompt = [attachmentBlock, text].filter(Boolean).join("\n\n");
      if (goalMode && onStartGoal) {
        await onStartGoal(finalPrompt);
        onDraftChange(draftKey, "");
        setAttachments([]);
        setGoalMode(false);
        return;
      }
      if (onSendMessage && mode !== "chat") {
        await onSendMessage(finalPrompt, mode);
        onDraftChange(draftKey, "");
        setAttachments([]);
        return;
      }
      if (!activeThread) {
        if (onSendMessage) {
          await onSendMessage(finalPrompt, mode);
          onDraftChange(draftKey, "");
          setAttachments([]);
        }
        return;
      }
      await onSendPrompt(activeThread.summary.thread_id, finalPrompt, activeModel || undefined);
      onDraftChange(draftKey, "");
      setAttachments([]);
    } finally {
      setBusy(false);
    }
  };

  const handlePlan = async () => {
    const text = draftText.trim();
    if (!text) return;
    setBusy(true);
    try {
      await onPlanDag(text);
      onDraftChange(draftKey, "");
    } finally {
      setBusy(false);
    }
  };

  const handleModelChange = async (nextModel: string) => {
    if (!nextModel) return;
    if (!activeThread) {
      onModelChange?.(nextModel);
      return;
    }
    await onSetThreadModel(activeThread.summary.thread_id, nextModel);
  };

  const handleStarter = async (starter: string) => {
    setBusy(true);
    try {
      if (onSendMessage && mode !== "chat") {
        await onSendMessage(starter, mode);
        return;
      }
      if (activeThread) {
        await onSendPrompt(activeThread.summary.thread_id, starter, activeModel || undefined);
      } else if (onSendMessage) {
        await onSendMessage(starter, mode);
      }
    } finally {
      setBusy(false);
    }
  };

  const getItemKey = useCallback((item: ThreadItem) => item.item_id, []);

  const renderItem = useCallback(
    (item: ThreadItem, _index: number) => {
      const threadId = activeThread?.summary.thread_id;
      const frameId = resolveFrameId(item);
      const forkThis = () => {
        if (threadId) {
          void onForkThread(threadId, item.item_id);
        }
      };
      const rewindThis = () => {
        if (threadId && frameId !== null) {
          void onRewindThread(threadId, frameId);
        }
      };

      if (item.kind === "user_message") {
        return (
          <div className="group flex items-start justify-end gap-1.5">
            <div className="mt-2 flex items-center gap-0.5">
              <button
                type="button"
                onClick={forkThis}
                title="Fork conversation from this message"
                className="rounded-md p-1.5 text-[#9AA2B1] opacity-0 transition hover:bg-[#262A32] hover:text-indigo-300 focus:opacity-100 group-hover:opacity-100"
              >
                <GitBranch className="h-3.5 w-3.5" />
              </button>
              <button
                type="button"
                onClick={rewindThis}
                disabled={frameId === null}
                title={
                  frameId === null
                    ? "No persisted frame yet — rewind unavailable"
                    : "Rewind workspace and transcript to this message"
                }
                className="rounded-md p-1.5 text-[#9AA2B1] opacity-0 transition hover:bg-[#262A32] hover:text-amber-300 focus:opacity-100 group-hover:opacity-100 disabled:cursor-not-allowed disabled:opacity-30"
              >
                <History className="h-3.5 w-3.5" />
              </button>
            </div>
            <div className="max-w-[82%] rounded-2xl border border-indigo-500/30 bg-[#262A32] px-4 py-2.5 text-sm text-[#ECEEF2]">
              {item.text}
            </div>
          </div>
        );
      }

      if (item.kind === "assistant_text") {
        const isInterrupted =
          item.status === "interrupted" || item.status === "interrupted_by_restart";
        return (
          <div
            className={`group studio-card relative px-4 py-3.5 ${
              isInterrupted ? "border-amber-500/35" : ""
            }`}
          >
            <div className="mb-1.5 flex items-center justify-between gap-2">
              <div className="flex items-center gap-2">
                <span className="font-mono text-[10px] uppercase tracking-wider text-[#9AA2B1]">
                  Assistant
                </span>
                <RecoveryBadge status={item.status} />
              </div>
              <div className="flex items-center gap-1">
                <button
                  type="button"
                  onClick={forkThis}
                  title="Fork conversation from this message"
                  className="inline-flex items-center gap-1 rounded-md px-2 py-1 text-[11px] text-[#9AA2B1] opacity-0 transition hover:bg-[#262A32] hover:text-indigo-300 focus:opacity-100 group-hover:opacity-100"
                >
                  <GitBranch className="h-3 w-3" />
                  <span>Fork</span>
                </button>
                <button
                  type="button"
                  onClick={rewindThis}
                  disabled={frameId === null}
                  title={
                    frameId === null
                      ? "No persisted frame yet — rewind unavailable"
                      : "Rewind workspace and transcript to this message"
                  }
                  className="inline-flex items-center gap-1 rounded-md px-2 py-1 text-[11px] text-[#9AA2B1] opacity-0 transition hover:bg-[#262A32] hover:text-amber-300 focus:opacity-100 group-hover:opacity-100 disabled:cursor-not-allowed disabled:opacity-30"
                >
                  <History className="h-3 w-3" />
                  <span>Rewind</span>
                </button>
              </div>
            </div>
            <MarkdownBlock
              text={item.text}
              sourceId={item.item_id}
              onOpenToolsTab={() => setChatSubtab("tools")}
              onSendFollowup={(prompt) => void handleStarter(prompt)}
            />
            {onOpenMemoryNote && (() => {
              const citations = parseMemoryCitations(item.text);
              if (citations.length === 0) return null;
              return (
                <div className="mt-2.5 flex flex-wrap gap-1.5 border-t border-white/[0.06] pt-2">
                  {citations.map((cit, idx) => (
                    <button
                      key={`${cit.noteId}-${idx}`}
                      type="button"
                      onClick={() => onOpenMemoryNote(cit.noteId)}
                      className="inline-flex items-center gap-1 rounded-full border border-indigo-400/30 bg-indigo-500/15 px-2.5 py-0.5 font-mono text-[10px] text-indigo-200 transition hover:bg-indigo-500/25"
                    >
                      <span className="h-1.5 w-1.5 rounded-full bg-indigo-400" />
                      <span>{cit.title}</span>
                      {cit.date && <span className="text-indigo-300/70">· {cit.date}</span>}
                    </button>
                  ))}
                </div>
              );
            })()}
          </div>
        );
      }

      if (item.kind === "tool_call") {
        return (
          <ToolExecutionCard
            item={item}
            onFork={forkThis}
            onRewind={rewindThis}
            canRewind={frameId !== null}
          />
        );
      }

      return (
        <div className="group flex items-center justify-center gap-2 px-2 text-center font-mono text-[11px] text-[#9AA2B1]">
          <RecoveryBadge status={item.status} />
          <span>{item.text}</span>
          <button
            type="button"
            onClick={forkThis}
            title="Fork conversation from this frame"
            className="rounded p-1 text-[#9AA2B1] opacity-0 transition hover:bg-[#262A32] hover:text-indigo-300 focus:opacity-100 group-hover:opacity-100"
          >
            <GitBranch className="h-3 w-3" />
          </button>
          <button
            type="button"
            onClick={rewindThis}
            disabled={frameId === null}
            title={
              frameId === null
                ? "No persisted frame yet — rewind unavailable"
                : "Rewind workspace and transcript to this frame"
            }
            className="rounded p-1 text-[#9AA2B1] opacity-0 transition hover:bg-[#262A32] hover:text-amber-300 focus:opacity-100 group-hover:opacity-100 disabled:cursor-not-allowed disabled:opacity-30"
          >
            <History className="h-3 w-3" />
          </button>
        </div>
      );
    },
    [activeThread?.summary.thread_id, onForkThread, onOpenMemoryNote, onRewindThread],
  );

  const recovery = activeThread?.recovery;
  const telemetry = activeThread?.telemetry;
  const turnCount = activeThread?.summary.turn_count ?? 0;
  const isGoalActive =
    activeThread?.active_goal?.status === "running" ||
    activeThread?.active_goal?.status === "reviewing";

  useEffect(() => {
    if (!isGoalActive) {
      setStoppingGoal(false);
    }
  }, [activeThread?.summary.thread_id, isGoalActive]);

  const handleStopActiveGoal = useCallback(async () => {
    if (!activeThread || stoppingGoal) return;
    userCancelledRef.current = true;
    setStoppingGoal(true);
    try {
      const tid = activeThread.summary.thread_id;
      const turnId = activeThread.active_turn_id;
      if (onStopGoal) {
        await onStopGoal(tid);
      }
      if (turnId) {
        await onCancelTurn(tid, turnId);
      }
    } finally {
      setStoppingGoal(false);
    }
  }, [activeThread, onCancelTurn, onStopGoal, stoppingGoal]);

  const contextTokens = telemetry?.context_tokens ?? 0;
  const userWindow = windowPrefs[activeModel] ?? null;
  const knownWindow = userWindow ?? telemetry?.context_window ?? null;
  const maxContextTokens =
    knownWindow ??
    Math.max(modelMaxContextTokens(activeModel), telemetry?.max_context_tokens ?? 0);
  const modelDefaultCompact = clampCompactTokens(activeModel, null, knownWindow);
  const minCompactTokens = clampCompactTokens(activeModel, 1, knownWindow);
  const effectiveCompactTokens = clampCompactTokens(activeModel, compactAtTokens, knownWindow);
  const handleContextWindowChange = (raw: string) => {
    const next = withModelWindow(windowPrefs, activeModel, Number(raw));
    saveContextWindowPrefs(next);
    setWindowPrefs(next);
  };
  const isCustomCompact = compactAtTokens != null;
  const compactThresholdPct =
    maxContextTokens > 0
      ? Math.min(100, Math.round((effectiveCompactTokens / maxContextTokens) * 100))
      : 80;

  useEffect(() => {
    if (!compactPopoverOpen) return;
    const onMouseDown = (ev: MouseEvent) => {
      if (compactPopoverRef.current && !compactPopoverRef.current.contains(ev.target as Node)) {
        setCompactPopoverOpen(false);
      }
    };
    const onKeyDown = (ev: KeyboardEvent) => {
      if (ev.key === "Escape") setCompactPopoverOpen(false);
    };
    window.addEventListener("mousedown", onMouseDown);
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("mousedown", onMouseDown);
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [compactPopoverOpen]);
  const tokThreadId = activeThread?.summary.thread_id ?? null;
  const tokTurnId = activeThread?.active_turn_id ?? null;
  const totalAssistantChars = useMemo(() => {
    if (!activeThread) return 0;
    let total = 0;
    for (const item of activeThread.items) {
      if (item.kind === "assistant_text") {
        total += item.text.length;
      }
    }
    return total;
  }, [activeThread]);

  const tokSpeedRef = useRef<{
    threadId: string | null;
    turnId: string | null;
    startMs: number;
    baseOutputTokens: number;
    baseChars: number;
  }>({
    threadId: null,
    turnId: null,
    startMs: 0,
    baseOutputTokens: 0,
    baseChars: 0,
  });
  const [tokPerSec, setTokPerSec] = useState<number | null>(null);

  useEffect(() => {
    if (tokSpeedRef.current.threadId !== tokThreadId) {
      tokSpeedRef.current = {
        threadId: tokThreadId,
        turnId: tokTurnId,
        startMs: tokTurnId ? performance.now() : 0,
        baseOutputTokens: telemetry?.output_tokens ?? 0,
        baseChars: totalAssistantChars,
      };
      setTokPerSec(null);
      return;
    }
    if (tokTurnId && tokSpeedRef.current.turnId !== tokTurnId) {
      tokSpeedRef.current = {
        threadId: tokThreadId,
        turnId: tokTurnId,
        startMs: performance.now(),
        baseOutputTokens: telemetry?.output_tokens ?? 0,
        baseChars: totalAssistantChars,
      };
      setTokPerSec(null);
    }
  }, [tokThreadId, tokTurnId, telemetry?.output_tokens, totalAssistantChars]);

  useEffect(() => {
    const computeRate = () => {
      const ref = tokSpeedRef.current;
      if (!ref.startMs || ref.threadId !== tokThreadId) return;
      const elapsedSec = Math.max(0.25, (performance.now() - ref.startMs) / 1000);
      const exactDelta = Math.max(0, (telemetry?.output_tokens ?? 0) - ref.baseOutputTokens);
      const charEstDelta = Math.max(0, Math.round((totalAssistantChars - ref.baseChars) / 4));
      const deltaTokens = exactDelta > 0 ? exactDelta : charEstDelta;
      if (deltaTokens > 0) {
        setTokPerSec(deltaTokens / elapsedSec);
      }
    };
    computeRate();
    if (!isStreaming) return;
    const timer = window.setInterval(computeRate, 250);
    return () => window.clearInterval(timer);
  }, [tokThreadId, isStreaming, telemetry?.output_tokens, totalAssistantChars]);

  const activeThreadMeta = activeThread && entityMetaStore ? entityMetaStore.threads[activeThread.summary.thread_id] : undefined;
  const activeThreadIconDef = getEntityIconDef(activeThreadMeta?.icon);
  const ActiveThreadIcon = activeThreadIconDef?.Icon;
  const activeThreadColorDef = getEntityColorDef(activeThreadMeta?.color);
  const activeThreadDisplayName = (() => {
    if (activeThreadMeta?.customName?.trim()) return activeThreadMeta.customName.trim();
    if (!activeThread) return "No Thread Selected";
    const explicit = activeThread.summary.title?.trim() ?? "";
    const isGeneric =
      !explicit ||
      explicit === "New Conversation" ||
      explicit === "Untitled" ||
      explicit === activeThread.summary.thread_id;
    if (!isGeneric) return explicit;
    const firstUser = activeThread.items.find((it) => it.kind === "user_message");
    if (firstUser && firstUser.kind === "user_message" && firstUser.text.trim()) {
      const firstLine = firstUser.text.trim().split("\n")[0].trim();
      return firstLine.length > 60 ? `${firstLine.slice(0, 60)}…` : firstLine;
    }
    return explicit || "New Conversation";
  })();
  const hasTelemetryActivity = turnCount > 0 || contextTokens > 0;
  const contextPct =
    hasTelemetryActivity && maxContextTokens > 0
      ? Math.min(100, Math.round((contextTokens / maxContextTokens) * 100))
      : null;
  const costDisplay =
    telemetry?.cost_micro_usd != null
      ? `$${(telemetry.cost_micro_usd / 1_000_000).toFixed(4)}`
      : "—";
  const cacheHitPct =
    telemetry && telemetry.input_tokens > 0
      ? Math.min(100, Math.round((telemetry.cached_input_tokens / telemetry.input_tokens) * 100))
      : turnCount > 0
        ? 0
        : null;
  const contextBarColor =
    contextPct === null
      ? "bg-slate-600"
      : contextPct >= 85
        ? "bg-rose-400"
        : contextPct >= 60
          ? "bg-amber-400"
          : "bg-emerald-400";
  const rawWorkspacePath = workspaceLabel || activeThread?.summary.workspace_dir || defaultWorkspace;
  const workspacePath = rawWorkspacePath ? rawWorkspacePath.replace(/^\\\\\?\\/, "") : rawWorkspacePath;

  const isEmpty = items.length === 0 && !activeThread;

  if (isEmpty) {
    return (
      <div className="flex h-full w-full flex-col items-center justify-center overflow-y-auto px-6 py-10">
        <div className="flex w-full max-w-[780px] flex-col items-center">
          <button
            type="button"
            onClick={onOpenProjectPicker ?? onCreateThread}
            className="mb-4 inline-flex items-center gap-1.5 rounded-full border border-[#2D313A] bg-[#202329] px-3 py-1 text-[13px] text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
          >
            <Folder className="h-3.5 w-3.5" />
            <span>{workspacePath ? workspacePath : "Select workspace"}</span>
          </button>
          <h1 className="mb-6 text-center text-[28px] font-semibold tracking-tight text-[#ECEEF2]">
            What are we building?
          </h1>
          {slashNotice && (
            <div className="mb-3 w-full max-w-[780px] rounded-xl border border-indigo-400/30 bg-[#191B1F] px-4 py-3 text-left text-[12.5px] text-[#ECEEF2]">
              <div className="mb-1 flex items-center justify-between gap-2">
                <strong className="font-semibold text-indigo-200">{slashNotice.title}</strong>
                <button
                  type="button"
                  onClick={() => setSlashNotice(null)}
                  className="rounded p-0.5 text-[#9AA2B1] hover:bg-[#262A32] hover:text-[#ECEEF2]"
                >
                  <X className="h-3.5 w-3.5" />
                </button>
              </div>
              <pre className="whitespace-pre-wrap font-mono text-[11.5px] leading-relaxed text-[#9AA2B1]">
                {slashNotice.body}
              </pre>
            </div>
          )}
          {onOpenFileDiff && (
            <div className="mx-auto w-full max-w-[780px]">
              <FileEditsBubble
                workspacePath={defaultWorkspace ?? null}
                refreshSignal={diffRefreshSignal + turnCount}
                onSelectFile={onOpenFileDiff}
                onCountChange={onDiffCountChange}
              />
            </div>
          )}
          <ComposerCard
            value={draftText}
            onChange={(value) => onDraftChange(draftKey, value)}
            mode={mode}
            onModeChange={setMode}
            goalMode={goalMode}
            onToggleGoalMode={onStartGoal ? () => setGoalMode((v) => !v) : undefined}
            autoResponder={autoResponder}
            onToggleAutoResponder={handleToggleAutoResponder}
            enhancingPrompt={enhancingPrompt}
            onEnhancePrompt={onEnhancePrompt ? () => void handleEnhanceCurrentPrompt() : undefined}
            accessMode={accessMode}
            onAccessModeChange={onAccessModeChange}
            model={activeModel}
            availableModels={availableModels}
            favoriteModels={favoriteModels}
            hiddenModels={hiddenModels}
            onToggleFavorite={onToggleFavoriteModel}
            onToggleHidden={onToggleHiddenModel}
            onShowAllModels={onShowAllModels}
            connectorsLoading={connectorsLoading}
            pendingModel={pendingModel}
            onModelChange={(model) => void handleModelChange(model)}
            reasoningLevel={resolveReasoningLevelForModel(activeModel, modelReasoningPrefs)}
            onReasoningLevelChange={
              onReasoningLevelChange
                ? (level) => onReasoningLevelChange(activeModel, level)
                : undefined
            }
            isStreaming={isStreaming}
            busy={busy}
            contextTokens={contextTokens}
            maxTokens={maxContextTokens}
            freebuffUsage={visibleFreebuffUsage}
            workspacePath={activeWorkspace}
            attachments={attachments}
            onAddAttachments={handleAddAttachments}
            onRemoveAttachment={handleRemoveAttachment}
            onRefreshUsage={() => void onRefreshConnectors?.()}
            onOpenConnectors={() => onOpenSettings?.("connectors")}
            onSubmit={() => void handleSend()}
            onStop={undefined}
            onAttachContext={(fileName) =>
              onDraftChange(
                draftKey,
                draftText ? `${draftText}\n@${fileName} ` : `@${fileName} `,
              )
            }
            hooks={hooks}
            onToggleHook={onToggleHook}
            onRefreshHooks={onRefreshHooks}
            onOpenHooksSettings={() => onOpenSettings?.("hooks")}
            mcpServers={mcpServers}
            onToggleMcp={onToggleMcp}
            onRefreshMcp={onRefreshMcp}
            liveVoiceActive={liveVoiceActive}
            onToggleLiveVoice={onToggleLiveVoice}
            liveVoiceBanner={liveVoiceBanner}
          />
          <div className="mt-4 flex w-full flex-wrap items-center justify-center gap-2">
            {STARTER_PROMPTS.map((starter) => (
              <button
                key={starter}
                type="button"
                onClick={() => void handleStarter(starter)}
                className="rounded-full border border-[#2D313A] bg-[#191B1F] px-3.5 py-1.5 text-[13px] text-[#9AA2B1] transition hover:border-[#4B5565] hover:bg-[#202329] hover:text-[#ECEEF2]"
              >
                {starter}
              </button>
            ))}
          </div>
          {openCommitments.length > 0 &&
            onStartCommitmentThread &&
            onMarkCommitmentDone &&
            onSnoozeCommitment && (
              <OpenLoopsStrip
                commitments={openCommitments}
                onStartThread={onStartCommitmentThread}
                onMarkDone={onMarkCommitmentDone}
                onSnooze={onSnoozeCommitment}
                onOpenMemory={onOpenMemoryView}
              />
            )}
        </div>
      </div>
    );
  }

  const chatAndSwarm = (main: ReactNode) => (
    <div className="flex h-full w-full min-w-0">
      <div className="flex min-w-0 flex-1 flex-col">
        {main}
      </div>
      {browserPanel && browserOpen && (
        <aside className="flex w-[46%] min-w-[360px] max-w-[720px] shrink-0 flex-col overflow-hidden border-l border-[#2D313A] bg-[#141518] transition-all duration-200">
          <div className="flex shrink-0 items-center justify-between border-b border-[#2D313A] px-4 py-2">
            <span className="inline-flex items-center gap-2 text-[13px] font-semibold text-[#ECEEF2]">
              <Globe className="h-4 w-4 text-sky-400" /> Internal Browser
              {browserTabCount > 0 && (
                <span className="rounded-full bg-[#262A32] px-1.5 py-0.5 font-mono text-[10px] text-[#9AA2B1]">
                  {browserTabCount}
                </span>
              )}
            </span>
            <button
              type="button"
              onClick={() => setBrowserOpen(false)}
              title="Close internal browser pane"
              className="rounded-md p-1.5 text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
            >
              <X className="h-4 w-4" />
            </button>
          </div>
          <div className="min-h-0 flex-1 overflow-hidden">{browserPanel}</div>
        </aside>
      )}
      {swarmPanel && swarmOpen && !browserOpen && (
        <aside key={activeSession?.session.id ?? "no-session"} className="flex w-[60%] min-w-[520px] max-w-[1100px] shrink-0 flex-col overflow-hidden border-l border-[#2D313A] bg-[#141518]">
          <div className="flex shrink-0 items-center justify-between border-b border-[#2D313A] px-4 py-2.5">
            <span className="inline-flex items-center gap-2 text-[13px] font-semibold text-[#ECEEF2]">
              <Network className="h-4 w-4 text-violet-300" /> Swarm
              <span className="font-mono text-[11px] font-normal text-[#687080]">
                {activeSession ? activeSession.session.title : "No session"}
              </span>
            </span>
            <button type="button" onClick={() => setSwarmOpen(false)} title="Close swarm pane" className="rounded-md p-1.5 text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]">
              <X className="h-4 w-4" />
            </button>
          </div>
          <div className="min-h-0 flex-1 overflow-hidden">{swarmPanel}</div>
        </aside>
      )}
      <nav
        aria-label="Workspace panel rail"
        className="flex w-11 shrink-0 flex-col items-center gap-1.5 border-l border-[#262A32] bg-[#121419] py-2.5"
      >
        {activeThread && (
          <>
            <button
              type="button"
              onClick={() => setChatSubtab("chat")}
              title="Chat view"
              aria-label="Chat view"
              className={`relative flex h-8 w-8 items-center justify-center rounded-lg transition ${
                chatSubtab === "chat"
                  ? "bg-[#232732] text-[#ECEEF2]"
                  : "text-[#848D9E] hover:bg-[#1C1F28] hover:text-[#ECEEF2]"
              }`}
            >
              <MessageSquare className="h-4 w-4" />
            </button>
            <button
              type="button"
              onClick={() => setChatSubtab(chatSubtab === "tools" ? "chat" : "tools")}
              title={`Tools (${threadToolCalls.length})`}
              aria-label={`Tools (${threadToolCalls.length})`}
              className={`relative flex h-8 w-8 items-center justify-center rounded-lg transition ${
                chatSubtab === "tools"
                  ? "bg-sky-500/20 text-sky-300"
                  : "text-[#848D9E] hover:bg-[#1C1F28] hover:text-sky-300"
              }`}
            >
              <Wrench className="h-4 w-4" />
              {threadToolCalls.length > 0 && (
                <span className="absolute -top-0.5 -right-0.5 flex h-4 min-w-[16px] items-center justify-center rounded-full bg-sky-500 px-1 font-mono text-[9px] font-bold text-white">
                  {threadToolCalls.length > 99 ? "99+" : threadToolCalls.length}
                </span>
              )}
              {runningToolCount > 0 && (
                <span className="absolute bottom-0.5 right-0.5 h-1.5 w-1.5 animate-pulse rounded-full bg-indigo-400" />
              )}
            </button>
            <button
              type="button"
              onClick={() => toggleFollowChat(!followChat)}
              title={followChat ? "Follow chat: ON (click to pause auto-scroll)" : "Follow chat: OFF (click to follow latest)"}
              aria-label="Follow chat"
              aria-pressed={followChat}
              className={`relative flex h-8 w-8 items-center justify-center rounded-lg transition ${
                followChat
                  ? "text-[#ECEEF2] hover:bg-[#1C1F28]"
                  : "text-[#687080] hover:bg-[#1C1F28] hover:text-[#ECEEF2]"
              }`}
            >
              <ArrowDownToLine className="h-4 w-4" />
              {followChat && (
                <span className="absolute bottom-1 right-1 h-1.5 w-1.5 rounded-full bg-emerald-400/80" />
              )}
            </button>
            <div className="my-0.5 h-px w-5 bg-white/[0.08]" />
          </>
        )}
        {browserPanel && (
          <button
            type="button"
            onClick={() => {
              setBrowserOpen((v) => {
                const next = !v;
                if (next) setSwarmOpen(false);
                return next;
              });
            }}
            title="Internal Browser (slides open on right)"
            aria-label="Internal Browser"
            aria-pressed={browserOpen}
            className={`relative flex h-8 w-8 items-center justify-center rounded-lg transition ${
              browserOpen
                ? "bg-sky-500/20 text-sky-300"
                : "text-[#848D9E] hover:bg-[#1C1F28] hover:text-sky-300"
            }`}
          >
            <Globe className="h-4 w-4" />
            {browserTabCount > 0 && (
              <span className="absolute -top-0.5 -right-0.5 flex h-4 min-w-[16px] items-center justify-center rounded-full bg-[#2B3140] px-1 font-mono text-[9px] font-semibold text-[#ECEEF2]">
                {browserTabCount}
              </span>
            )}
          </button>
        )}
        {swarmPanel && (
          <button
            type="button"
            onClick={() => {
              setSwarmOpen((v) => {
                const next = !v;
                if (next) setBrowserOpen(false);
                return next;
              });
            }}
            title={activeSession ? `Swarm for ${activeSession.session.title}` : "Swarm"}
            aria-label="Swarm"
            aria-pressed={swarmOpen}
            className={`relative flex h-8 w-8 items-center justify-center rounded-lg transition ${
              swarmOpen
                ? "bg-violet-500/20 text-violet-300"
                : "text-[#848D9E] hover:bg-[#1C1F28] hover:text-violet-300"
            }`}
          >
            <Network className="h-4 w-4" />
            {swarmCounts && swarmCounts.total > 0 && (
              <span className="absolute -top-0.5 -right-0.5 flex h-4 min-w-[16px] items-center justify-center rounded-full bg-violet-500/80 px-1 font-mono text-[9px] font-bold text-white">
                {swarmCounts.total}
              </span>
            )}
          </button>
        )}
      </nav>
    </div>
  );

  return chatAndSwarm(
    <>
      <div className="flex w-full flex-wrap items-center justify-between gap-3 border-b border-[#2D313A] bg-[#141518] px-6 py-3">
        <div className="flex min-w-0 items-center gap-3">
          {ActiveThreadIcon && (
            <span className={`inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-md border border-[#2D313A] bg-[#191B1F] ${activeThreadColorDef.textClass}`}>
              <ActiveThreadIcon className="h-3.5 w-3.5" />
            </span>
          )}
          <h2 className="truncate text-sm font-semibold text-[#ECEEF2]">{activeThreadDisplayName}</h2>
          {activeThreadMeta?.color && activeThreadMeta.color !== "default" && (
            <span className={`h-2 w-2 shrink-0 rounded-full ${activeThreadColorDef.dotClass}`} title={activeThreadColorDef.label} />
          )}
          {activeThread && (
            <span className="rounded-full border border-[#2D313A] bg-[#191B1F] px-2.5 py-0.5 text-[11px] text-[#9AA2B1]">
              {activeThread.status_label}
            </span>
          )}
          <button
            type="button"
            onClick={onOpenProjectPicker ?? onCreateThread}
            title="Pick or change conversation workspace folder"
            className="inline-flex max-w-[280px] items-center gap-1.5 rounded-full border border-[#2D313A] bg-[#191B1F] px-2.5 py-0.5 font-mono text-[11px] text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
          >
            <Folder className="h-3 w-3 shrink-0" />
            <span className="truncate">{workspacePath || "Default workspace"}</span>
          </button>
          {activeThread?.summary.parent_thread_id && (
            <button
              type="button"
              onClick={() => onSelectThread(activeThread.summary.parent_thread_id!)}
              title={`Branched from ${activeThread.summary.parent_thread_id}`}
              className="inline-flex items-center gap-1 rounded-full border border-indigo-500/30 bg-indigo-500/10 px-2 py-0.5 text-[11px] text-indigo-300 transition hover:bg-indigo-500/20"
            >
              <GitBranch className="h-3 w-3" />
              <span>Fork</span>
            </button>
          )}
          {threads.length > 1 && (
            <select
              value={activeThread?.summary.thread_id ?? ""}
              onChange={(e) => onSelectThread(e.target.value)}
              className="rounded-md border border-[#2D313A] bg-[#191B1F] px-2 py-1 text-xs text-[#9AA2B1] outline-none"
            >
              {threads.map((t) => (
                <option key={t.summary.thread_id} value={t.summary.thread_id}>
                  {t.summary.title || t.summary.thread_id}
                </option>
              ))}
            </select>
          )}
        </div>

        <div className="flex flex-wrap items-center gap-2">
          {openCommitments.length > 0 &&
            onStartCommitmentThread &&
            onMarkCommitmentDone &&
            onSnoozeCommitment && (
              <OpenLoopsStrip
                commitments={openCommitments}
                compactPill
                onStartThread={onStartCommitmentThread}
                onMarkDone={onMarkCommitmentDone}
                onSnooze={onSnoozeCommitment}
                onOpenMemory={onOpenMemoryView}
              />
            )}
          {activeThread && (
            <>
              <ModelPicker
                model={activeModel}
                availableModels={availableModels}
                pendingModel={pendingModel}
                onSelect={(next) => void handleModelChange(next)}
                placement="bottom"
                disabled={!hasRealModels || (!allowMidTurnModelSwitch && isStreaming)}
                favoriteModels={favoriteModels}
                hiddenModels={hiddenModels}
                onToggleFavorite={onToggleFavoriteModel}
                onToggleHidden={onToggleHiddenModel}
                onShowAllModels={onShowAllModels}
              />
              {hasRealModels && onReasoningLevelChange && (
                <ReasoningLevelPicker
                  model={activeModel}
                  value={resolveReasoningLevelForModel(activeModel, modelReasoningPrefs)}
                  onChange={(level) => onReasoningLevelChange(activeModel, level)}
                  disabled={!allowMidTurnModelSwitch && isStreaming}
                />
              )}
            </>
          )}

          {isGoalActive && (
            <button
              type="button"
              disabled={stoppingGoal}
              onClick={() => void handleStopActiveGoal()}
              className="inline-flex items-center gap-1.5 rounded-lg border border-rose-500/35 bg-rose-500/15 px-2.5 py-1.5 text-xs font-medium text-rose-300 transition hover:bg-rose-500/25 disabled:opacity-50"
            >
              {stoppingGoal ? (
                <Loader2 className="h-3 w-3 animate-spin" />
              ) : (
                <Square className="h-3 w-3" />
              )}
              <span>{stoppingGoal ? "Stopping…" : "Stop Goal"}</span>
            </button>
          )}
          {onOpenBtw && (
            <button
              type="button"
              onClick={() => void onOpenBtw()}
              title="Open /btw Side Chat for this conversation"
              className="inline-flex items-center gap-1.5 rounded-lg border border-[#2D313A] bg-[#191B1F] px-2.5 py-1.5 text-xs font-medium text-[#9AA2B1] transition hover:border-indigo-400/45 hover:bg-indigo-500/15 hover:text-indigo-200"
            >
              <span className="font-mono">/btw</span>
            </button>
          )}
          <button
            type="button"
            onClick={() => void onCreateThread()}
            className="inline-flex items-center gap-1.5 rounded-lg border border-[#2D313A] bg-[#191B1F] px-2.5 py-1.5 text-xs font-medium text-[#ECEEF2] transition hover:bg-[#262A32]"
          >
            <Plus className="h-3.5 w-3.5" />
            <span>New Thread</span>
          </button>
        </div>
      </div>

      {activeThread?.active_goal && (
        <div
          className={`flex w-full flex-wrap items-center justify-between gap-3 border-b px-6 py-2 text-xs ${
            activeThread.active_goal.status === "completed"
              ? "border-emerald-500/30 bg-emerald-500/10 text-emerald-200"
              : activeThread.active_goal.status === "stopped"
                ? "border-amber-500/30 bg-amber-500/10 text-amber-200"
                : "border-indigo-500/35 bg-indigo-500/10 text-indigo-100"
          }`}
        >
          <div className="flex min-w-0 flex-1 items-center gap-2.5">
            <CheckeredFlagIcon
              className={`h-4 w-4 shrink-0 ${
                activeThread.active_goal.status === "running" ||
                activeThread.active_goal.status === "reviewing"
                  ? "animate-pulse text-amber-300"
                  : activeThread.active_goal.status === "completed"
                    ? "text-emerald-300"
                    : "text-amber-300"
              }`}
            />
            <div className="min-w-0 flex-1">
              <div className="flex flex-wrap items-center gap-2">
                <span className="font-mono text-[10.5px] font-semibold uppercase tracking-wider">
                  {activeThread.active_goal.status === "reviewing"
                    ? `Goal Reviewing · ${activeThread.active_goal.iteration}/${activeThread.active_goal.max_iterations}`
                    : activeThread.active_goal.status === "running"
                      ? `Goal Loop · ${activeThread.active_goal.iteration}/${activeThread.active_goal.max_iterations}`
                      : activeThread.active_goal.status === "completed"
                        ? `Goal Complete (${activeThread.active_goal.iteration} iter)`
                        : `Goal Stopped (${activeThread.active_goal.iteration} iter)`}
                </span>
                <span className="truncate font-medium text-[#ECEEF2]" title={activeThread.active_goal.goal}>
                  {activeThread.active_goal.goal}
                </span>
              </div>
              {activeThread.active_goal.last_summary && (
                <div className="mt-0.5 truncate text-[11px] opacity-85" title={activeThread.active_goal.last_summary}>
                  {activeThread.active_goal.last_summary}
                </div>
              )}
            </div>
          </div>
          {isGoalActive && onStopGoal && (
            <button
              type="button"
              disabled={stoppingGoal}
              onClick={() => void handleStopActiveGoal()}
              className="inline-flex shrink-0 items-center gap-1.5 rounded-lg border border-rose-500/40 bg-rose-500/20 px-2.5 py-1 text-[11.5px] font-semibold text-rose-200 transition hover:bg-rose-500/30 disabled:opacity-50"
            >
              {stoppingGoal ? (
                <Loader2 className="h-3 w-3 animate-spin" />
              ) : (
                <Square className="h-3 w-3" />
              )}
              <span>{stoppingGoal ? "Stopping…" : "Stop Goal"}</span>
            </button>
          )}
        </div>
      )}

      {activeThread && (activeThread.team_mode || (threadWorkers && threadWorkers.length > 0)) && (
        <div className="flex w-full flex-wrap items-center justify-between gap-2 border-b border-violet-500/25 bg-violet-500/[0.08] px-6 py-2 text-xs text-violet-100">
          <div className="flex min-w-0 flex-1 flex-wrap items-center gap-2">
            <span className="inline-flex shrink-0 items-center gap-1.5 rounded-full border border-violet-400/35 bg-violet-500/20 px-2 py-0.5 font-mono text-[10.5px] font-semibold uppercase tracking-wider text-violet-200">
              <Network className="h-3 w-3" />
              Team Mode
            </span>
            {threadWorkers && threadWorkers.length > 0 ? (
              <div className="flex min-w-0 flex-wrap items-center gap-1.5">
                {threadWorkers.slice(0, 5).map((w) => (
                  <span
                    key={w.id}
                    title={`${w.role}: ${w.current_action}`}
                    className={`inline-flex max-w-[260px] items-center gap-1.5 rounded-md border px-2 py-0.5 text-[11px] ${
                      w.status === "running"
                        ? "border-sky-400/35 bg-sky-500/15 text-sky-200"
                        : w.status === "done"
                          ? "border-emerald-400/30 bg-emerald-500/10 text-emerald-200"
                          : w.status === "failed"
                            ? "border-rose-400/35 bg-rose-500/15 text-rose-200"
                            : "border-amber-400/30 bg-amber-500/10 text-amber-200"
                    }`}
                  >
                    <span
                      className={`h-1.5 w-1.5 shrink-0 rounded-full ${
                        w.status === "running"
                          ? "animate-pulse bg-sky-400"
                          : w.status === "done"
                            ? "bg-emerald-400"
                            : w.status === "failed"
                              ? "bg-rose-400"
                              : "bg-amber-400"
                      }`}
                    />
                    <span className="font-mono text-[10px] uppercase opacity-80">{w.role}</span>
                    <span className="truncate">{w.current_action}</span>
                  </span>
                ))}
              </div>
            ) : (
              <span className="text-[11.5px] text-violet-200/80">
                Lead agent can spawn subagents and choose connected sub-models automatically.
              </span>
            )}
          </div>
          {swarmPanel && (
            <button
              type="button"
              onClick={() => setSwarmOpen((v) => !v)}
              className="shrink-0 rounded-lg border border-violet-400/35 bg-violet-500/20 px-2.5 py-1 text-[11px] font-medium text-violet-100 transition hover:bg-violet-500/30"
            >
              {swarmOpen ? "Hide Team Board" : "View Team Board"}
            </button>
          )}
        </div>
      )}

      {recovery &&
        (recovery.rehydrated_approvals > 0 ||
          recovery.auto_resumed_turns > 0 ||
          recovery.interrupted_tools > 0) && (
          <div className="flex w-full flex-wrap items-center justify-between gap-2 border-b border-amber-500/25 bg-amber-500/10 px-6 py-2 text-xs text-amber-200">
            <div className="flex items-center gap-2">
              <RotateCcw className="h-3.5 w-3.5 shrink-0 text-amber-300" />
              <span>
                <strong>Execution Journal Recovered:</strong>{" "}
                {recovery.summary ||
                  `${recovery.auto_resumed_turns} auto-resumed turn(s), ${recovery.rehydrated_approvals} re-hydrated approval(s), ${recovery.interrupted_tools} interrupted tool(s) requiring verification.`}
              </span>
            </div>
          </div>
        )}

      {!activeThread ? (
        <div className="flex min-h-0 w-full flex-1 items-center justify-center p-6">
          <div className="studio-card flex w-full flex-col items-center justify-center p-10 text-center">
            <p className="text-sm font-medium text-[#ECEEF2]">Start a conversation with DarkHorse</p>
            <p className="mt-1 text-xs text-[#9AA2B1]">
              Create a thread to stream assistant deltas, inspect tool executions, fork branches,
              or plan a session Task DAG through MasterController.
            </p>
            <button
              type="button"
              onClick={() => void onCreateThread()}
              className="mt-4 inline-flex items-center gap-1.5 rounded-lg bg-[#ECEEF2] px-3.5 py-2 text-xs font-semibold text-[#141518] transition hover:bg-white"
            >
              <Plus className="h-3.5 w-3.5" /> Create Thread
            </button>
          </div>
        </div>
      ) : chatSubtab === "tools" ? (
        <ThreadToolsPanel
          toolCalls={threadToolCalls}
          onForkFromItem={(item) => {
            if (!activeThread) return;
            void onForkThread(activeThread.summary.thread_id, item.item_id);
          }}
          onRewindToItem={(item) => {
            const frameId = resolveFrameId(item);
            if (!activeThread || frameId === null) return;
            void onRewindThread(activeThread.summary.thread_id, frameId);
          }}
        />
      ) : isFreebuffTerminalMode ? (
        <EmbeddedTerminal
          key={activeThread.summary.thread_id}
          sessionId={activeThread.summary.thread_id}
          cwd={workspacePath}
          command="freebuff"
          title="Freebuff CLI Terminal"
        />
      ) : activeThread.items.length === 0 ? (
        <div className="flex min-h-0 w-full flex-1 flex-col items-center justify-center overflow-y-auto px-6 py-10">
          <div className="flex w-full max-w-[780px] flex-col items-center">
            <div className="mb-6 w-full rounded-xl border border-dashed border-[#2D313A] px-6 py-5 text-center text-[13px] text-[#9AA2B1]">
              Ready when you are — type a message below to get started.
            </div>
            {slashNotice && (
              <div className="mb-4 w-full rounded-xl border border-indigo-400/30 bg-[#191B1F] px-3.5 py-2.5 text-[12px] text-[#ECEEF2]">
                <div className="mb-1 flex items-center justify-between gap-2">
                  <strong className="font-semibold text-indigo-200">{slashNotice.title}</strong>
                  <button
                    type="button"
                    onClick={() => setSlashNotice(null)}
                    className="rounded p-0.5 text-[#9AA2B1] hover:bg-[#262A32] hover:text-[#ECEEF2]"
                  >
                    <X className="h-3.5 w-3.5" />
                  </button>
                </div>
                <pre className="whitespace-pre-wrap font-mono text-[11.5px] leading-relaxed text-[#9AA2B1]">
                  {slashNotice.body}
                </pre>
              </div>
            )}
            {onOpenFileDiff && (
              <FileEditsBubble
                workspacePath={
                  activeThread?.summary.workspace_dir ?? defaultWorkspace ?? null
                }
                refreshSignal={diffRefreshSignal + (telemetry?.tool_calls ?? 0) + turnCount}
                onSelectFile={onOpenFileDiff}
                onCountChange={onDiffCountChange}
              />
            )}
            <ComposerCard
              value={draftText}
              onChange={(value) => onDraftChange(draftKey, value)}
              mode={mode}
              onModeChange={setMode}
              goalMode={goalMode}
              onToggleGoalMode={onStartGoal ? () => setGoalMode((v) => !v) : undefined}
              autoResponder={autoResponder}
              onToggleAutoResponder={handleToggleAutoResponder}
              enhancingPrompt={enhancingPrompt}
              onEnhancePrompt={onEnhancePrompt ? () => void handleEnhanceCurrentPrompt() : undefined}
              accessMode={accessMode}
              onAccessModeChange={onAccessModeChange}
              model={activeModel}
              availableModels={availableModels}
              hideModelPicker
              favoriteModels={favoriteModels}
              hiddenModels={hiddenModels}
              onToggleFavorite={onToggleFavoriteModel}
              onToggleHidden={onToggleHiddenModel}
              onShowAllModels={onShowAllModels}
              connectorsLoading={connectorsLoading}
              pendingModel={pendingModel}
              onModelChange={(model) => void handleModelChange(model)}
              reasoningLevel={resolveReasoningLevelForModel(activeModel, modelReasoningPrefs)}
              onReasoningLevelChange={
                onReasoningLevelChange
                  ? (level) => onReasoningLevelChange(activeModel, level)
                  : undefined
              }
              isStreaming={isStreaming}
              busy={busy}
              contextTokens={contextTokens}
              maxTokens={maxContextTokens}
              freebuffUsage={visibleFreebuffUsage}
              workspacePath={activeWorkspace}
              attachments={attachments}
              onAddAttachments={handleAddAttachments}
              onRemoveAttachment={handleRemoveAttachment}
              onRefreshUsage={() => void onRefreshConnectors?.()}
              onOpenConnectors={() => onOpenSettings?.("connectors")}
              onSubmit={() => void handleSend()}
              onStop={
                isGoalActive
                  ? () => void handleStopActiveGoal()
                  : activeThread?.active_turn_id
                    ? () => {
                        userCancelledRef.current = true;
                        void onCancelTurn(
                          activeThread.summary.thread_id,
                          activeThread.active_turn_id!,
                        );
                      }
                    : undefined
              }
              onAttachContext={(fileName) =>
                onDraftChange(
                  draftKey,
                  draftText ? `${draftText}\n@${fileName} ` : `@${fileName} `,
                )
              }
              hooks={hooks}
              onToggleHook={onToggleHook}
              onRefreshHooks={onRefreshHooks}
              onOpenHooksSettings={() => onOpenSettings?.("hooks")}
              mcpServers={mcpServers}
              onToggleMcp={onToggleMcp}
              onRefreshMcp={onRefreshMcp}
              liveVoiceActive={liveVoiceActive}
              onToggleLiveVoice={onToggleLiveVoice}
              liveVoiceBanner={liveVoiceBanner}
            />
            <div className="mt-4 flex w-full flex-wrap items-center justify-center gap-2">
              {STARTER_PROMPTS.map((starter) => (
                <button
                  key={starter}
                  type="button"
                  onClick={() => void handleStarter(starter)}
                  className="rounded-full border border-[#2D313A] bg-[#191B1F] px-3.5 py-1.5 text-[13px] text-[#9AA2B1] transition hover:border-[#4B5565] hover:bg-[#202329] hover:text-[#ECEEF2]"
                >
                  {starter}
                </button>
              ))}
            </div>
          </div>
        </div>
      ) : (
        <div className="flex min-h-0 flex-1 flex-col">
          <VirtualMessageList
            items={chatVisibleItems}
            getKey={getItemKey}
            estimateHeight={estimateThreadItemHeight}
            renderItem={renderItem}
            virtualizeThreshold={virtualizeThreshold}
            showJumpPills={showJumpPills}
            isStreaming={isStreaming}
            followChat={followChat}
            onToggleFollowChat={toggleFollowChat}
            threadKey={activeThread.summary.thread_id}
          />
          {awaitingAssistantText && (
            <div className="mx-auto w-full max-w-4xl px-6 pb-3">
              <div className="studio-card flex flex-wrap items-center gap-2.5 px-4 py-3 text-xs text-[#9AA2B1]">
                <span className="inline-block h-2 w-2 animate-pulse rounded-full bg-indigo-400" />
                <span className="font-mono uppercase tracking-wider text-indigo-300">
                  {latestRunningTool ? `Running ${latestRunningTool.tool_name}…` : "Thinking…"}
                </span>
                {activeTurnToolCalls.length > 0 && (
                  <span className="font-mono text-[11px] text-[#7D8596]">
                    {runningToolCount > 0 ? `${runningToolCount} running · ` : ""}
                    {activeTurnToolCalls.length} tool
                    {activeTurnToolCalls.length === 1 ? "" : "s"}
                  </span>
                )}
                {activeTurnToolCalls.length > 0 && (
                  <button
                    type="button"
                    onClick={() => setChatSubtab("tools")}
                    className="ml-auto rounded-md border border-[#2D313A] bg-[#191B1F] px-2.5 py-1 font-mono text-[11px] text-sky-300 transition hover:border-sky-500/40 hover:bg-sky-500/10"
                  >
                    View tools
                  </button>
                )}
              </div>
            </div>
          )}
        </div>
      )}

      {items.length > 0 && chatSubtab === "chat" && !isFreebuffTerminalMode && (
        <div className="w-full border-t border-[#2D313A] bg-[#141518] px-6 py-3.5">
        {onOpenFileDiff && (
          <FileEditsBubble
            workspacePath={
              activeThread?.summary.workspace_dir ?? defaultWorkspace ?? null
            }
            refreshSignal={
              diffRefreshSignal + (telemetry?.tool_calls ?? 0) + turnCount
            }
            onSelectFile={onOpenFileDiff}
            onCountChange={onDiffCountChange}
          />
        )}
        <div className="mb-2 flex w-full flex-wrap items-center justify-between gap-3 px-0.5 font-mono text-[11px] text-[#9AA2B1]">
          <div className="flex flex-wrap items-center gap-3.5">
            <div ref={compactPopoverRef} className="relative inline-flex items-center">
              <button
                type="button"
                onClick={() => setCompactPopoverOpen((v) => !v)}
                className="inline-flex items-center gap-2 rounded-md px-1.5 py-0.5 transition hover:bg-white/[0.06]"
                title={
                  maxContextTokens > 0
                    ? `Context: ${contextTokens.toLocaleString()} / ${maxContextTokens.toLocaleString()} tokens · auto-compacts at ${formatTokenCount(effectiveCompactTokens)} (${isCustomCompact ? "custom" : "model default"}) — click to adjust`
                    : "Click to configure auto-compact limit"
                }
              >
                <Activity className="h-3 w-3 text-indigo-400" />
                <span>Context</span>
                <span className="h-1.5 w-14 overflow-hidden rounded-full bg-white/[0.08]">
                  <span
                    className={`block h-full rounded-full transition-all ${contextBarColor}`}
                    style={{ width: `${contextPct ?? 0}%` }}
                  />
                </span>
                <span className="text-[#ECEEF2]">
                  {contextPct !== null ? `${contextPct}%` : "—"}
                </span>
                <span className="text-[10px] text-[#7D8596]">
                  · compact @ {formatTokenCount(effectiveCompactTokens)}/{formatTokenCount(maxContextTokens)}
                </span>
              </button>

              {compactPopoverOpen && (
                <div className="absolute bottom-full left-0 z-50 mb-2 w-80 rounded-xl border border-[#2D313A] bg-[#16181D] p-3.5 text-left font-sans text-xs text-[#ECEEF2] shadow-2xl">
                  <div className="mb-2 flex items-center justify-between">
                    <span className="font-semibold text-[#ECEEF2]">Context &amp; Auto-Compact</span>
                    <span className="rounded bg-[#222630] px-1.5 py-0.5 font-mono text-[10px] text-[#9AA2B1]">
                      Max {formatTokenCount(maxContextTokens)}
                    </span>
                  </div>
                  <div className="mb-3 flex items-center justify-between font-mono text-[11px] text-[#9AA2B1]">
                    <span>
                      Used: <strong className="text-[#ECEEF2]">{formatTokenCount(contextTokens)}</strong> / {formatTokenCount(maxContextTokens)}
                    </span>
                    <span>
                      {isCustomCompact ? "Custom" : "Model default"} ({compactThresholdPct}%)
                    </span>
                  </div>
                  <label className="mb-3 block text-[11px] text-[#9AA2B1]">
                    Context window (tokens, blank for automatic)
                    <input
                      type="number"
                      min={1}
                      value={userWindow ?? ""}
                      placeholder={String(maxContextTokens)}
                      disabled={!activeModel}
                      onChange={(e) => handleContextWindowChange(e.target.value)}
                      className="mt-1.5 w-full rounded-md border border-[#2D313A] bg-[#0F1115] px-2 py-1 font-mono text-xs text-[#ECEEF2] outline-none focus:border-indigo-400"
                    />
                  </label>
                  <label className="mb-1.5 block text-[11px] text-[#9AA2B1]">
                    Auto-compact threshold (cannot exceed {formatTokenCount(maxContextTokens)})
                  </label>
                  <input
                    type="range"
                    min={minCompactTokens}
                    max={maxContextTokens}
                    step={
                      maxContextTokens < 32_000
                        ? 256
                        : Math.max(1_000, Math.round(maxContextTokens / 100 / 1_000) * 1_000)
                    }
                    value={effectiveCompactTokens}
                    onChange={(e) => {
                      const next = clampCompactTokens(
                        activeModel,
                        Number(e.target.value),
                        knownWindow,
                      );
                      onSetCompactAtTokens?.(next);
                    }}
                    className="mb-2.5 w-full accent-indigo-500"
                  />
                  <div className="mb-3 flex items-center gap-2">
                    <input
                      type="number"
                      min={Math.round(minCompactTokens / 1_000)}
                      max={Math.round(maxContextTokens / 1_000)}
                      value={Math.round(effectiveCompactTokens / 1_000)}
                      onChange={(e) => {
                        const k = Number(e.target.value);
                        if (Number.isFinite(k) && k > 0) {
                          onSetCompactAtTokens?.(
                            clampCompactTokens(activeModel, k * 1_000, knownWindow),
                          );
                        }
                      }}
                      className="w-24 rounded-md border border-[#2D313A] bg-[#0F1115] px-2 py-1 font-mono text-xs text-[#ECEEF2] outline-none focus:border-indigo-400"
                    />
                    <span className="font-mono text-[11px] text-[#9AA2B1]">
                      k tokens (max {Math.round(maxContextTokens / 1_000)}k)
                    </span>
                  </div>
                  <div className="mb-3 flex flex-wrap gap-1.5">
                    <button
                      type="button"
                      onClick={() => onSetCompactAtTokens?.(null)}
                      className={`rounded-md border px-2 py-1 text-[11px] transition ${
                        !isCustomCompact
                          ? "border-indigo-400/50 bg-indigo-500/20 text-indigo-200"
                          : "border-[#2D313A] bg-[#1E2128] text-[#9AA2B1] hover:text-[#ECEEF2]"
                      }`}
                    >
                      Default ({formatTokenCount(modelDefaultCompact)})
                    </button>
                    {[0.5, 0.75, 1].map((ratio) => {
                      const val = clampCompactTokens(
                        activeModel,
                        Math.floor(maxContextTokens * ratio),
                        knownWindow,
                      );
                      const label = ratio === 1 ? "Max" : `${Math.round(ratio * 100)}%`;
                      return (
                        <button
                          key={label}
                          type="button"
                          onClick={() => onSetCompactAtTokens?.(val)}
                          className="rounded-md border border-[#2D313A] bg-[#1E2128] px-2 py-1 text-[11px] text-[#9AA2B1] transition hover:text-[#ECEEF2]"
                        >
                          {label}
                        </button>
                      );
                    })}
                  </div>
                  {onCompactThread && activeThread && (
                    <button
                      type="button"
                      onClick={() => {
                        setCompactPopoverOpen(false);
                        void onCompactThread(activeThread.summary.thread_id).then((res) => {
                          setSlashNotice({
                            title: res.compacted ? "Context Compacted" : "Nothing to Compact",
                            body: res.compacted
                              ? `Compacted ${res.before_tokens.toLocaleString()} → ${res.after_tokens.toLocaleString()} tokens.${res.summary ? `\n\n${res.summary}` : ""}`
                              : `Thread currently uses ${res.before_tokens.toLocaleString()} tokens (too short to compact further).`,
                          });
                        });
                      }}
                      className="w-full rounded-lg border border-indigo-400/40 bg-indigo-500/20 px-3 py-1.5 text-center text-[11px] font-semibold text-indigo-200 transition hover:bg-indigo-500/30"
                    >
                      Compact Now
                    </button>
                  )}
                </div>
              )}
            </div>

            <div className="inline-flex items-center gap-1" title="Session API cost">
              <DollarSign className="h-3 w-3 text-emerald-400" />
              <span>Cost</span>
              <span className="text-[#ECEEF2]">{costDisplay}</span>
            </div>

            <div className="inline-flex items-center gap-1" title="Prompt cache hit rate">
              <Database className="h-3 w-3 text-sky-400" />
              <span>Cache</span>
              <span className="text-[#ECEEF2]">
                {cacheHitPct !== null ? `${cacheHitPct}% cached` : "—"}
              </span>
            </div>

            <div
              className="inline-flex items-center gap-1"
              title={isStreaming ? "Live generation speed (tokens per second)" : "Last turn generation speed"}
            >
              <Zap
                className={`h-3 w-3 ${isStreaming ? "animate-pulse text-amber-400" : "text-amber-400/80"}`}
              />
              <span>Tok/s</span>
              <span className="text-[#ECEEF2]">
                {tokPerSec !== null
                  ? tokPerSec >= 100
                    ? `${Math.round(tokPerSec)}`
                    : tokPerSec.toFixed(1)
                  : "—"}
              </span>
            </div>
          </div>

          <div className="flex items-center gap-2.5 text-[10.5px] text-[#687080]">
            <span>
              {turnCount > 0 ? `${turnCount} turn${turnCount === 1 ? "" : "s"}` : "0 turns"}
            </span>
            {telemetry && telemetry.tool_calls > 0 && (
              <span>
                {telemetry.tool_calls} tool{telemetry.tool_calls === 1 ? "" : "s"} ·{" "}
                {telemetry.total_tool_duration_ms}ms
              </span>
            )}
          </div>
        </div>

        {slashNotice && (
          <div className="mb-2 w-full rounded-xl border border-indigo-400/30 bg-[#191B1F] px-3.5 py-2.5 text-[12px] text-[#ECEEF2]">
            <div className="mb-1 flex items-center justify-between gap-2">
              <strong className="font-semibold text-indigo-200">{slashNotice.title}</strong>
              <button
                type="button"
                onClick={() => setSlashNotice(null)}
                className="rounded p-0.5 text-[#9AA2B1] hover:bg-[#262A32] hover:text-[#ECEEF2]"
              >
                <X className="h-3.5 w-3.5" />
              </button>
            </div>
            <pre className="whitespace-pre-wrap font-mono text-[11.5px] leading-relaxed text-[#9AA2B1]">
              {slashNotice.body}
            </pre>
          </div>
        )}

        <div
          onDragOver={(e) => {
            e.preventDefault();
            setActiveDrag(true);
          }}
          onDragLeave={() => setActiveDrag(false)}
          onDrop={(e) => {
            e.preventDefault();
            setActiveDrag(false);
            if (e.dataTransfer.files?.length) {
              void handleActiveFiles(e.dataTransfer.files);
            }
          }}
          className={`relative w-full rounded-xl border bg-[#191B1F] p-2.5 transition-colors ${
            activeDrag
              ? "border-indigo-400 bg-[#202430]"
              : goalMode
                ? "border-amber-400/50 focus-within:border-amber-400/70"
                : "border-[#2D313A] focus-within:border-indigo-500/60"
          } ${!hasRealModels && !connectorsLoading ? "opacity-65" : ""}`}
        >
          {goalMode && (
            <div className="mb-1.5 flex items-center gap-1.5 text-[11px] font-medium text-amber-200">
              <CheckeredFlagIcon className="h-3 w-3 text-amber-300" />
              <span>Goal Mode active — runs autonomously until complete</span>
            </div>
          )}
          {!hasRealModels && !connectorsLoading && (
            <div className="mb-2 flex flex-wrap items-center justify-between gap-2 rounded-lg border border-amber-500/30 bg-amber-500/10 px-3 py-1.5 text-[12px] text-amber-200">
              <span>No provider connected — connect a provider in Settings → Connectors &amp; MCP to provide a model.</span>
              <button
                type="button"
                onClick={() => onOpenSettings?.("connectors")}
                className="shrink-0 rounded-md border border-amber-400/40 bg-amber-500/20 px-2.5 py-0.5 text-[11.5px] font-semibold text-amber-100 transition hover:bg-amber-500/30"
              >
                Connect Provider
              </button>
            </div>
          )}
          {showActiveSlashMenu && (
            <div
              role="listbox"
              aria-label="Slash commands"
              style={{ backgroundColor: "#14161c", backdropFilter: "none" }}
              className="absolute bottom-full left-0 right-0 z-50 mb-2 overflow-hidden rounded-xl border border-[#3a404d] shadow-2xl"
            >
              <div className="flex items-center justify-between border-b border-[#2D313A] px-3 py-1.5 text-[11px] text-[#9AA2B1]">
                <span className="inline-flex items-center gap-1.5 font-medium text-[#ECEEF2]">
                  <Terminal className="h-3 w-3 text-indigo-300" />
                  Slash Commands ({scopeLabel(activeSlashProvider)})
                </span>
                <span>↑↓ navigate · Tab/Enter select · Esc close</span>
              </div>
              <div className="max-h-56 overflow-y-auto py-1">
                {activeSlashMatches.map((item, idx) => {
                  const selected = idx === activeSlashIndex;
                  return (
                    <button
                      key={item.command}
                      type="button"
                      role="option"
                      aria-selected={selected}
                      onMouseDown={(e) => {
                        e.preventDefault();
                        applyActiveSlash(item);
                      }}
                      className={`flex w-full items-start justify-between gap-3 px-3 py-2 text-left text-[12px] transition ${
                        selected ? "bg-indigo-500/20 text-[#ECEEF2]" : "text-[#ECEEF2] hover:bg-[#262A32]"
                      }`}
                    >
                      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
                        <span className="font-mono font-semibold text-indigo-300">
                          {item.usage}
                        </span>
                        <span className="whitespace-normal break-words text-[11.5px] leading-snug text-[#9AA2B1]">
                          {item.description}
                        </span>
                      </div>
                      <span className="mt-0.5 shrink-0 rounded bg-[#262A32] px-1.5 py-0.5 text-[10px] font-medium text-[#9AA2B1]">
                        {scopeLabel(item.scope)}
                      </span>
                    </button>
                  );
                })}
              </div>
            </div>
          )}
          {showActiveAtMenu && (
            <AtFileMenu
              matches={activeAtMatches}
              selectedIndex={activeAtIndex}
              onSelect={applyActiveAt}
            />
          )}
          {liveVoiceBanner && <div className="mb-2">{liveVoiceBanner}</div>}
          <AttachmentStrip
            attachments={attachments}
            onRemove={handleRemoveAttachment}
          />
          <input
            ref={activeFileInputRef}
            type="file"
            multiple
            accept="image/*,.txt,.md,.json,.ts,.tsx,.js,.jsx,.rs,.py,.go,.toml,.yaml,.yml,.html,.css,.sql,.csv,.pdf,.log,*/*"
            className="hidden"
            onChange={(e) => {
              if (e.target.files && e.target.files.length > 0) {
                void handleActiveFiles(e.target.files);
                e.target.value = "";
              }
            }}
          />
          <textarea
            rows={2}
            value={draftText}
            onChange={(e) => {
              setActiveSlashDismissed(false);
              setActiveSlashIndex(0);
              setActiveAtDismissed(false);
              setActiveAtIndex(0);
              onDraftChange(draftKey, e.target.value);
            }}
            onPaste={(e) => {
              const items = e.clipboardData?.files;
              if (items && items.length > 0) {
                e.preventDefault();
                void handleActiveFiles(items);
              }
            }}
            onKeyDown={(e) => {
              if (showActiveSlashMenu) {
                if (e.key === "ArrowDown") {
                  e.preventDefault();
                  setActiveSlashIndex((i) => (i + 1) % activeSlashMatches.length);
                  return;
                }
                if (e.key === "ArrowUp") {
                  e.preventDefault();
                  setActiveSlashIndex((i) => (i - 1 + activeSlashMatches.length) % activeSlashMatches.length);
                  return;
                }
                if (e.key === "Escape") {
                  e.preventDefault();
                  setActiveSlashDismissed(true);
                  return;
                }
                if (e.key === "Tab") {
                  e.preventDefault();
                  const chosen = activeSlashMatches[activeSlashIndex];
                  if (chosen) applyActiveSlash(chosen);
                  return;
                }
                if (e.key === "Enter" && !e.shiftKey) {
                  const chosen = activeSlashMatches[activeSlashIndex];
                  if (chosen && draftText.trim().toLowerCase() !== chosen.command) {
                    e.preventDefault();
                    applyActiveSlash(chosen);
                    return;
                  }
                }
              }
              if (showActiveAtMenu) {
                if (e.key === "ArrowDown") {
                  e.preventDefault();
                  setActiveAtIndex((i) => (i + 1) % activeAtMatches.length);
                  return;
                }
                if (e.key === "ArrowUp") {
                  e.preventDefault();
                  setActiveAtIndex((i) => (i - 1 + activeAtMatches.length) % activeAtMatches.length);
                  return;
                }
                if (e.key === "Escape") {
                  e.preventDefault();
                  setActiveAtDismissed(true);
                  return;
                }
                if (e.key === "Tab" || (e.key === "Enter" && !e.shiftKey)) {
                  const chosen = activeAtMatches[activeAtIndex];
                  if (chosen) {
                    e.preventDefault();
                    applyActiveAt(chosen);
                    return;
                  }
                }
              }
              if (e.key === "Enter" && !e.shiftKey) {
                e.preventDefault();
                void handleSend();
              }
            }}
            placeholder={
              goalMode
                ? "Describe the goal to run autonomously until complete… (@ for files, drop/paste images)"
                : activeThread
                  ? "Message DarkHorse… (/ for commands, @ for files, drop or paste images)"
                  : "Create a thread first, type / for slash commands, or enter an objective for Plan DAG..."
            }
            className="w-full resize-none bg-transparent px-1.5 py-1 text-sm text-[#ECEEF2] outline-none placeholder:text-[#687080]"
          />
          <div className="mt-2 flex items-center justify-between gap-2 border-t border-[#2D313A] pt-2">
            <div className="flex min-w-0 flex-wrap items-center gap-1.5">
              <button
                type="button"
                onClick={() => activeFileInputRef.current?.click()}
                title="Upload images or files (or drag-and-drop / paste)"
                className="inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-lg border border-[#2D313A] bg-[#202329] text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
              >
                <Paperclip className="h-3.5 w-3.5" />
              </button>
              <AccessControlPicker
                mode={accessMode}
                onChange={onAccessModeChange}
                compact
              />
              {onToggleHook && (
                <ThreadHooksButton
                  hooks={hooks}
                  onToggleHook={onToggleHook}
                  onRefreshHooks={onRefreshHooks}
                  onOpenHooksSettings={() => onOpenSettings?.("hooks")}
                  compact
                />
              )}
              {onToggleMcp && (
                <ThreadMcpButton
                  mcpServers={mcpServers}
                  onToggleMcp={onToggleMcp}
                  onRefreshMcp={onRefreshMcp}
                  onOpenMcpSettings={() => onOpenSettings?.("connectors")}
                  compact
                />
              )}
              {thread && thread.items.length > 0 && !thread.active_turn_id && (
                <button
                  type="button"
                  disabled={draftingSkill}
                  onClick={() => {
                    const originatingThreadId = thread.summary.thread_id;
                    setDraftingSkill(true);
                    void skillDraftFromThread(originatingThreadId)
                      .then((draft) =>
                        setSkillDraft({ draft, threadId: originatingThreadId }),
                      )
                      .catch((err) => {
                        setSlashNotice({
                          title: "Failed to draft skill",
                          body: err instanceof Error ? err.message : String(err),
                        });
                      })
                      .finally(() => setDraftingSkill(false));
                  }}
                  title="Distill this thread into a reusable SKILL.md draft"
                  className="inline-flex items-center gap-1 rounded-lg border border-[#2D313A] bg-[#202329] px-2 py-1 text-[11.5px] font-medium text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2] disabled:opacity-40"
                >
                  <Wand2 className="h-3 w-3 text-indigo-400" />
                  <span>{draftingSkill ? "Drafting…" : "Save as Skill"}</span>
                </button>
              )}
              {onStartGoal && (
                <button
                  type="button"
                  onClick={() => setGoalMode((v) => !v)}
                  aria-pressed={goalMode}
                  title={
                    goalMode
                      ? "Goal Mode active — click to switch back to normal chat"
                      : "Enable Goal Mode (/goal) — run autonomously until complete"
                  }
                  className={`inline-flex items-center gap-1 rounded-lg border px-2 py-1 text-[11.5px] font-medium transition ${
                    goalMode
                      ? "border-amber-400/50 bg-amber-500/20 text-amber-200"
                      : "border-[#2D313A] bg-[#202329] text-[#9AA2B1] hover:bg-[#262A32] hover:text-[#ECEEF2]"
                  }`}
                >
                  <CheckeredFlagIcon className="h-3.5 w-3.5 shrink-0" />
                  <span>Goal</span>
                </button>
              )}
              {activeThread && onSetTeamMode && (
                <button
                  type="button"
                  onClick={() =>
                    void onSetTeamMode(activeThread.summary.thread_id, !activeThread.team_mode)
                  }
                  aria-pressed={Boolean(activeThread.team_mode)}
                  title={
                    activeThread.team_mode
                      ? "Team Mode ON — lead agent can spawn subagents (/team off)"
                      : "Enable Team Mode (/team) — let this chat spawn subagents and pick sub-models"
                  }
                  className={`inline-flex items-center gap-1 rounded-lg border px-2 py-1 text-[11.5px] font-medium transition ${
                    activeThread.team_mode
                      ? "border-violet-400/50 bg-violet-500/20 text-violet-200"
                      : "border-[#2D313A] bg-[#202329] text-[#9AA2B1] hover:bg-[#262A32] hover:text-[#ECEEF2]"
                  }`}
                >
                  <Network className="h-3.5 w-3.5 shrink-0" />
                  <span>
                    {threadWorkers && threadWorkers.some((w) => w.status === "running")
                      ? `Team · ${threadWorkers.filter((w) => w.status === "running").length}`
                      : "Team"}
                  </span>
                </button>
              )}
              {onEnhancePrompt && (
                <button
                  type="button"
                  disabled={enhancingPrompt || !hasRealModels || !draftText.trim()}
                  onClick={() => void handleEnhanceCurrentPrompt()}
                  title="Enhance prompt with your selected model"
                  className="inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-lg border border-[#2D313A] bg-[#202329] text-indigo-300 transition hover:border-indigo-400/40 hover:bg-[#262A32] hover:text-indigo-200 disabled:opacity-40"
                >
                  {enhancingPrompt ? (
                    <Loader2 className="h-3.5 w-3.5 animate-spin" />
                  ) : (
                    <Wand2 className="h-3.5 w-3.5" />
                  )}
                </button>
              )}
              <label
                title="Auto-responder: automatically keeps prompting your selected model when a turn finishes"
                className={`inline-flex cursor-pointer select-none items-center gap-1.5 rounded-lg border px-2 py-1 text-[11.5px] font-medium transition ${
                  autoResponder
                    ? "border-emerald-500/40 bg-emerald-500/15 text-emerald-200"
                    : "border-[#2D313A] bg-[#202329] text-[#9AA2B1] hover:bg-[#262A32] hover:text-[#ECEEF2]"
                }`}
              >
                <input
                  type="checkbox"
                  checked={autoResponder}
                  onChange={(e) => handleToggleAutoResponder(e.target.checked)}
                  className="h-3 w-3 accent-emerald-400"
                />
                <span>Auto-reply</span>
              </label>
              <button
                type="button"
                disabled={busy || !draftText.trim() || !activeSession}
                onClick={() => void handlePlan()}
                title={
                  activeSession
                    ? `Plan Task DAG for session ${activeSession.session.title}`
                    : "Select a session in the sidebar first"
                }
                className="inline-flex items-center gap-1.5 rounded-lg border border-[#2D313A] bg-[#202329] px-2.5 py-1 text-xs font-medium text-[#ECEEF2] transition hover:border-indigo-400/40 disabled:opacity-40"
              >
                <GitFork className="h-3.5 w-3.5 text-sky-400" />
                Plan DAG
              </button>
              <button
                type="button"
                disabled={busy || !activeSession}
                onClick={() => void onRunControl()}
                title={
                  activeSession
                    ? `Run MasterController for session ${activeSession.session.title}`
                    : "Select a session in the sidebar first"
                }
                className="inline-flex items-center gap-1.5 rounded-lg border border-emerald-500/30 bg-emerald-500/15 px-2.5 py-1 text-xs font-medium text-emerald-300 transition hover:bg-emerald-500/25 disabled:opacity-40"
              >
                <Play className="h-3.5 w-3.5" />
                Run Control
              </button>
              {visibleFreebuffUsage?.daily_left_label && (
                <button
                  type="button"
                  onClick={() => void onRefreshConnectors?.()}
                  title={visibleFreebuffUsage.summary_text ?? "Freebuff hourly usage — click to refresh"}
                  className="inline-flex items-center gap-1.5 rounded-lg border border-emerald-500/35 bg-emerald-500/15 px-2.5 py-1 font-mono text-[11.5px] font-medium text-emerald-200 transition hover:bg-emerald-500/25"
                >
                  <Clock className="h-3.5 w-3.5 shrink-0" />
                  <span>
                    Freebuff: {visibleFreebuffUsage.daily_left_label}
                    {visibleFreebuffUsage.daily_limit_hours != null ? `/${visibleFreebuffUsage.daily_limit_hours}h` : "h"} left
                  </span>
                  {freebuffCountdownLabel && (
                    <span className="rounded bg-sky-500/20 px-1.5 py-[1px] text-sky-200">
                      ⏱ {freebuffCountdownLabel}
                    </span>
                  )}
                  {visibleFreebuffUsage.monthly_left_hours != null && (
                    <span className="text-emerald-300/80">
                      · {visibleFreebuffUsage.monthly_left_hours}h mo
                    </span>
                  )}
                </button>
              )}
            </div>

            <div className="flex shrink-0 items-center gap-1.5">
              {(isGoalActive || activeThread?.active_turn_id) && (
                <button
                  type="button"
                  disabled={stoppingGoal}
                  onClick={() => {
                    if (isGoalActive) {
                      void handleStopActiveGoal();
                      return;
                    }
                    userCancelledRef.current = true;
                    if (activeThread?.active_turn_id) {
                      void onCancelTurn(
                        activeThread.summary.thread_id,
                        activeThread.active_turn_id,
                      );
                    }
                  }}
                  className="inline-flex shrink-0 items-center gap-1.5 rounded-lg border border-rose-500/40 bg-rose-500/20 px-3 py-1.5 text-xs font-semibold text-rose-200 transition hover:bg-rose-500/30 disabled:opacity-50"
                >
                  {stoppingGoal ? (
                    <Loader2 className="h-3.5 w-3.5 animate-spin" />
                  ) : (
                    <Square className="h-3 w-3" />
                  )}
                  <span>{stoppingGoal ? "Stopping…" : isGoalActive ? "Stop Goal" : "Stop"}</span>
                </button>
              )}
              {onToggleLiveVoice && (
                <button
                  type="button"
                  onClick={onToggleLiveVoice}
                  title={
                    liveVoiceActive
                      ? "End Live Voice Call in this chat"
                      : "Talk live with this chat via Sparky (voice dictation + live reply)"
                  }
                  className={`inline-flex shrink-0 items-center gap-1.5 rounded-lg border px-3 py-1.5 text-xs font-semibold transition ${
                    liveVoiceActive
                      ? "border-emerald-400/60 bg-emerald-500/25 text-emerald-100 hover:bg-rose-500/25 hover:text-rose-200"
                      : "border-sky-500/40 bg-sky-500/15 text-sky-200 hover:bg-sky-500/25"
                  }`}
                >
                  {liveVoiceActive ? (
                    <PhoneOff className="h-3.5 w-3.5" />
                  ) : (
                    <Mic className="h-3.5 w-3.5" />
                  )}
                  <span>{liveVoiceActive ? "Live" : "Talk"}</span>
                </button>
              )}
              <button
                type="button"
                disabled={
                  busy ||
                  (!draftText.trim() && attachments.length === 0) ||
                  (!hasRealModels && !draftText.trim().startsWith("/")) ||
                  (!activeThread && !draftText.trim().startsWith("/"))
                }
                onClick={() => void handleSend()}
                className={`inline-flex shrink-0 items-center gap-1.5 rounded-lg px-3.5 py-1.5 text-xs font-semibold transition disabled:opacity-40 ${
                  goalMode
                    ? "bg-amber-400 text-[#141518] hover:bg-amber-300"
                    : "bg-[#ECEEF2] text-[#141518] hover:bg-white"
                }`}
              >
                {goalMode ? (
                  <CheckeredFlagIcon className="h-3.5 w-3.5" />
                ) : (
                  <Send className="h-3.5 w-3.5" />
                )}
                {goalMode ? "Start Goal" : "Send"}
              </button>
            </div>
          </div>
        </div>
        </div>
      )}
      {showAutoResponderModal && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-sm"
          onClick={handleCancelAutoResponderModal}
        >
          <div
            role="dialog"
            aria-label="Auto-Responder vs Goal Mode"
            className="w-full max-w-md overflow-hidden rounded-xl border border-[#3a404d] bg-[#141720] shadow-2xl"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="flex items-center justify-between border-b border-white/[0.07] px-4 py-3">
              <div className="flex items-center gap-2 text-sm font-semibold text-white">
                <CheckeredFlagIcon className="h-4 w-4 text-amber-300" />
                <span>Tip: /goal works better for full tasks</span>
              </div>
              <button
                type="button"
                onClick={handleCancelAutoResponderModal}
                className="rounded p-1 text-slate-400 hover:bg-white/[0.08] hover:text-white"
              >
                <X className="h-4 w-4" />
              </button>
            </div>
            <div className="space-y-2.5 p-4 text-[12.5px] leading-relaxed text-slate-300">
              <p>
                <strong className="text-amber-200">Goal Mode (/goal)</strong> is usually better for
                multi-step work because it reviews everything done after each turn against your
                original goal, writes targeted follow-up prompts, and stops automatically when
                verified complete.
              </p>
              <p>
                <strong className="text-emerald-200">Auto-Responder</strong> is a simpler
                auto-continue switch: whenever your selected model stops a turn, it automatically
                sends a continue prompt to keep it working until you uncheck it or cancel the turn.
              </p>
              <p className="text-[11px] text-slate-400">
                This notice is only shown once.
              </p>
            </div>
            <div className="flex justify-end gap-2 border-t border-white/[0.07] bg-[#101218] px-4 py-3">
              <button
                type="button"
                onClick={handleCancelAutoResponderModal}
                className="rounded-lg border border-white/[0.1] px-3 py-1.5 text-xs font-medium text-slate-300 hover:bg-[#1b1f2b]"
              >
                Cancel
              </button>
              <button
                type="button"
                onClick={handleConfirmAutoResponderModal}
                className="rounded-lg bg-emerald-500 px-3.5 py-1.5 text-xs font-semibold text-slate-950 hover:bg-emerald-400"
              >
                OK, Keep Auto-Responder On
              </button>
            </div>
          </div>
        </div>
      )}
      {skillDraft && (
        <SkillDraftModal
          draft={skillDraft.draft}
          threadId={skillDraft.threadId}
          onClose={() => setSkillDraft(null)}
        />
      )}
    </>,
  );
}
