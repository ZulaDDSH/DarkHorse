import { useEffect, useMemo, useRef, useState } from "react";
import {
  ArrowRight,
  Eye,
  MessageSquareDashed,
  Send,
  Square,
  Wrench,
  X,
} from "lucide-react";
import { MarkdownBlock } from "./MarkdownBlock";
import type { ThreadItem, ThreadView } from "../lib/types";

export const BTW_CONTEXT_OPEN = "[BTW_MAIN_CONTEXT]";
export const BTW_CONTEXT_CLOSE = "[/BTW_MAIN_CONTEXT]";

export function buildMainChatContextSnapshot(mainThread: ThreadView | null): string {
  if (!mainThread) {
    return `${BTW_CONTEXT_OPEN}\nMain chat has no active thread yet.\n${BTW_CONTEXT_CLOSE}`;
  }
  const isStreaming = Boolean(mainThread.active_turn_id);
  const recentItems = mainThread.items.slice(-14);
  const lines: string[] = [
    BTW_CONTEXT_OPEN,
    `You are the /btw side-chat assistant running alongside the user's main chat in the same session without interrupting it.`,
    `Main thread title: ${mainThread.summary.title || "Untitled"}`,
    `Main thread status: ${isStreaming ? "STREAMING (actively working)" : mainThread.status_label || "Idle"}`,
    `Main thread model: ${mainThread.active_model || "default"}`,
    `Workspace: ${mainThread.summary.workspace_dir || "unknown"}`,
    `Recent main-chat transcript & live tool activity:`,
  ];

  for (const item of recentItems) {
    if (item.kind === "user_message") {
      lines.push(`- [User]: ${item.text.slice(0, 600)}`);
    } else if (item.kind === "assistant_text") {
      lines.push(`- [Main Assistant]: ${item.text.slice(0, 800)}`);
    } else if (item.kind === "tool_call") {
      const state = item.completed ? (item.is_error ? "FAILED" : "DONE") : "RUNNING";
      const argsStr = JSON.stringify(item.arguments ?? {}).slice(0, 240);
      const outStr = item.output
        ? (item.output.stdout || item.output.stderr || "").slice(0, 300)
        : "";
      lines.push(
        `- [Tool ${item.tool_name} (${state})]: args=${argsStr}${outStr ? ` | out=${outStr}` : ""}`,
      );
    } else if (item.kind === "system_note") {
      lines.push(`- [System]: ${item.text.slice(0, 250)}`);
    }
  }

  lines.push(
    `Answer the user's side question concisely with full awareness of the main chat above. Do not claim to have interrupted the main chat.`,
    BTW_CONTEXT_CLOSE,
  );
  return lines.join("\n");
}

function stripBtwContext(text: string): string {
  const endIdx = text.indexOf(BTW_CONTEXT_CLOSE);
  if (text.startsWith(BTW_CONTEXT_OPEN) && endIdx !== -1) {
    return text.slice(endIdx + BTW_CONTEXT_CLOSE.length).trim();
  }
  return text;
}

function summarizeMainActivity(mainThread: ThreadView | null): {
  streaming: boolean;
  label: string;
  runningTool: string | null;
} {
  if (!mainThread) {
    return { streaming: false, label: "No active main thread", runningTool: null };
  }
  const streaming = Boolean(mainThread.active_turn_id);
  const runningToolItem = [...mainThread.items]
    .reverse()
    .find((item): item is Extract<ThreadItem, { kind: "tool_call" }> => item.kind === "tool_call" && !item.completed);
  if (streaming && runningToolItem) {
    return {
      streaming: true,
      label: `Streaming · running ${runningToolItem.tool_name}`,
      runningTool: runningToolItem.tool_name,
    };
  }
  if (streaming) {
    return { streaming: true, label: "Streaming response…", runningTool: null };
  }
  const turns = mainThread.summary.turn_count;
  return {
    streaming: false,
    label: `Idle · ${turns} turn${turns === 1 ? "" : "s"}`,
    runningTool: null,
  };
}

interface BtwSideChatDrawerProps {
  open: boolean;
  mainThread: ThreadView | null;
  btwThread: ThreadView | null;
  activeModel: string;
  hasRealModels: boolean;
  onSendBtwPrompt: (prompt: string) => Promise<void>;
  onCancelBtwTurn: (threadId: string, turnId: string) => Promise<void>;
  onSendToMainChat: (message: string) => Promise<void>;
  onClose: () => void;
}

export function BtwSideChatDrawer({
  open,
  mainThread,
  btwThread,
  activeModel,
  hasRealModels,
  onSendBtwPrompt,
  onCancelBtwTurn,
  onSendToMainChat,
  onClose,
}: BtwSideChatDrawerProps) {
  const [draft, setDraft] = useState("");
  const [sending, setSending] = useState(false);
  const [relayingId, setRelayingId] = useState<string | null>(null);
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const inputRef = useRef<HTMLTextAreaElement | null>(null);

  const mainActivity = useMemo(() => summarizeMainActivity(mainThread), [mainThread]);
  const btwStreaming = Boolean(btwThread?.active_turn_id);
  const items = btwThread?.items ?? [];

  useEffect(() => {
    if (open) {
      setTimeout(() => inputRef.current?.focus(), 40);
    }
  }, [open]);

  useEffect(() => {
    if (!open || !scrollRef.current) return;
    scrollRef.current.scrollTop = scrollRef.current.scrollHeight;
  }, [open, items.length, btwStreaming]);

  if (!open) return null;

  const handleSend = async () => {
    const trimmed = draft.trim();
    if (!trimmed || sending || !hasRealModels) return;
    setSending(true);
    setDraft("");
    try {
      await onSendBtwPrompt(trimmed);
    } finally {
      setSending(false);
    }
  };

  const handleRelay = async (itemId: string, text: string) => {
    if (!text.trim() || relayingId) return;
    setRelayingId(itemId);
    try {
      await onSendToMainChat(`[From /btw side chat]\n${text.trim()}`);
    } finally {
      setRelayingId(null);
    }
  };

  return (
    <aside
      aria-label="/btw Side Chat"
      className="flex h-full w-full shrink-0 flex-col border-l border-[#2D313A] bg-[#16181D] sm:w-[380px] xl:w-[440px]"
    >
      <div className="flex h-[44px] shrink-0 items-center justify-between gap-2 border-b border-[#2D313A] bg-[#191B1F] px-3.5">
        <div className="flex min-w-0 items-center gap-2">
          <MessageSquareDashed className="h-4 w-4 shrink-0 text-indigo-400" />
          <span className="font-mono text-[12.5px] font-semibold text-[#ECEEF2]">/btw</span>
          <span className="truncate text-[12px] text-[#9AA2B1]">Side Chat</span>
        </div>
        <button
          type="button"
          onClick={onClose}
          aria-label="Close /btw side chat"
          title="Close /btw side chat"
          className="shrink-0 rounded p-1 text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
        >
          <X className="h-4 w-4" />
        </button>
      </div>

      <div className="flex items-center justify-between gap-2 border-b border-[#2D313A] bg-[#14161C] px-3.5 py-2 text-[11px]">
        <div className="flex min-w-0 items-center gap-2">
          <Eye className="h-3.5 w-3.5 shrink-0 text-sky-400" />
          <span
            className={`h-2 w-2 shrink-0 rounded-full ${
              mainActivity.streaming ? "animate-pulse bg-emerald-400" : "bg-[#687080]"
            }`}
          />
          <span className="truncate text-[#ECEEF2]" title={mainActivity.label}>
            Main: {mainActivity.label}
          </span>
        </div>
        {mainActivity.runningTool && (
          <span className="inline-flex shrink-0 items-center gap-1 rounded border border-indigo-400/30 bg-indigo-500/15 px-1.5 py-0.5 font-mono text-[10px] text-indigo-200">
            <Wrench className="h-2.5 w-2.5" />
            {mainActivity.runningTool}
          </span>
        )}
      </div>

      <div ref={scrollRef} className="min-h-0 flex-1 space-y-3 overflow-y-auto p-3.5 text-[13px]">
        {items.length === 0 ? (
          <div className="rounded-xl border border-[#2D313A] bg-[#191B1F] p-4 text-[12px] leading-relaxed text-[#9AA2B1]">
            <div className="mb-1.5 font-semibold text-[#ECEEF2]">
              Non-interrupting side chat
            </div>
            <p>
              Ask quick questions, check what the main chat is currently doing, or brainstorm
              without pausing the main turn.
            </p>
            <p className="mt-2 text-[#687080]">
              Every message automatically sees the main chat&apos;s live transcript and tool
              activity, and you can send any reply straight back to the main chat.
            </p>
          </div>
        ) : (
          items.map((item) => {
            if (item.kind === "user_message") {
              const display = stripBtwContext(item.text);
              return (
                <div key={item.item_id} className="flex justify-end">
                  <div className="max-w-[88%] rounded-2xl border border-indigo-500/30 bg-[#262A32] px-3 py-2 text-[12.5px] text-[#ECEEF2]">
                    {display}
                  </div>
                </div>
              );
            }
            if (item.kind === "assistant_text") {
              return (
                <div
                  key={item.item_id}
                  className="rounded-xl border border-[#2D313A] bg-[#191B1F] p-3"
                >
                  <div className="mb-1.5 flex items-center justify-between gap-2">
                    <span className="font-mono text-[10px] uppercase tracking-wider text-indigo-300">
                      /btw Assistant
                    </span>
                    <button
                      type="button"
                      disabled={relayingId !== null || !mainThread}
                      onClick={() => void handleRelay(item.item_id, item.text)}
                      title="Send this response to the main chat"
                      className="inline-flex items-center gap-1 rounded-md border border-indigo-400/30 bg-indigo-500/15 px-2 py-0.5 text-[10.5px] font-medium text-indigo-200 transition hover:bg-indigo-500/25 disabled:opacity-40"
                    >
                      <ArrowRight className="h-3 w-3" />
                      <span>{relayingId === item.item_id ? "Sending…" : "Send to main"}</span>
                    </button>
                  </div>
                  <MarkdownBlock text={item.text} />
                </div>
              );
            }
            if (item.kind === "system_note") {
              return (
                <div
                  key={item.item_id}
                  className="rounded-lg border border-white/[0.06] bg-[#14161C] px-2.5 py-1.5 font-mono text-[11px] text-[#9AA2B1]"
                >
                  {item.text}
                </div>
              );
            }
            return null;
          })
        )}

        {btwStreaming && (
          <div className="flex items-center gap-2 px-1 text-[11.5px] text-indigo-300">
            <span className="h-2 w-2 animate-pulse rounded-full bg-indigo-400" />
            <span>Thinking alongside main chat…</span>
          </div>
        )}
      </div>

      <div className="shrink-0 border-t border-[#2D313A] bg-[#191B1F] p-3">
        <div className="rounded-xl border border-[#2D313A] bg-[#14161C] p-2 focus-within:border-indigo-500/60">
          <textarea
            ref={inputRef}
            rows={2}
            disabled={!hasRealModels}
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
                ? "Ask anything about what the main chat is doing… (Enter to send)"
                : "Connect a provider in Settings first…"
            }
            className="w-full resize-none bg-transparent px-1 py-0.5 text-[13px] text-[#ECEEF2] outline-none placeholder:text-[#687080] disabled:cursor-not-allowed"
          />
          <div className="mt-1.5 flex items-center justify-between gap-2 border-t border-[#2D313A] pt-1.5">
            <span className="truncate font-mono text-[10.5px] text-[#687080]" title={activeModel}>
              {activeModel || "No model"}
            </span>
            <div className="flex items-center gap-1.5">
              {draft.trim() && mainThread && (
                <button
                  type="button"
                  disabled={sending}
                  onClick={() => {
                    const msg = draft.trim();
                    setDraft("");
                    void onSendToMainChat(`[From /btw] ${msg}`);
                  }}
                  title="Send this message directly into the main chat"
                  className="inline-flex items-center gap-1 rounded-md border border-[#2D313A] bg-[#202329] px-2 py-1 text-[11px] font-medium text-[#ECEEF2] transition hover:border-indigo-400/40"
                >
                  <ArrowRight className="h-3 w-3 text-indigo-300" />
                  <span>To Main</span>
                </button>
              )}
              {btwStreaming && btwThread?.active_turn_id ? (
                <button
                  type="button"
                  onClick={() =>
                    void onCancelBtwTurn(
                      btwThread.summary.thread_id,
                      btwThread.active_turn_id as string,
                    )
                  }
                  title="Stop side chat turn"
                  className="inline-flex items-center gap-1 rounded-md border border-rose-500/40 bg-rose-500/15 px-2.5 py-1 text-[11px] font-medium text-rose-200 hover:bg-rose-500/25"
                >
                  <Square className="h-3 w-3" />
                  <span>Stop</span>
                </button>
              ) : (
                <button
                  type="button"
                  disabled={sending || !draft.trim() || !hasRealModels}
                  onClick={() => void handleSend()}
                  className="inline-flex items-center gap-1 rounded-md bg-[#ECEEF2] px-2.5 py-1 text-[11px] font-semibold text-[#141518] transition hover:bg-white disabled:opacity-40"
                >
                  <Send className="h-3 w-3" />
                  <span>Ask</span>
                </button>
              )}
            </div>
          </div>
        </div>
      </div>
    </aside>
  );
}
