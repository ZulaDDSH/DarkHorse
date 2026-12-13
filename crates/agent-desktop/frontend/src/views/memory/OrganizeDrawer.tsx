import { Check, Loader2, RotateCcw, Sparkles, X } from "lucide-react";
import type { MemoryOrganizeResult } from "../../lib/types";

interface OrganizeDrawerProps {
  open: boolean;
  loading: boolean;
  result: MemoryOrganizeResult | null;
  lastRollbackId: string | null;
  onClose: () => void;
  onRefreshDryRun: () => Promise<void>;
  onApply: () => Promise<void>;
  onUndo: (snapshotId: string) => Promise<void>;
}

export function OrganizeDrawer({
  open,
  loading,
  result,
  lastRollbackId,
  onClose,
  onRefreshDryRun,
  onApply,
  onUndo,
}: OrganizeDrawerProps) {
  if (!open) return null;

  const suggestions = result?.suggestions ?? [];

  return (
    <aside className="flex h-full w-full max-w-[400px] shrink-0 flex-col border-l border-white/[0.08] bg-[#16181E]">
      <div className="flex items-center justify-between border-b border-white/[0.07] px-4 py-3">
        <div className="flex items-center gap-2">
          <Sparkles className="h-4 w-4 text-indigo-400" />
          <div>
            <h3 className="text-xs font-semibold text-white">Project Organizer</h3>
            <p className="text-[11px] text-slate-400">
              Preview deterministic project, topic, link &amp; revision updates
            </p>
          </div>
        </div>
        <button
          type="button"
          onClick={onClose}
          className="rounded p-1 text-slate-400 hover:bg-white/[0.06] hover:text-white"
        >
          <X className="h-4 w-4" />
        </button>
      </div>

      <div className="flex-1 space-y-2.5 overflow-y-auto p-4 text-xs">
        {loading ? (
          <div className="flex items-center justify-center gap-2 py-12 text-slate-400">
            <Loader2 className="h-4 w-4 animate-spin" />
            Analyzing notes against projects...
          </div>
        ) : suggestions.length === 0 ? (
          <div className="rounded-xl border border-white/[0.07] bg-[#1C1F27] p-4 text-center text-slate-400">
            All notes are already organized.
          </div>
        ) : (
          suggestions.map((item) => (
            <div
              key={item.note_id}
              className="rounded-xl border border-white/[0.08] bg-[#1C1F27] p-3"
            >
              <p className="font-semibold text-white">{item.title}</p>
              <p className="mt-0.5 font-mono text-[10px] text-slate-500">{item.note_id}</p>
              <div className="mt-2 flex flex-wrap gap-1.5 font-mono text-[10px]">
                {item.suggested_project_name && (
                  <span className="rounded bg-indigo-500/20 px-1.5 py-0.5 text-indigo-200">
                    project: {item.suggested_project_name}
                  </span>
                )}
                {item.suggested_topic && (
                  <span className="rounded bg-emerald-500/15 px-1.5 py-0.5 text-emerald-200">
                    topic: #{item.suggested_topic}
                  </span>
                )}
                {item.suggested_supersedes && (
                  <span className="rounded bg-amber-500/15 px-1.5 py-0.5 text-amber-200">
                    supersedes: {item.suggested_supersedes}
                  </span>
                )}
                {item.suggested_links.length > 0 && (
                  <span className="rounded bg-white/[0.07] px-1.5 py-0.5 text-slate-300">
                    +{item.suggested_links.length} link(s)
                  </span>
                )}
              </div>
              <p className="mt-1.5 text-[11px] text-slate-400">{item.reason}</p>
            </div>
          ))
        )}
      </div>

      <div className="flex items-center justify-between gap-2 border-t border-white/[0.07] px-4 py-3">
        <div className="flex items-center gap-2">
          <button
            type="button"
            disabled={loading}
            onClick={() => void onRefreshDryRun()}
            className="rounded-lg border border-white/[0.1] bg-[#1E212B] px-2.5 py-1.5 text-xs text-slate-300 hover:text-white disabled:opacity-50"
          >
            Re-scan
          </button>
          {lastRollbackId && (
            <button
              type="button"
              disabled={loading}
              onClick={() => void onUndo(lastRollbackId)}
              className="inline-flex items-center gap-1 rounded-lg border border-amber-500/35 bg-amber-500/10 px-2.5 py-1.5 text-xs text-amber-200 hover:bg-amber-500/20 disabled:opacity-50"
            >
              <RotateCcw className="h-3.5 w-3.5" />
              Undo
            </button>
          )}
        </div>
        <button
          type="button"
          disabled={loading || suggestions.length === 0}
          onClick={() => void onApply()}
          className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-500 px-3 py-1.5 text-xs font-semibold text-white hover:bg-indigo-400 disabled:opacity-50"
        >
          <Check className="h-3.5 w-3.5" />
          Apply ({suggestions.length})
        </button>
      </div>
    </aside>
  );
}
