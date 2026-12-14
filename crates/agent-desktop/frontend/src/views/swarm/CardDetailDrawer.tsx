import { useState } from "react";
import {
  CheckCircle2,
  FileCode2,
  GitBranch,
  GitMerge,
  ListChecks,
  Plus,
  RotateCcw,
  X,
  XCircle,
} from "lucide-react";
import type { BoardCard, BoardColumn } from "../../lib/types";

interface CardDetailDrawerProps {
  card: BoardCard;
  subtasks: BoardCard[];
  onClose: () => void;
  onMove: (cardId: string, column: BoardColumn) => Promise<void>;
  onApproveMerge: (cardId: string) => Promise<void>;
  onReject: (cardId: string, reason: string) => Promise<void>;
  onCreateSubtask: (parentCardId: string, title: string) => Promise<void>;
}

const COLUMN_LABELS: Record<BoardColumn, string> = {
  pending: "Pending",
  auto: "Auto",
  in_progress: "In Progress",
  in_testing: "In Testing",
  completed: "Completed",
};

export function CardDetailDrawer({
  card,
  subtasks,
  onClose,
  onMove,
  onApproveMerge,
  onReject,
  onCreateSubtask,
}: CardDetailDrawerProps) {
  const [rejectReason, setRejectReason] = useState("");
  const [subtaskTitle, setSubtaskTitle] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const runAction = async (fn: () => Promise<void>) => {
    setBusy(true);
    setError(null);
    try {
      await fn();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="fixed inset-y-0 right-0 z-40 flex w-full max-w-2xl flex-col border-l border-white/[0.1] bg-[#111319] shadow-2xl">
      <div className="flex items-start justify-between gap-3 border-b border-white/[0.08] px-5 py-4">
        <div className="min-w-0">
          <div className="flex flex-wrap items-center gap-2">
            <span className="rounded bg-indigo-500/20 px-2 py-0.5 font-mono text-[10.5px] font-semibold uppercase text-indigo-300">
              {COLUMN_LABELS[card.column]}
            </span>
            {card.worktree_branch && (
              <span className="inline-flex items-center gap-1 rounded bg-emerald-500/15 px-2 py-0.5 font-mono text-[10.5px] text-emerald-300">
                <GitBranch className="h-3 w-3" />
                {card.worktree_branch}
              </span>
            )}
          </div>
          <h3 className="mt-1.5 text-[16px] font-semibold text-white">{card.title}</h3>
          {card.description && (
            <p className="mt-1 text-[12.5px] text-slate-400">{card.description}</p>
          )}
        </div>
        <button
          type="button"
          onClick={onClose}
          aria-label="Close card details"
          className="rounded-lg p-1.5 text-slate-400 transition hover:bg-white/[0.06] hover:text-white"
        >
          <X className="h-4 w-4" />
        </button>
      </div>

      <div className="min-h-0 flex-1 space-y-5 overflow-y-auto px-5 py-4">
        {error && (
          <div className="rounded-lg border border-rose-500/40 bg-rose-950/40 px-3 py-2 text-[12px] text-rose-200">
            {error}
          </div>
        )}

        {card.rejection_reason && (
          <div className="rounded-lg border border-amber-500/40 bg-amber-950/30 px-3 py-2 text-[12px] text-amber-200">
            <span className="font-semibold">Requested changes: </span>
            {card.rejection_reason}
          </div>
        )}

        <section>
          <div className="text-[11px] font-semibold uppercase tracking-wider text-slate-400">
            Quick Move
          </div>
          <div className="mt-2 flex flex-wrap gap-1.5">
            {(["pending", "auto", "in_progress", "in_testing", "completed"] as BoardColumn[]).map(
              (col) => (
                <button
                  key={col}
                  type="button"
                  disabled={busy || card.column === col}
                  onClick={() => void runAction(() => onMove(card.id, col))}
                  className={`rounded-md border px-2.5 py-1 text-[11.5px] font-medium transition ${
                    card.column === col
                      ? "border-indigo-400/50 bg-indigo-500/20 text-indigo-200"
                      : "border-white/[0.1] bg-[#181b23] text-slate-300 hover:border-white/25 hover:text-white"
                  }`}
                >
                  {COLUMN_LABELS[col]}
                </button>
              ),
            )}
          </div>
        </section>

        {card.plan && (
          <section className="rounded-xl border border-white/[0.08] bg-[#161922] p-3.5">
            <div className="flex items-center gap-1.5 text-[11px] font-semibold uppercase tracking-wider text-slate-400">
              <ListChecks className="h-3.5 w-3.5 text-indigo-400" />
              Execution Plan
            </div>
            <pre className="mt-2 whitespace-pre-wrap font-sans text-[12.5px] leading-relaxed text-slate-200">
              {card.plan}
            </pre>
          </section>
        )}

        <section className="rounded-xl border border-white/[0.08] bg-[#161922] p-3.5">
          <div className="text-[11px] font-semibold uppercase tracking-wider text-slate-400">
            Subtasks ({subtasks.length})
          </div>
          {subtasks.length > 0 && (
            <ul className="mt-2 space-y-1.5">
              {subtasks.map((child) => (
                <li
                  key={child.id}
                  className="flex items-center justify-between gap-2 rounded-lg border border-white/[0.06] bg-[#101218] px-3 py-1.5 text-[12px]"
                >
                  <span className="truncate text-slate-200">{child.title}</span>
                  <span className="shrink-0 rounded bg-white/[0.06] px-1.5 py-0.5 font-mono text-[10px] text-slate-400">
                    {COLUMN_LABELS[child.column]}
                  </span>
                </li>
              ))}
            </ul>
          )}
          <div className="mt-2.5 flex gap-2">
            <input
              type="text"
              value={subtaskTitle}
              onChange={(e) => setSubtaskTitle(e.target.value)}
              placeholder="Add subtask title…"
              onKeyDown={(e) => {
                if (e.key === "Enter" && subtaskTitle.trim()) {
                  const title = subtaskTitle.trim();
                  setSubtaskTitle("");
                  void runAction(() => onCreateSubtask(card.id, title));
                }
              }}
              className="min-w-0 flex-1 rounded-lg border border-white/[0.1] bg-[#0c0e13] px-2.5 py-1.5 text-[12px] text-white outline-none placeholder:text-slate-500 focus:border-indigo-400/60"
            />
            <button
              type="button"
              disabled={busy || !subtaskTitle.trim()}
              onClick={() => {
                const title = subtaskTitle.trim();
                if (!title) return;
                setSubtaskTitle("");
                void runAction(() => onCreateSubtask(card.id, title));
              }}
              className="inline-flex items-center gap-1 rounded-lg bg-white/[0.08] px-2.5 py-1.5 text-[12px] font-medium text-white transition hover:bg-white/[0.14] disabled:opacity-40"
            >
              <Plus className="h-3.5 w-3.5" />
              Add
            </button>
          </div>
        </section>

        {card.implementation_summary && (
          <section className="rounded-xl border border-white/[0.08] bg-[#161922] p-3.5 space-y-3">
            <div className="text-[11px] font-semibold uppercase tracking-wider text-slate-400">
              Implementation Summary
            </div>
            <p className="text-[12.5px] leading-relaxed text-slate-200">
              {card.implementation_summary.summary}
            </p>

            {card.implementation_summary.verification_results.length > 0 && (
              <div>
                <div className="text-[10.5px] font-semibold uppercase tracking-wider text-slate-500">
                  Verification Gates
                </div>
                <div className="mt-1.5 flex flex-wrap gap-1.5">
                  {card.implementation_summary.verification_results.map((gate) => (
                    <span
                      key={gate.label}
                      className={`inline-flex items-center gap-1 rounded-full border px-2.5 py-0.5 font-mono text-[11px] ${
                        gate.passed
                          ? "border-emerald-500/40 bg-emerald-500/15 text-emerald-300"
                          : "border-rose-500/40 bg-rose-500/15 text-rose-300"
                      }`}
                    >
                      {gate.passed ? (
                        <CheckCircle2 className="h-3 w-3" />
                      ) : (
                        <XCircle className="h-3 w-3" />
                      )}
                      <span>{gate.label}</span>
                      <span className="opacity-70">{gate.duration_ms}ms</span>
                    </span>
                  ))}
                </div>
              </div>
            )}

            {card.implementation_summary.files_touched.length > 0 && (
              <div>
                <div className="text-[10.5px] font-semibold uppercase tracking-wider text-slate-500">
                  Files Touched ({card.implementation_summary.files_touched.length})
                </div>
                <div className="mt-1.5 flex flex-wrap gap-1.5">
                  {card.implementation_summary.files_touched.map((file) => (
                    <span
                      key={file}
                      className="inline-flex items-center gap-1 rounded bg-[#0e1016] px-2 py-0.5 font-mono text-[11px] text-slate-300"
                    >
                      <FileCode2 className="h-3 w-3 text-sky-400" />
                      {file}
                    </span>
                  ))}
                </div>
              </div>
            )}
          </section>
        )}

        {card.worktree_diff && (
          <section className="rounded-xl border border-white/[0.08] bg-[#161922] p-3.5">
            <div className="text-[11px] font-semibold uppercase tracking-wider text-slate-400">
              Worktree Diff
            </div>
            <pre className="mt-2 max-h-72 overflow-auto rounded-lg bg-[#0b0d12] p-3 font-mono text-[11px] leading-relaxed text-slate-300">
              {card.worktree_diff}
            </pre>
          </section>
        )}
      </div>

      {card.column === "in_testing" && (
        <div className="space-y-2.5 border-t border-white/[0.08] bg-[#141720] px-5 py-3.5">
          <input
            type="text"
            value={rejectReason}
            onChange={(e) => setRejectReason(e.target.value)}
            placeholder="Optional feedback if requesting changes…"
            className="w-full rounded-lg border border-white/[0.1] bg-[#0c0e13] px-3 py-1.5 text-[12px] text-white outline-none placeholder:text-slate-500 focus:border-amber-400/60"
          />
          <div className="flex items-center justify-end gap-2">
            <button
              type="button"
              disabled={busy}
              onClick={() =>
                void runAction(async () => {
                  await onReject(card.id, rejectReason.trim() || "Changes requested");
                  setRejectReason("");
                })
              }
              className="inline-flex items-center gap-1.5 rounded-lg border border-amber-400/40 bg-amber-500/15 px-3 py-1.5 text-[12.5px] font-semibold text-amber-200 transition hover:bg-amber-500/25 disabled:opacity-40"
            >
              <RotateCcw className="h-3.5 w-3.5" />
              Request Changes
            </button>
            <button
              type="button"
              disabled={busy}
              onClick={() => void runAction(() => onApproveMerge(card.id))}
              className="inline-flex items-center gap-1.5 rounded-lg bg-emerald-500 px-3.5 py-1.5 text-[12.5px] font-semibold text-slate-950 transition hover:bg-emerald-400 disabled:opacity-40"
            >
              <GitMerge className="h-3.5 w-3.5" />
              Approve &amp; Merge
            </button>
          </div>
        </div>
      )}
    </div>
  );
}
