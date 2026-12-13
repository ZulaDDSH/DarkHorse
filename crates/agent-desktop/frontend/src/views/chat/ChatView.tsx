import { useCallback, useState } from "react";
import { Plus, RotateCcw } from "lucide-react";
import type { ComposerMode } from "../../components/ComposerCard";
import { VirtualMessageList } from "../../components/VirtualMessageList";
import type { ThreadItem } from "../../lib/types";
import { ChatEmptyState } from "./ChatEmptyState";
import { ChatFooter } from "./ChatFooter";
import { ChatHeader } from "./ChatHeader";
import { ChatMessageItem, estimateThreadItemHeight, resolveFrameId } from "./ChatMessageItem";
import type { ChatViewProps } from "./ChatTypes";

export type { ChatViewProps } from "./ChatTypes";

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
}: ChatViewProps) {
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
    (item: ThreadItem) => {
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
      return <ChatMessageItem item={item} onFork={forkThis} onRewind={rewindThis} />;
    },
    [activeThread?.summary.thread_id, onForkThread, onRewindThread],
  );

  const recovery = activeThread?.recovery;
  const telemetry = activeThread?.telemetry;
  const turnCount = activeThread?.summary.turn_count ?? 0;
  const budget = activeSession?.session.budget ?? null;
  const contextTokens = telemetry?.context_tokens || budget?.tokens_used || 0;
  const maxContextTokens = telemetry?.max_context_tokens || budget?.max_total_tokens || 0;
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

  const emptyProps = {
    workspacePath,
    draftText,
    draftKey,
    mode,
    onModeChange: setMode,
    activeModel,
    availableModels,
    pendingModel,
    onModelChange: (model: string) => void handleModelChange(model),
    isStreaming,
    busy,
    contextTokens,
    maxContextTokens,
    onDraftChange,
    onSend: () => void handleSend(),
    onStarter: (starter: string) => void handleStarter(starter),
    onOpenProjectPicker: onOpenProjectPicker ?? onCreateThread,
  };

  if (isEmpty) {
    return <ChatEmptyState {...emptyProps} heading="What are we building?" showReadyBanner={false} />;
  }

  return (
    <div className="flex h-full w-full flex-col">
      <ChatHeader
        activeThread={activeThread}
        threads={threads}
        workspacePath={workspacePath}
        activeModel={activeModel}
        pendingModel={pendingModel}
        availableModels={availableModels}
        allowMidTurnModelSwitch={allowMidTurnModelSwitch}
        isStreaming={isStreaming}
        onModelChange={(model) => void handleModelChange(model)}
        onOpenProjectPicker={onOpenProjectPicker ?? onCreateThread}
        onCreateThread={onCreateThread}
        onSelectThread={onSelectThread}
        onCancelTurn={(tid, turnId) => void onCancelTurn(tid, turnId)}
      />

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
            <p className="text-sm font-medium text-[#ECEEF2]">Start a thread with DarkHorse</p>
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
        <ChatEmptyState
          {...emptyProps}
          onStop={
            activeThread.active_turn_id
              ? () => void onCancelTurn(activeThread.summary.thread_id, activeThread.active_turn_id!)
              : undefined
          }
          heading="What are we building?"
          showReadyBanner
        />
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

      <ChatFooter
        activeThread={activeThread}
        activeSession={activeSession}
        draftText={draftText}
        draftKey={draftKey}
        busy={busy}
        contextTokens={contextTokens}
        maxContextTokens={maxContextTokens}
        contextPct={contextPct}
        contextBarColor={contextBarColor}
        costDisplay={costDisplay}
        cacheHitPct={cacheHitPct}
        turnCount={turnCount}
        onDraftChange={onDraftChange}
        onSend={() => void handleSend()}
        onPlan={() => void handlePlan()}
        onRunControl={() => void onRunControl()}
      />
    </div>
  );
}
