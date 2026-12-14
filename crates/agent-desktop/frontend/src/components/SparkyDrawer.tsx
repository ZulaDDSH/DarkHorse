import { useEffect, useRef, useState } from "react";
import {
  AlertTriangle,
  ArrowRight,
  Check,
  Eye,
  EyeOff,
  FolderGit2,
  Loader2,
  MessageSquare,
  Radar,
  RotateCcw,
  Send,
  ShieldAlert,
  Sparkles,
  Square,
  X,
} from "lucide-react";
import { MarkdownBlock } from "./MarkdownBlock";
import { SparkyAvatar } from "./SparkyAvatar";
import { SparkyModelPicker } from "./SparkyModelPicker";
import {
  SPARKY_CONTEXT_OPEN,
  stripSparkyContext,
  type MonitoredThreadEntry,
  type SparkyRadarSummary,
} from "../lib/sparkyMonitor";
import type { ApprovalDecision, ThreadView } from "../lib/types";

type SparkyTab = "radar" | "ask";

interface SparkyDrawerProps {
  open: boolean;
  radar: SparkyRadarSummary;
  sparkyThread: ThreadView | null;
  activeThreadId: string | null;
  sparkyModel: string;
  availableModels: string[];
  onChangeSparkyModel: (model: string) => void;
  hasRealModels: boolean;
  floatingVisible: boolean;
  onToggleFloating: () => void;
  onResetPosition: () => void;
  onJumpToThread: (threadId: string) => void;
  onResolveApproval: (approvalId: string, decision: ApprovalDecision) => Promise<void>;
  onSendSparkyPrompt: (prompt: string) => Promise<void>;
  onCancelSparkyTurn: (threadId: string, turnId: string) => Promise<void>;
  onSendToActiveChat: (message: string) => Promise<void>;
  worktreeSummary?: {
    total: number;
    mergedClean: number;
    dirty: number;
    prunable: number;
  };
  onOpenWorktreeLogger?: () => void;
  onOpenControlCenter?: () => void;
  onClose: () => void;
}

function formatShortTime(iso: string): string {
  const diffMs = Math.max(0, Date.now() - new Date(iso).getTime());
  const mins = Math.floor(diffMs / 60_000);
  if (mins < 1) return "now";
  if (mins < 60) return `${mins}m`;
  const hrs = Math.floor(mins / 60);
  if (hrs < 24) return `${hrs}h`;
  return `${Math.floor(hrs / 24)}d`;
}

const QUICK_PROMPTS = [
  "Keep me on track — what should I focus on next?",
  "What needs my attention right now?",
  "Summarize what all active chats are doing",
  "Are any chats stuck or hitting errors?",
];

export function SparkyDrawer({
  open,
  radar,
  sparkyThread,
  activeThreadId,
  sparkyModel,
  availableModels,
  onChangeSparkyModel,
  hasRealModels,
  floatingVisible,
  onToggleFloating,
  onResetPosition,
  onJumpToThread,
  onResolveApproval,
  onSendSparkyPrompt,
  onCancelSparkyTurn,
  onSendToActiveChat,
  worktreeSummary,
  onOpenWorktreeLogger,
  onOpenControlCenter,
  onClose,
}: SparkyDrawerProps) {
  const [tab, setTab] = useState<SparkyTab>("radar");
  const [draft, setDraft] = useState("");
  const [sending, setSending] = useState(false);
  const [relayingId, setRelayingId] = useState<string | null>(null);
  const [resolvingId, setResolvingId] = useState<string | null>(null);
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const inputRef = useRef<HTMLTextAreaElement | null>(null);

  const sparkyStreaming = Boolean(sparkyThread?.active_turn_id);
  const items = sparkyThread?.items ?? [];
  const lastUserItem = [...items].reverse().find((it) => it.kind === "user_message");
  const isCheckingChats = Boolean(
    lastUserItem &&
      lastUserItem.kind === "user_message" &&
      lastUserItem.text.trimStart().startsWith(SPARKY_CONTEXT_OPEN),
  );

  useEffect(() => {
    if (open && tab === "ask") {
      setTimeout(() => inputRef.current?.focus(), 40);
    }
  }, [open, tab]);

  useEffect(() => {
    if (!open || tab !== "ask" || !scrollRef.current) return;
    scrollRef.current.scrollTop = scrollRef.current.scrollHeight;
  }, [open, tab, items.length, sparkyStreaming]);

  if (!open) return null;

  const handleSend = async (promptOverride?: string) => {
    const trimmed = (promptOverride ?? draft).trim();
    if (!trimmed || sending || !hasRealModels) return;
    setSending(true);
    if (!promptOverride) setDraft("");
    try {
      await onSendSparkyPrompt(trimmed);
    } finally {
      setSending(false);
    }
  };

  const handleRelay = async (itemId: string, text: string) => {
    if (!text.trim() || relayingId) return;
    setRelayingId(itemId);
    try {
      await onSendToActiveChat(`[From Sparky]\n${text.trim()}`);
    } finally {
      setRelayingId(null);
    }
  };

  const handleApprovalClick = async (approvalId: string, decision: ApprovalDecision) => {
    if (resolvingId) return;
    setResolvingId(approvalId);
    try {
      await onResolveApproval(approvalId, decision);
    } finally {
      setResolvingId(null);
    }
  };

  const renderEntryCard = (entry: MonitoredThreadEntry) => {
    const isCurrent = entry.threadId === activeThreadId;
    const stateBadge =
      entry.state === "approval" ? (
        <span className="inline-flex items-center gap-1 rounded-full bg-amber-500/15 px-2 py-0.5 text-[11px] font-medium text-amber-300">
          <ShieldAlert className="h-3 w-3" />
          Approval
        </span>
      ) : entry.state === "error" ? (
        <span className="inline-flex items-center gap-1 rounded-full bg-rose-500/15 px-2 py-0.5 text-[11px] font-medium text-rose-300">
          <AlertTriangle className="h-3 w-3" />
          Error
        </span>
      ) : entry.state === "running" ? (
        <span className="inline-flex items-center gap-1 rounded-full bg-sky-500/15 px-2 py-0.5 text-[11px] font-medium text-sky-300">
          <Loader2 className="h-3 w-3 animate-spin" />
          Running
        </span>
      ) : (
        <span className="inline-flex items-center gap-1 rounded-full bg-[#262A32] px-2 py-0.5 text-[11px] text-[#9AA2B1]">
          Idle
        </span>
      );

    return (
      <div
        key={entry.threadId}
        className={`rounded-xl border p-2.5 transition ${
          entry.state === "approval"
            ? "border-amber-500/35 bg-amber-500/[0.05]"
            : entry.state === "error"
              ? "border-rose-500/35 bg-rose-500/[0.05]"
              : isCurrent
                ? "border-sky-500/35 bg-[#202329]"
                : "border-[#2D313A] bg-[#1C1F26] hover:border-[#3D4350]"
        }`}
      >
        <div className="flex items-start justify-between gap-2">
          <button
            type="button"
            onClick={() => onJumpToThread(entry.threadId)}
            className="min-w-0 flex-1 text-left"
          >
            <div className="flex items-center gap-1.5">
              <span className="truncate text-[13px] font-medium text-[#ECEEF2]">
                {entry.title}
              </span>
              {isCurrent && (
                <span className="shrink-0 rounded bg-sky-500/15 px-1.5 py-0.5 text-[10px] font-medium text-sky-300">
                  Open
                </span>
              )}
            </div>
            <p className="mt-0.5 line-clamp-2 text-[12px] text-[#9AA2B1]">
              {entry.detail}
            </p>
          </button>
          <div className="flex shrink-0 flex-col items-end gap-1">
            {stateBadge}
            <span className="font-mono text-[11px] text-[#687080]">
              {formatShortTime(entry.updatedAt)}
            </span>
          </div>
        </div>

        {entry.pendingApproval && (
          <div className="mt-2 flex items-center gap-1.5 border-t border-amber-500/20 pt-2">
            <button
              type="button"
              disabled={resolvingId === entry.pendingApproval.request.id}
              onClick={() =>
                void handleApprovalClick(entry.pendingApproval!.request.id, {
                  decision: "approve_once",
                })
              }
              className="inline-flex items-center gap-1 rounded-lg bg-emerald-500/20 px-2.5 py-1 text-[11px] font-medium text-emerald-200 transition hover:bg-emerald-500/30 disabled:opacity-50"
            >
              <Check className="h-3 w-3" />
              Approve
            </button>
            <button
              type="button"
              disabled={resolvingId === entry.pendingApproval.request.id}
              onClick={() =>
                void handleApprovalClick(entry.pendingApproval!.request.id, {
                  decision: "deny",
                  reason: "Denied via Sparky",
                })
              }
              className="inline-flex items-center gap-1 rounded-lg bg-rose-500/20 px-2.5 py-1 text-[11px] font-medium text-rose-200 transition hover:bg-rose-500/30 disabled:opacity-50"
            >
              <X className="h-3 w-3" />
              Deny
            </button>
            <button
              type="button"
              onClick={() => onJumpToThread(entry.threadId)}
              className="ml-auto inline-flex items-center gap-1 rounded-lg border border-[#2D313A] bg-[#202329] px-2 py-1 text-[11px] text-[#9AA2B1] transition hover:text-[#ECEEF2]"
            >
              Open
              <ArrowRight className="h-3 w-3" />
            </button>
          </div>
        )}
      </div>
    );
  };

  return (
    <aside className="flex h-full w-[380px] shrink-0 flex-col border-l border-[#2D313A] bg-[#16181D]">
      <div className="flex items-center justify-between gap-2 border-b border-[#2D313A] px-3 py-2.5">
        <div className="flex min-w-0 items-center gap-2.5">
          <div className="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl border border-[#2D313A] bg-[#1F232B]">
            <SparkyAvatar mood={radar.mood} className="h-9 w-9" enableGlow trackCursor />
          </div>
          <div className="min-w-0">
            <div className="flex items-center gap-1.5">
              <span className="text-[14px] font-semibold text-[#ECEEF2]">Sparky</span>
              <span className="rounded-full bg-sky-500/15 px-1.5 py-0.5 text-[10px] font-medium text-sky-300">
                Monitor
              </span>
            </div>
            <div className="truncate text-[11px] text-[#9AA2B1]">{radar.statusLine}</div>
          </div>
        </div>

        <div className="flex items-center gap-1">
          <button
            type="button"
            onClick={onToggleFloating}
            title={floatingVisible ? "Hide floating Sparky" : "Show floating Sparky"}
            className={`rounded-md p-1.5 transition ${
              floatingVisible
                ? "text-sky-300 hover:bg-[#262A32]"
                : "text-[#9AA2B1] hover:bg-[#262A32] hover:text-[#ECEEF2]"
            }`}
          >
            {floatingVisible ? <Eye className="h-3.5 w-3.5" /> : <EyeOff className="h-3.5 w-3.5" />}
          </button>
          {floatingVisible && (
            <button
              type="button"
              onClick={onResetPosition}
              title="Reset floating Sparky position"
              className="rounded-md p-1.5 text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
            >
              <RotateCcw className="h-3.5 w-3.5" />
            </button>
          )}
          <button
            type="button"
            onClick={onClose}
            title="Close Sparky panel"
            className="rounded-md p-1.5 text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
          >
            <X className="h-4 w-4" />
          </button>
        </div>
      </div>

      <div className="flex items-center gap-1 border-b border-[#2D313A] bg-[#141518] px-3 py-1.5">
        <button
          type="button"
          onClick={() => setTab("radar")}
          className={`inline-flex flex-1 items-center justify-center gap-1.5 rounded-lg px-2.5 py-1.5 text-[12px] font-medium transition ${
            tab === "radar"
              ? "bg-[#262A32] text-[#ECEEF2]"
              : "text-[#9AA2B1] hover:bg-[#202329] hover:text-[#ECEEF2]"
          }`}
        >
          <Radar className="h-3.5 w-3.5" />
          <span>Live Radar</span>
          {radar.totalChats > 0 && (
            <span className="rounded-full bg-[#191B1F] px-1.5 py-0.5 font-mono text-[10px] text-[#9AA2B1]">
              {radar.totalChats}
            </span>
          )}
        </button>
        <button
          type="button"
          onClick={() => setTab("ask")}
          className={`inline-flex flex-1 items-center justify-center gap-1.5 rounded-lg px-2.5 py-1.5 text-[12px] font-medium transition ${
            tab === "ask"
              ? "bg-[#262A32] text-[#ECEEF2]"
              : "text-[#9AA2B1] hover:bg-[#202329] hover:text-[#ECEEF2]"
          }`}
        >
          <Sparkles className="h-3.5 w-3.5" />
          <span>Ask Sparky</span>
        </button>
      </div>

      {tab === "radar" ? (
        <div className="min-h-0 flex-1 space-y-2.5 overflow-y-auto p-3">
          <div className="grid grid-cols-3 gap-2 text-center">
            <div className="rounded-lg border border-[#2D313A] bg-[#191B1F] px-2 py-1.5">
              <div className="font-mono text-[14px] font-semibold text-sky-300">
                {radar.runningCount}
              </div>
              <div className="text-[11px] text-[#9AA2B1]">Running</div>
            </div>
            <div className="rounded-lg border border-[#2D313A] bg-[#191B1F] px-2 py-1.5">
              <div className="font-mono text-[14px] font-semibold text-amber-300">
                {radar.approvalCount}
              </div>
              <div className="text-[11px] text-[#9AA2B1]">Approvals</div>
            </div>
            <div className="rounded-lg border border-[#2D313A] bg-[#191B1F] px-2 py-1.5">
              <div className="font-mono text-[14px] font-semibold text-rose-300">
                {radar.errorCount}
              </div>
              <div className="text-[11px] text-[#9AA2B1]">Errors</div>
            </div>
          </div>

          {(onOpenControlCenter ||
            (worktreeSummary &&
              (worktreeSummary.mergedClean > 0 ||
                worktreeSummary.dirty > 0 ||
                worktreeSummary.prunable > 0))) && (
            <div className="space-y-2">
              {worktreeSummary &&
                (worktreeSummary.mergedClean > 0 ||
                  worktreeSummary.dirty > 0 ||
                  worktreeSummary.prunable > 0) &&
                onOpenWorktreeLogger && (
                  <button
                    type="button"
                    onClick={onOpenWorktreeLogger}
                    className="flex w-full items-center justify-between gap-2 rounded-xl border border-amber-500/35 bg-amber-500/10 px-3 py-2 text-left transition hover:bg-amber-500/15"
                  >
                    <div className="flex min-w-0 items-center gap-2">
                      <FolderGit2 className="h-4 w-4 shrink-0 text-amber-300" />
                      <div className="min-w-0">
                        <div className="text-[12px] font-medium text-amber-200">
                          Worktree Cleanup Available
                        </div>
                        <div className="truncate text-[11px] text-amber-300/80">
                          {[
                            worktreeSummary.mergedClean > 0
                              ? `${worktreeSummary.mergedClean} merged`
                              : null,
                            worktreeSummary.dirty > 0 ? `${worktreeSummary.dirty} dirty` : null,
                            worktreeSummary.prunable > 0
                              ? `${worktreeSummary.prunable} stale`
                              : null,
                          ]
                            .filter(Boolean)
                            .join(" · ")}
                        </div>
                      </div>
                    </div>
                    <ArrowRight className="h-3.5 w-3.5 shrink-0 text-amber-300" />
                  </button>
                )}
              {onOpenControlCenter && (
                <button
                  type="button"
                  onClick={onOpenControlCenter}
                  className="flex w-full items-center justify-between rounded-xl border border-sky-500/30 bg-sky-500/10 px-3 py-2 text-[12px] font-medium text-sky-200 transition hover:bg-sky-500/15"
                >
                  <span className="inline-flex items-center gap-2">
                    <Sparkles className="h-3.5 w-3.5 text-sky-300" />
                    <span>Open Sparky Master Control</span>
                  </span>
                  <ArrowRight className="h-3.5 w-3.5 text-sky-300" />
                </button>
              )}
            </div>
          )}

          {radar.entries.length === 0 ? (
            <div className="flex flex-col items-center justify-center rounded-xl border border-dashed border-[#2D313A] px-4 py-8 text-center">
              <MessageSquare className="mb-2 h-5 w-5 text-[#687080]" />
              <div className="text-[13px] font-medium text-[#ECEEF2]">No chats yet</div>
              <p className="mt-1 text-[12px] text-[#9AA2B1]">
                Start any chat and Sparky will monitor it live here.
              </p>
            </div>
          ) : (
            <div className="space-y-2">{radar.entries.map(renderEntryCard)}</div>
          )}
        </div>
      ) : (
        <>
          <div ref={scrollRef} className="min-h-0 flex-1 space-y-3 overflow-y-auto p-3">
            {items.length === 0 ? (
              <div className="space-y-3 py-4">
                <div className="flex flex-col items-center text-center">
                  <SparkyAvatar mood={radar.mood} className="h-20 w-20" enableGlow trackCursor />
                  <div className="mt-2 text-[13px] font-medium text-[#ECEEF2]">
                    Ask Sparky across all your chats
                  </div>
                  <p className="mt-1 text-[12px] text-[#9AA2B1]">
                    Sparky sees live status, approvals, and recent errors across every chat without interrupting them.
                  </p>
                </div>
                <div className="space-y-1.5">
                  {QUICK_PROMPTS.map((q) => (
                    <button
                      key={q}
                      type="button"
                      disabled={!hasRealModels || sending}
                      onClick={() => void handleSend(q)}
                      className="flex w-full items-center justify-between rounded-lg border border-[#2D313A] bg-[#1C1F26] px-3 py-2 text-left text-[12px] text-[#ECEEF2] transition hover:border-sky-500/40 hover:bg-[#202329] disabled:opacity-50"
                    >
                      <span>{q}</span>
                      <ArrowRight className="h-3.5 w-3.5 shrink-0 text-[#687080]" />
                    </button>
                  ))}
                </div>
              </div>
            ) : (
              items.map((item) => {
                if (item.kind === "user_message") {
                  const clean = stripSparkyContext(item.text);
                  return (
                    <div key={item.item_id} className="flex justify-end">
                      <div className="max-w-[88%] rounded-xl border border-sky-500/25 bg-sky-500/15 px-3 py-2 text-[13px] text-[#ECEEF2]">
                        {clean}
                      </div>
                    </div>
                  );
                }
                if (item.kind === "assistant_text") {
                  return (
                    <div
                      key={item.item_id}
                      className="rounded-xl border border-[#2D313A] bg-[#1C1F26] p-3 text-[13px] text-[#ECEEF2]"
                    >
                      <MarkdownBlock text={item.text} />
                      {activeThreadId && !sparkyStreaming && item.text.trim() && (
                        <div className="mt-2 flex justify-end border-t border-[#2D313A]/60 pt-2">
                          <button
                            type="button"
                            disabled={relayingId === item.item_id}
                            onClick={() => void handleRelay(item.item_id, item.text)}
                            className="inline-flex items-center gap-1 rounded-md border border-[#2D313A] bg-[#202329] px-2 py-1 text-[11px] text-[#9AA2B1] transition hover:text-[#ECEEF2] disabled:opacity-50"
                          >
                            <ArrowRight className="h-3 w-3" />
                            <span>
                              {relayingId === item.item_id ? "Sending…" : "Send to active chat"}
                            </span>
                          </button>
                        </div>
                      )}
                    </div>
                  );
                }
                if (item.kind === "system_note") {
                  const isErr = /fail|error/i.test(item.text);
                  return (
                    <div
                      key={item.item_id}
                      className={`rounded-lg border px-2.5 py-1.5 font-mono text-[11px] ${
                        isErr
                          ? "border-rose-500/35 bg-rose-500/10 text-rose-200"
                          : "border-white/[0.06] bg-[#14161C] text-[#9AA2B1]"
                      }`}
                    >
                      {item.text}
                    </div>
                  );
                }
                if (item.kind === "tool_call") {
                  return (
                    <div
                      key={item.item_id}
                      className="flex items-center justify-between gap-2 rounded-lg border border-[#2D313A] bg-[#14161C] px-2.5 py-1.5 font-mono text-[11px] text-[#9AA2B1]"
                    >
                      <span className="truncate">{item.tool_name}</span>
                      <span
                        className={
                          !item.completed
                            ? "text-sky-300"
                            : item.is_error
                              ? "text-rose-300"
                              : "text-emerald-300"
                        }
                      >
                        {!item.completed ? "running…" : item.is_error ? "failed" : "done"}
                      </span>
                    </div>
                  );
                }
                return null;
              })
            )}
            {(sparkyStreaming || sending) && (
              <div className="flex items-center gap-2 text-[12px] text-sky-300">
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
                <span>
                  {isCheckingChats ? "Sparky is checking your chats…" : "Sparky is thinking…"}
                </span>
              </div>
            )}
          </div>

          <div className="border-t border-[#2D313A] bg-[#141518] p-2.5">
            <div className="mb-1.5 flex items-center justify-between gap-2 px-0.5 text-[11px]">
              <span className="text-[#9AA2B1]">Sparky Agent</span>
              {availableModels.length > 0 ? (
                <SparkyModelPicker
                  model={sparkyModel}
                  availableModels={availableModels}
                  onChange={onChangeSparkyModel}
                  placement="top"
                  align="right"
                  ariaLabel="Sparky default model"
                />
              ) : (
                <span className="font-mono text-[#687080]">No model connected</span>
              )}
            </div>
            <div className="flex items-end gap-2 rounded-xl border border-[#2D313A] bg-[#1C1F26] p-2">
              <textarea
                ref={inputRef}
                rows={2}
                value={draft}
                onChange={(e) => setDraft(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter" && !e.shiftKey) {
                    e.preventDefault();
                    void handleSend();
                  }
                }}
                placeholder={
                  hasRealModels
                    ? "Ask Sparky about any chat…"
                    : "Connect a model in Settings to chat with Sparky"
                }
                disabled={!hasRealModels}
                className="max-h-28 min-h-[38px] flex-1 resize-none bg-transparent text-[13px] text-[#ECEEF2] outline-none placeholder:text-[#687080]"
              />
              {sparkyStreaming || sending ? (
                <button
                  type="button"
                  onClick={() => {
                    setSending(false);
                    if (sparkyThread?.summary.thread_id && sparkyThread.active_turn_id) {
                      void onCancelSparkyTurn(
                        sparkyThread.summary.thread_id,
                        sparkyThread.active_turn_id,
                      );
                    }
                  }}
                  title="Stop Sparky"
                  className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-rose-500/20 text-rose-300 transition hover:bg-rose-500/30"
                >
                  <Square className="h-3.5 w-3.5" />
                </button>
              ) : (
                <button
                  type="button"
                  disabled={!draft.trim() || sending || !hasRealModels}
                  onClick={() => void handleSend()}
                  title={`Ask Sparky (${sparkyModel || "default model"})`}
                  className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-sky-500 text-white transition hover:bg-sky-400 disabled:cursor-not-allowed disabled:opacity-40"
                >
                  <Send className="h-3.5 w-3.5" />
                </button>
              )}
            </div>
          </div>
        </>
      )}
    </aside>
  );
}
