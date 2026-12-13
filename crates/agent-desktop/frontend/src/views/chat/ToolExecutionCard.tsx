import { useState } from "react";
import {
  AlertTriangle,
  ChevronDown,
  ChevronRight,
  GitBranch,
  History,
  RotateCcw,
  Terminal,
} from "lucide-react";
import type { ThreadItem } from "../../lib/types";

export function RecoveryBadge({ status }: { status?: string | null }) {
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

interface ToolExecutionCardProps {
  item: Extract<ThreadItem, { kind: "tool_call" }>;
  onFork: () => void;
  onRewind: () => void;
  canRewind: boolean;
}

export function ToolExecutionCard({ item, onFork, onRewind, canRewind }: ToolExecutionCardProps) {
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
            title="Fork thread from this tool step"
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
