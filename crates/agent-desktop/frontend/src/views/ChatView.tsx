import { useState } from "react";
import {
  ChevronDown,
  ChevronRight,
  GitFork,
  Play,
  Plus,
  Send,
  Square,
  Terminal,
} from "lucide-react";
import { MarkdownBlock } from "../components/MarkdownBlock";
import type { SessionView, ThreadItem, ThreadView } from "../lib/types";

interface ChatViewProps {
  threads: ThreadView[];
  selectedThreadId: string | null;
  activeSession: SessionView | null;
  onSelectThread: (threadId: string) => void;
  onCreateThread: () => Promise<void>;
  onSendPrompt: (threadId: string, prompt: string) => Promise<void>;
  onCancelTurn: (threadId: string, turnId: string) => Promise<void>;
  onPlanDag: (prompt: string) => Promise<void>;
  onRunControl: () => Promise<void>;
}

function ToolExecutionCard({
  item,
}: {
  item: Extract<ThreadItem, { kind: "tool_call" }>;
}) {
  const [open, setOpen] = useState(false);
  const out = item.output;
  const statusColor = !item.completed
    ? "text-indigo-300 border-indigo-500/30 bg-indigo-500/10"
    : item.is_error
      ? "text-rose-300 border-rose-500/30 bg-rose-500/10"
      : "text-emerald-300 border-emerald-500/30 bg-emerald-500/10";

  return (
    <div className="overflow-hidden rounded-xl border border-white/[0.08] bg-[#101218]">
      <button
        type="button"
        onClick={() => setOpen((v) => !v)}
        className="flex w-full items-center justify-between gap-3 px-3.5 py-2.5 text-left transition hover:bg-[#1b1f2b]"
      >
        <div className="flex min-w-0 items-center gap-2">
          {open ? (
            <ChevronDown className="h-3.5 w-3.5 text-slate-400" />
          ) : (
            <ChevronRight className="h-3.5 w-3.5 text-slate-400" />
          )}
          <Terminal className="h-3.5 w-3.5 text-sky-400" />
          <span className="truncate font-mono text-xs font-medium text-slate-200">
            {item.tool_name}
          </span>
        </div>

        <div className="flex shrink-0 items-center gap-2 font-mono text-[11px]">
          {out ? (
            <>
              <span className={`rounded-full border px-2 py-0.5 ${statusColor}`}>
                exit {out.exit_code ?? "n/a"}
              </span>
              <span className="text-slate-400">{out.duration_ms}ms</span>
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

      {open && (
        <div className="space-y-2 border-t border-white/[0.06] bg-[#090a0f] p-3 font-mono text-xs">
          <div>
            <div className="mb-1 text-[10px] uppercase tracking-wider text-slate-500">
              Arguments
            </div>
            <pre className="max-h-40 overflow-auto rounded border border-white/[0.06] bg-[#0b0c10] p-2 text-slate-300">
              {JSON.stringify(item.arguments, null, 2)}
            </pre>
          </div>
          {out?.stdout && (
            <div>
              <div className="mb-1 flex justify-between text-[10px] uppercase tracking-wider text-slate-500">
                <span>stdout</span>
                <span>
                  {out.total_lines} lines · {out.total_bytes} B
                </span>
              </div>
              <pre className="max-h-60 overflow-auto rounded border border-white/[0.06] bg-[#0b0c10] p-2 text-slate-200">
                {out.stdout}
              </pre>
            </div>
          )}
          {out?.stderr && (
            <div>
              <div className="mb-1 text-[10px] uppercase tracking-wider text-rose-400">
                stderr
              </div>
              <pre className="max-h-48 overflow-auto rounded border border-rose-500/20 bg-rose-950/20 p-2 text-rose-200">
                {out.stderr}
              </pre>
            </div>
          )}
        </div>
      )}
    </div>
  );
}

export function ChatView({
  threads,
  selectedThreadId,
  activeSession,
  onSelectThread,
  onCreateThread,
  onSendPrompt,
  onCancelTurn,
  onPlanDag,
  onRunControl,
}: ChatViewProps) {
  const [prompt, setPrompt] = useState("");
  const [busy, setBusy] = useState(false);

  const activeThread =
    threads.find((t) => t.summary.thread_id === selectedThreadId) ?? threads[0] ?? null;

  const handleSend = async () => {
    const text = prompt.trim();
    if (!text || !activeThread) return;
    setBusy(true);
    try {
      await onSendPrompt(activeThread.summary.thread_id, text);
      setPrompt("");
    } finally {
      setBusy(false);
    }
  };

  const handlePlan = async () => {
    const text = prompt.trim();
    if (!text) return;
    setBusy(true);
    try {
      await onPlanDag(text);
      setPrompt("");
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="flex h-full flex-col">
      <div className="flex items-center justify-between border-b border-white/[0.07] px-6 py-3">
        <div className="flex min-w-0 items-center gap-3">
          <h2 className="truncate text-sm font-semibold text-white">
            {activeThread
              ? activeThread.summary.title || activeThread.summary.thread_id
              : "No Thread Selected"}
          </h2>
          {activeThread && (
            <span className="rounded-full border border-white/[0.08] bg-[#141720] px-2.5 py-0.5 text-[11px] text-slate-400">
              {activeThread.status_label}
            </span>
          )}
          {threads.length > 1 && (
            <select
              value={activeThread?.summary.thread_id ?? ""}
              onChange={(e) => onSelectThread(e.target.value)}
              className="rounded-md border border-white/[0.08] bg-[#141720] px-2 py-1 text-xs text-slate-300 outline-none"
            >
              {threads.map((t) => (
                <option key={t.summary.thread_id} value={t.summary.thread_id}>
                  {t.summary.title || t.summary.thread_id}
                </option>
              ))}
            </select>
          )}
        </div>

        <div className="flex items-center gap-2">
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
            onClick={onCreateThread}
            className="inline-flex items-center gap-1.5 rounded-lg border border-white/[0.1] bg-[#141720] px-2.5 py-1.5 text-xs font-medium text-slate-200 transition hover:bg-[#1b1f2b]"
          >
            <Plus className="h-3.5 w-3.5" /> New Thread
          </button>
        </div>
      </div>

      <div className="flex-1 overflow-y-auto px-6 py-6">
        <div className="mx-auto max-w-3xl space-y-4">
          {!activeThread ? (
            <div className="studio-card flex flex-col items-center justify-center p-10 text-center">
              <p className="text-sm font-medium text-slate-200">
                Start a conversation with DarkHorse
              </p>
              <p className="mt-1 max-w-md text-xs text-slate-400">
                Create a thread to stream assistant deltas, inspect tool executions, or plan a
                session Task DAG through MasterController.
              </p>
              <button
                type="button"
                onClick={onCreateThread}
                className="mt-4 inline-flex items-center gap-1.5 rounded-lg bg-indigo-500 px-3.5 py-2 text-xs font-semibold text-white transition hover:bg-indigo-400"
              >
                <Plus className="h-3.5 w-3.5" /> Create Thread
              </button>
            </div>
          ) : activeThread.items.length === 0 ? (
            <div className="rounded-xl border border-dashed border-white/[0.08] p-8 text-center text-xs text-slate-400">
              Thread is ready. Enter a prompt below to send <span className="font-mono">turn/start</span> or{" "}
              <span className="font-mono">control/plan</span>.
            </div>
          ) : (
            activeThread.items.map((item) => {
              if (item.kind === "user_message") {
                return (
                  <div key={item.item_id} className="flex justify-end">
                    <div className="max-w-[85%] rounded-2xl border border-indigo-500/30 bg-indigo-500/15 px-4 py-2.5 text-sm text-indigo-100">
                      {item.text}
                    </div>
                  </div>
                );
              }
              if (item.kind === "assistant_text") {
                return (
                  <div key={item.item_id} className="studio-card px-4 py-3.5">
                    <MarkdownBlock text={item.text} />
                  </div>
                );
              }
              if (item.kind === "tool_call") {
                return <ToolExecutionCard key={item.item_id} item={item} />;
              }
              return (
                <div
                  key={item.item_id}
                  className="px-2 text-center font-mono text-[11px] text-slate-500"
                >
                  {item.text}
                </div>
              );
            })
          )}
        </div>
      </div>

      <div className="border-t border-white/[0.07] bg-[#0d0f15] px-6 py-3.5">
        <div className="mx-auto max-w-3xl">
          <div className="rounded-xl border border-white/[0.1] bg-[#141720] p-2.5 focus-within:border-indigo-500/60">
            <textarea
              rows={2}
              value={prompt}
              onChange={(e) => setPrompt(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && !e.shiftKey) {
                  e.preventDefault();
                  void handleSend();
                }
              }}
              placeholder={
                activeThread
                  ? "Message DarkHorse... (Enter to send, Shift+Enter for newline)"
                  : "Create a thread first, or enter an objective for Plan DAG..."
              }
              className="w-full resize-none bg-transparent px-1.5 py-1 text-sm text-white outline-none placeholder:text-slate-500"
            />
            <div className="mt-2 flex flex-wrap items-center justify-between gap-2 border-t border-white/[0.06] pt-2">
              <div className="flex items-center gap-1.5">
                <button
                  type="button"
                  disabled={busy || !prompt.trim() || !activeSession}
                  onClick={() => void handlePlan()}
                  title={
                    activeSession
                      ? `Plan Task DAG for session ${activeSession.session.title}`
                      : "Select a session in the sidebar first"
                  }
                  className="inline-flex items-center gap-1.5 rounded-lg border border-white/[0.08] bg-[#1b1f2b] px-2.5 py-1 text-xs font-medium text-slate-200 transition hover:border-indigo-400/40 hover:text-white disabled:opacity-40"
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
                disabled={busy || !prompt.trim() || !activeThread}
                onClick={() => void handleSend()}
                className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-500 px-3.5 py-1.5 text-xs font-semibold text-white transition hover:bg-indigo-400 disabled:opacity-40"
              >
                <Send className="h-3.5 w-3.5" />
                Send
              </button>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
