import { Check, Clock, MessageSquarePlus, Sparkles } from "lucide-react";
import type { Commitment } from "../../lib/types";

interface OpenLoopsStripProps {
  commitments: Commitment[];
  compactPill?: boolean;
  onStartThread: (commitment: Commitment) => void;
  onMarkDone: (commitment: Commitment) => void;
  onSnooze: (commitment: Commitment) => void;
  onOpenMemory?: () => void;
}

export function OpenLoopsStrip({
  commitments,
  compactPill = false,
  onStartThread,
  onMarkDone,
  onSnooze,
  onOpenMemory,
}: OpenLoopsStripProps) {
  if (commitments.length === 0) return null;

  if (compactPill) {
    const first = commitments[0];
    return (
      <div className="flex items-center gap-2 rounded-full border border-indigo-400/25 bg-[#1B1E27] px-3 py-1 text-[11px] text-slate-200">
        <Sparkles className="h-3 w-3 text-indigo-400" />
        <button
          type="button"
          onClick={onOpenMemory}
          className="max-w-[220px] truncate text-left hover:text-white"
          title={first.text}
        >
          {commitments.length} open loop{commitments.length === 1 ? "" : "s"}: {first.text}
        </button>
        <button
          type="button"
          onClick={() => onStartThread(first)}
          className="rounded px-1.5 py-0.5 text-[10px] font-medium text-indigo-300 hover:bg-indigo-500/20"
        >
          Start Thread
        </button>
        <button
          type="button"
          onClick={() => onMarkDone(first)}
          className="rounded px-1.5 py-0.5 text-[10px] text-emerald-300 hover:bg-emerald-500/20"
        >
          Done
        </button>
        <button
          type="button"
          onClick={() => onSnooze(first)}
          className="rounded px-1.5 py-0.5 text-[10px] text-slate-400 hover:bg-white/[0.08]"
        >
          Snooze 3d
        </button>
      </div>
    );
  }

  return (
    <div className="mt-6 w-full rounded-xl border border-white/[0.07] bg-[#181A20]/90 p-3.5">
      <div className="mb-2 flex items-center justify-between">
        <span className="inline-flex items-center gap-1.5 text-[11px] font-semibold uppercase tracking-wider text-slate-400">
          <Sparkles className="h-3 w-3 text-indigo-400" />
          Open Loops ({commitments.length})
        </span>
        {onOpenMemory && (
          <button
            type="button"
            onClick={onOpenMemory}
            className="text-[11px] text-indigo-300 hover:text-indigo-200"
          >
            Open Second Brain
          </button>
        )}
      </div>

      <div className="space-y-1.5">
        {commitments.slice(0, 4).map((item) => (
          <div
            key={item.id}
            className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-white/[0.05] bg-[#14151A] px-3 py-2 text-xs"
          >
            <span className="min-w-0 flex-1 truncate text-slate-200" title={item.text}>
              {item.text}
            </span>
            <div className="flex shrink-0 items-center gap-1">
              <button
                type="button"
                onClick={() => onStartThread(item)}
                className="inline-flex items-center gap-1 rounded-md border border-indigo-400/30 bg-indigo-500/15 px-2 py-1 text-[11px] font-medium text-indigo-200 hover:bg-indigo-500/25"
              >
                <MessageSquarePlus className="h-3 w-3" />
                Start Thread
              </button>
              <button
                type="button"
                onClick={() => onMarkDone(item)}
                className="inline-flex items-center gap-1 rounded-md border border-emerald-400/25 bg-emerald-500/10 px-2 py-1 text-[11px] text-emerald-300 hover:bg-emerald-500/20"
              >
                <Check className="h-3 w-3" />
                Done
              </button>
              <button
                type="button"
                onClick={() => onSnooze(item)}
                className="inline-flex items-center gap-1 rounded-md border border-white/[0.08] bg-[#1E2129] px-2 py-1 text-[11px] text-slate-300 hover:text-white"
              >
                <Clock className="h-3 w-3" />
                Snooze (3d)
              </button>
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}
