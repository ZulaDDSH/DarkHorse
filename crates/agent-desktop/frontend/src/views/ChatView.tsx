import { useCallback, useMemo, useState, type ReactNode } from "react";
import {
  Activity,
  AlertTriangle,
  ChevronDown,
  ChevronRight,
  Cpu,
  Database,
  DollarSign,
  Folder,
  GitBranch,
  GitFork,
  History,
  Network,
  Play,
  Plus,
  RotateCcw,
  Send,
  Square,
  Terminal,
  X,
} from "lucide-react";
import { ComposerCard, type ComposerMode } from "../components/ComposerCard";
import { MarkdownBlock } from "../components/MarkdownBlock";
import { VirtualMessageList } from "../components/VirtualMessageList";
import {
  getEntityColorDef,
  getEntityIconDef,
  type EntityMetaStore,
} from "../lib/entityMeta";
import { MODEL_OPTIONS } from "../lib/settingsRegistry";
import type { AutoContextLevel, SessionView, ThreadItem, ThreadView } from "../lib/types";

interface ChatViewProps {
  thread: ThreadView | null;
  threads?: ThreadView[];
  selectedThreadId?: string | null;
  activeSession: SessionView | null;
  defaultWorkspace?: string | null;
  workspaceLabel?: string | null;
  defaultModel: string;
  availableModels: string[];
  allowMidTurnModelSwitch: boolean;
  autoContextLevel?: AutoContextLevel;
  autoContextTokens?: number;
  autoCompactThresholdPct?: number;
  entityMetaStore?: EntityMetaStore;
  virtualizeThreshold: number;
  showJumpPills: boolean;
  draftText: string;
  onDraftChange: (threadKey: string, text: string) => void;
  onSelectThread: (threadId: string) => void;
  onCreateThread: () => void;
  onOpenProjectPicker?: () => void;
  onModelChange?: (model: string) => void;
  onSendPrompt: (threadId: string, prompt: string) => Promise<void>;
  onSendMessage?: (prompt: string, mode: ComposerMode) => Promise<void>;
  onCancelTurn: (threadId: string, turnId: string) => Promise<void>;
  onForkThread: (threadId: string, frameId: string) => Promise<void>;
  onRewindThread: (threadId: string, frameId: number) => Promise<void>;
  onSetThreadModel: (threadId: string, model: string) => Promise<void>;
  onPlanDag: (prompt: string) => Promise<void>;
  onRunControl: () => Promise<void>;
  swarmPanel?: ReactNode;
  swarmCounts?: { active: number; total: number };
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

function ToolExecutionCard({
  item,
  onFork,
  onRewind,
  canRewind,
}: {
  item: Extract<ThreadItem, { kind: "tool_call" }>;
  onFork: () => void;
  onRewind: () => void;
  canRewind: boolean;
}) {
  const [open, setOpen] = useState(false);
  const out = item.output;
  const isRestartInterrupted = item.status === "interrupted_by_restart";
  const isInterrupted = item.status === "interrupted";
  const statusColor = isRestartInterrupted
    ? "text-rose-200 border-rose-500/40 bg-rose-500/15"
    : isInterrupted
      ? "text-amber-200 border-amber-500/40 bg-amber-500/15"
      : !item.completed
        ? "text-indigo-300 border-indigo-500/30 bg-indigo-500/10"
        : item.is_error
          ? "text-rose-300 border-rose-500/30 bg-rose-500/10"
          : "text-emerald-300 border-emerald-500/30 bg-emerald-500/10";

  return (
    <div
      className={`group overflow-hidden rounded-xl border bg-[#191B1F] ${
        isRestartInterrupted
          ? "border-rose-500/40"
          : isInterrupted
            ? "border-amber-500/35"
            : "border-[#2D313A]"
      }`}
    >
      <div className="flex w-full items-center justify-between gap-2 pr-2">
        <button
          type="button"
          onClick={() => setOpen((v) => !v)}
          className="flex min-w-0 flex-1 items-center justify-between gap-3 px-3.5 py-2.5 text-left transition hover:bg-[#202329]"
        >
          <div className="flex min-w-0 items-center gap-2">
            {open ? (
              <ChevronDown className="h-3.5 w-3.5 text-[#9AA2B1]" />
            ) : (
              <ChevronRight className="h-3.5 w-3.5 text-[#9AA2B1]" />
            )}
            <Terminal className="h-3.5 w-3.5 text-sky-400" />
            <span className="truncate font-mono text-[13px] font-medium text-[#ECEEF2]">
              {item.tool_name}
            </span>
            <RecoveryBadge status={item.status} />
          </div>
          <div className="flex shrink-0 items-center gap-2 font-mono text-[12px]">
            {isRestartInterrupted ? (
              <span className={`rounded-full border px-2 py-0.5 ${statusColor}`}>
                halted on restart
              </span>
            ) : out ? (
              <>
                <span className={`rounded-full border px-2 py-0.5 ${statusColor}`}>
                  exit {out.exit_code ?? "n/a"}
                </span>
                <span className="text-[#9AA2B1]">{out.duration_ms}ms</span>
                {out.truncated && (
                  <span className="rounded bg-amber-500/15 px-1.5 py-0.5 text-amber-300">
                    truncated
                  </span>
                )}
              </>
            ) : (
              <span className="flex items-center gap-1.5 text-indigo-300">
                <span className="spinner-ring h-3 w-3" /> running
              </span>
            )}
          </div>
        </button>
        <div className="flex items-center gap-0.5">
          <button
            type="button"
            onClick={onFork}
            title="Fork conversation from this tool step"
            className="rounded-md p-1.5 text-[#9AA2B1] opacity-0 transition hover:bg-[#262A32] hover:text-indigo-300 focus:opacity-100 group-hover:opacity-100"
          >
            <GitBranch className="h-3.5 w-3.5" />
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
            className="rounded-md p-1.5 text-[#9AA2B1] opacity-0 transition hover:bg-[#262A32] hover:text-amber-300 focus:opacity-100 group-hover:opacity-100 disabled:cursor-not-allowed disabled:opacity-30"
          >
            <History className="h-3.5 w-3.5" />
          </button>
        </div>
      </div>

      {isRestartInterrupted && (
        <div className="border-t border-rose-500/20 bg-rose-950/20 px-3.5 py-2 text-xs text-rose-200">
          In-flight tool execution was interrupted by restart and was not blindly re-run. Verify
          workspace state before retrying.
        </div>
      )}

      {open && (
        <div className="space-y-2 border-t border-[#2D313A] bg-[#141518] p-3 font-mono text-[12px]">
          <div>
            <div className="mb-1 text-[11px] uppercase tracking-wider text-[#687080]">
              Arguments
            </div>
            <pre className="max-h-40 overflow-auto rounded border border-[#2D313A] bg-[#191B1F] p-2 text-[#ECEEF2]">
              {JSON.stringify(item.arguments, null, 2)}
            </pre>
          </div>
          {out?.stdout && (
            <div>
              <div className="mb-1 flex justify-between text-[11px] uppercase tracking-wider text-[#687080]">
                <span>stdout</span>
                <span>
                  {out.total_lines} lines · {out.total_bytes} B
                </span>
              </div>
              <pre className="max-h-60 overflow-auto rounded border border-[#2D313A] bg-[#191B1F] p-2 text-[#ECEEF2]">
                {out.stdout}
              </pre>
            </div>
          )}
          {out?.stderr && (
            <div>
              <div className="mb-1 text-[11px] uppercase tracking-wider text-rose-400">
                stderr
              </div>
              <pre className="max-h-48 overflow-auto rounded border border-rose-500/25 bg-rose-950/20 p-2 text-rose-200">
                {out.stderr}
              </pre>
            </div>
          )}
        </div>
      )}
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
    return item.status === "interrupted_by_restart" ? 92 : 52;
  }
  return 34;
}

export function ChatView({
  thread,
  threads = [],
  selectedThreadId,
  activeSession,
  defaultWorkspace,
  workspaceLabel,
  defaultModel,
  availableModels,
  allowMidTurnModelSwitch,
  autoContextLevel,
  autoContextTokens,
  autoCompactThresholdPct,
  entityMetaStore,
  virtualizeThreshold,
  showJumpPills,
  draftText,
  onDraftChange,
  onSelectThread,
  onCreateThread,
  onOpenProjectPicker,
  onModelChange,
  onSendPrompt,
  onSendMessage,
  onCancelTurn,
  onForkThread,
  onRewindThread,
  onSetThreadModel,
  onPlanDag,
  onRunControl,
  swarmPanel,
  swarmCounts,
}: ChatViewProps) {
  const [swarmOpen, setSwarmOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [mode, setMode] = useState<ComposerMode>("chat");
  const activeThread = thread;
  const items = activeThread?.items ?? [];
  const draftKey = activeThread?.summary.thread_id ?? selectedThreadId ?? "__default__";
  const isStreaming = Boolean(activeThread?.active_turn_id);

  const activeModel =
    activeThread?.active_model || activeThread?.summary.active_model || defaultModel;
  const pendingModel =
    activeThread?.pending_model || activeThread?.summary.pending_model || null;
  const hasPendingModelSwitch = Boolean(pendingModel && pendingModel !== activeModel);

  const modelChoices = useMemo(() => {
    const map = new Map<string, string>();
    for (const opt of MODEL_OPTIONS) {
      map.set(opt.value, opt.label);
    }
    for (const m of availableModels) {
      if (m && !map.has(m)) map.set(m, m);
    }
    if (activeModel && !map.has(activeModel)) map.set(activeModel, activeModel);
    if (pendingModel && !map.has(pendingModel)) map.set(pendingModel, pendingModel);
    return Array.from(map.entries()).map(([value, label]) => ({ value, label }));
  }, [activeModel, availableModels, pendingModel]);

  const modelLabel = useCallback(
    (modelId: string) => modelChoices.find((m) => m.value === modelId)?.label ?? modelId,
    [modelChoices],
  );

  const pendingTooltip = hasPendingModelSwitch
    ? `Current turn finishes on ${modelLabel(activeModel)}. Switches to ${modelLabel(pendingModel!)} on your next message.`
    : undefined;

  const handleSend = async () => {
    const text = draftText.trim();
    if (!text) return;
    setBusy(true);
    try {
      if (onSendMessage && mode !== "chat") {
        await onSendMessage(text, mode);
        onDraftChange(draftKey, "");
        return;
      }
      if (!activeThread) {
        if (onSendMessage) {
          await onSendMessage(text, mode);
          onDraftChange(draftKey, "");
        }
        return;
      }
      await onSendPrompt(activeThread.summary.thread_id, text);
      onDraftChange(draftKey, "");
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
        await onSendPrompt(activeThread.summary.thread_id, starter);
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
            <MarkdownBlock text={item.text} />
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
    [activeThread?.summary.thread_id, onForkThread, onRewindThread],
  );

  const recovery = activeThread?.recovery;
  const telemetry = activeThread?.telemetry;
  const turnCount = activeThread?.summary.turn_count ?? 0;
  const budget = activeSession?.session.budget ?? null;
  const contextTokens = telemetry?.context_tokens || budget?.tokens_used || 0;
  const configuredContextTokens = autoContextTokens ?? (autoContextLevel ? { compact: 32_000, balanced: 100_000, deep: 160_000, max: 200_000 }[autoContextLevel] : 0);
  const maxContextTokens = configuredContextTokens > 0 ? configuredContextTokens : telemetry?.max_context_tokens || budget?.max_total_tokens || 0;
  const compactThresholdPct = autoCompactThresholdPct ?? 80;
  const activeThreadMeta = activeThread && entityMetaStore ? entityMetaStore.threads[activeThread.summary.thread_id] : undefined;
  const activeThreadIconDef = getEntityIconDef(activeThreadMeta?.icon);
  const ActiveThreadIcon = activeThreadIconDef?.Icon;
  const activeThreadColorDef = getEntityColorDef(activeThreadMeta?.color);
  const activeThreadDisplayName = activeThreadMeta?.customName?.trim()
    ? activeThreadMeta.customName.trim()
    : activeThread
      ? activeThread.summary.title || activeThread.summary.thread_id
      : "No Thread Selected";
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
  const workspacePath = workspaceLabel || activeThread?.summary.workspace_dir || defaultWorkspace;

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
          <ComposerCard
            value={draftText}
            onChange={(value) => onDraftChange(draftKey, value)}
            mode={mode}
            onModeChange={setMode}
            model={activeModel}
            availableModels={availableModels}
            pendingModel={pendingModel}
            onModelChange={(model) => void handleModelChange(model)}
            isStreaming={isStreaming}
            busy={busy}
            contextTokens={contextTokens}
            maxTokens={maxContextTokens}
            onSubmit={() => void handleSend()}
            onStop={undefined}
            onAttachContext={(fileName) =>
              onDraftChange(
                draftKey,
                draftText ? `${draftText}\n@${fileName} ` : `@${fileName} `,
              )
            }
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
    );
  }

  const chatAndSwarm = (main: ReactNode) => (
    <div className="flex h-full w-full min-w-0">
      <div className="flex min-w-0 flex-1 flex-col">
        {main}
      </div>
      {swarmPanel && swarmOpen && (
        <aside key={activeSession?.session.id ?? "no-session"} className="flex w-[46%] min-w-[340px] max-w-[640px] shrink-0 flex-col overflow-hidden border-l border-[#2D313A] bg-[#141518]">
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
          {swarmPanel && (
            <button type="button" aria-pressed={swarmOpen} onClick={() => setSwarmOpen((v) => !v)} title={activeSession ? `Swarm for ${activeSession.session.title}` : "Swarm"} className={`inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1.5 text-xs font-medium transition ${swarmOpen ? "border-violet-500/40 bg-violet-500/15 text-violet-200" : "border-[#2D313A] bg-[#191B1F] text-[#9AA2B1] hover:bg-[#262A32] hover:text-[#ECEEF2]"}`}>
              <Network className="h-3.5 w-3.5" />
              <span>Swarm</span>
              {swarmCounts && swarmCounts.total > 0 && (
                <span className="rounded-full bg-[#262A32] px-1.5 py-0.5 font-mono text-[10px] text-[#ECEEF2]">
                  {swarmCounts.active > 0 ? `${swarmCounts.active} active · ` : ""}{swarmCounts.total}
                </span>
              )}
            </button>
          )}
          {activeThread && (
            <div
              title={pendingTooltip}
              className={`inline-flex items-center gap-1.5 rounded-lg border px-2 py-1 text-xs transition ${
                hasPendingModelSwitch
                  ? "border-amber-500/45 bg-amber-500/10"
                  : "border-[#2D313A] bg-[#191B1F]"
              }`}
            >
              <Cpu className="h-3.5 w-3.5 shrink-0 text-indigo-300" />
              <select
                aria-label="Thread model"
                disabled={!allowMidTurnModelSwitch && isStreaming}
                value={pendingModel || activeModel}
                onChange={(e) => void handleModelChange(e.target.value)}
                className="bg-transparent pr-1 text-xs font-medium text-[#ECEEF2] outline-none disabled:opacity-50"
              >
                {modelChoices.map((m) => (
                  <option key={m.value} value={m.value} className="bg-[#191B1F] text-[#ECEEF2]">
                    {m.label}
                  </option>
                ))}
              </select>
              {hasPendingModelSwitch && (
                <span
                  title={pendingTooltip}
                  className="inline-flex shrink-0 items-center gap-1 rounded-full border border-amber-400/40 bg-amber-500/20 px-2 py-0.5 text-[10px] font-semibold text-amber-200"
                >
                  <span className="h-1.5 w-1.5 rounded-full bg-amber-400" />
                  Next turn
                </span>
              )}
            </div>
          )}

          {activeThread?.active_turn_id && (
            <button
              type="button"
              onClick={() =>
                onCancelTurn(activeThread.summary.thread_id, activeThread.active_turn_id!)
              }
              className="inline-flex items-center gap-1.5 rounded-lg border border-rose-500/35 bg-rose-500/15 px-2.5 py-1.5 text-xs font-medium text-rose-300 transition hover:bg-rose-500/25"
            >
              <Square className="h-3 w-3" /> Cancel Turn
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
      ) : activeThread.items.length === 0 ? (
        <div className="flex min-h-0 w-full flex-1 flex-col items-center justify-center overflow-y-auto px-6 py-10">
          <div className="flex w-full max-w-[780px] flex-col items-center">
            <div className="mb-6 w-full rounded-xl border border-dashed border-[#2D313A] p-8 text-center text-xs text-[#9AA2B1]">
              Thread is ready. Enter a prompt below to send{" "}
              <span className="font-mono">turn/start</span> or{" "}
              <span className="font-mono">control/plan</span>.
            </div>
            <ComposerCard
              value={draftText}
              onChange={(value) => onDraftChange(draftKey, value)}
              mode={mode}
              onModeChange={setMode}
              model={activeModel}
              availableModels={availableModels}
              pendingModel={pendingModel}
              onModelChange={(model) => void handleModelChange(model)}
              isStreaming={isStreaming}
              busy={busy}
              contextTokens={contextTokens}
              maxTokens={maxContextTokens}
              onSubmit={() => void handleSend()}
              onStop={
                activeThread?.active_turn_id
                  ? () =>
                      void onCancelTurn(
                        activeThread.summary.thread_id,
                        activeThread.active_turn_id!,
                      )
                  : undefined
              }
              onAttachContext={(fileName) =>
                onDraftChange(
                  draftKey,
                  draftText ? `${draftText}\n@${fileName} ` : `@${fileName} `,
                )
              }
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
        <VirtualMessageList
          items={activeThread.items}
          getKey={getItemKey}
          estimateHeight={estimateThreadItemHeight}
          renderItem={renderItem}
          virtualizeThreshold={virtualizeThreshold}
          showJumpPills={showJumpPills}
          isStreaming={isStreaming}
          threadKey={activeThread.summary.thread_id}
        />
      )}

      <div className="w-full border-t border-[#2D313A] bg-[#141518] px-6 py-3.5">
        <div className="mb-2 flex w-full flex-wrap items-center justify-between gap-3 px-0.5 font-mono text-[11px] text-[#9AA2B1]">
          <div className="flex flex-wrap items-center gap-3.5">
            <div
              className="inline-flex items-center gap-2"
              title={
                maxContextTokens > 0
                  ? `Context window: ${contextTokens.toLocaleString()} / ${maxContextTokens.toLocaleString()} tokens · auto-compacts at ${compactThresholdPct}% (${autoContextLevel ?? "balanced"})`
                  : "Context window usage"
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

        <div className="w-full rounded-xl border border-[#2D313A] bg-[#191B1F] p-2.5 focus-within:border-indigo-500/60">
          <textarea
            rows={2}
            value={draftText}
            onChange={(e) => onDraftChange(draftKey, e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && !e.shiftKey) {
                e.preventDefault();
                void handleSend();
              }
            }}
            placeholder={
              activeThread
                ? "Message DarkHorse... (Enter to send, Shift+Enter for newline — drafts auto-save)"
                : "Create a thread first, or enter an objective for Plan DAG..."
            }
            className="w-full resize-none bg-transparent px-1.5 py-1 text-sm text-[#ECEEF2] outline-none placeholder:text-[#687080]"
          />
          <div className="mt-2 flex flex-wrap items-center justify-between gap-2 border-t border-[#2D313A] pt-2">
            <div className="flex flex-wrap items-center gap-1.5">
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
            </div>

            <button
              type="button"
              disabled={busy || !draftText.trim() || !activeThread}
              onClick={() => void handleSend()}
              className="inline-flex items-center gap-1.5 rounded-lg bg-[#ECEEF2] px-3.5 py-1.5 text-xs font-semibold text-[#141518] transition hover:bg-white disabled:opacity-40"
            >
              <Send className="h-3.5 w-3.5" />
              Send
            </button>
          </div>
        </div>
      </div>
    </>,
  );
}
