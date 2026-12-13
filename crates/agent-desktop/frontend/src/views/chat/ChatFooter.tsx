import { Activity, Database, DollarSign, GitFork, Play, Send } from "lucide-react";
import type { SessionView, ThreadView } from "../../lib/types";

interface ChatFooterProps {
  activeThread: ThreadView | null;
  activeSession: SessionView | null;
  draftText: string;
  draftKey: string;
  busy: boolean;
  contextTokens: number;
  maxContextTokens: number;
  contextPct: number | null;
  contextBarColor: string;
  costDisplay: string;
  cacheHitPct: number | null;
  turnCount: number;
  onDraftChange: (threadKey: string, text: string) => void;
  onSend: () => void;
  onPlan: () => void;
  onRunControl: () => void;
}

export function ChatFooter({
  activeThread,
  activeSession,
  draftText,
  draftKey,
  busy,
  contextTokens,
  maxContextTokens,
  contextPct,
  contextBarColor,
  costDisplay,
  cacheHitPct,
  turnCount,
  onDraftChange,
  onSend,
  onPlan,
  onRunControl,
}: ChatFooterProps) {
  const telemetry = activeThread?.telemetry;
  return (
    <div className="w-full border-t border-[#2D313A] bg-[#141518] px-6 py-3.5">
      <div className="mb-2 flex w-full flex-wrap items-center justify-between gap-3 px-0.5 font-mono text-[11px] text-[#9AA2B1]">
        <div className="flex flex-wrap items-center gap-3.5">
          <div
            className="inline-flex items-center gap-2"
            title={
              maxContextTokens > 0
                ? `Context window: ${contextTokens.toLocaleString()} / ${maxContextTokens.toLocaleString()} tokens`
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
              onSend();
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
              onClick={onPlan}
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
              onClick={onRunControl}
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
            onClick={onSend}
            className="inline-flex items-center gap-1.5 rounded-lg bg-[#ECEEF2] px-3.5 py-1.5 text-xs font-semibold text-[#141518] transition hover:bg-white disabled:opacity-40"
          >
            <Send className="h-3.5 w-3.5" />
            Send
          </button>
        </div>
      </div>
    </div>
  );
}
