import {
  CheckCircle2,
  Circle,
  Clock,
  GitBranch,
  Layers,
  ShieldCheck,
  X,
  XCircle,
} from "lucide-react";
import type { DagTaskStatus, SessionView, StudioSnapshot } from "../lib/types";

interface InspectorDrawerProps {
  open: boolean;
  snapshot: StudioSnapshot;
  activeSession: SessionView | null;
  onClose: () => void;
}

function dagStatusIcon(status: DagTaskStatus) {
  switch (status) {
    case "succeeded":
      return <CheckCircle2 className="h-3.5 w-3.5 text-emerald-400" />;
    case "running":
      return <span className="spinner-ring h-3.5 w-3.5" />;
    case "failed":
      return <XCircle className="h-3.5 w-3.5 text-rose-400" />;
    case "skipped":
      return <Clock className="h-3.5 w-3.5 text-slate-500" />;
    default:
      return <Circle className="h-3.5 w-3.5 text-slate-500" />;
  }
}

export function InspectorDrawer({
  open,
  snapshot,
  activeSession,
  onClose,
}: InspectorDrawerProps) {
  if (!open) return null;

  const session = activeSession?.session ?? null;
  const dagNodes = session?.task_dag?.nodes ?? [];
  const budget = session?.budget;
  const tokPct = budget && budget.max_total_tokens > 0
    ? Math.min(100, Math.round((budget.tokens_used / budget.max_total_tokens) * 100))
    : 0;
  const stepPct = budget && budget.max_steps > 0
    ? Math.min(100, Math.round((budget.steps_used / budget.max_steps) * 100))
    : 0;

  const gateStatus = session?.status === "completed"
    ? "passed"
    : session?.status === "verifying"
      ? "running"
      : session?.status === "failed"
        ? "failed"
        : "pending";

  const gatePillClass =
    gateStatus === "passed"
      ? "border-emerald-500/30 bg-emerald-500/15 text-emerald-300"
      : gateStatus === "running"
        ? "border-amber-500/30 bg-amber-500/15 text-amber-300"
        : gateStatus === "failed"
          ? "border-rose-500/30 bg-rose-500/15 text-rose-300"
          : "border-white/[0.08] bg-white/[0.04] text-slate-400";

  return (
    <aside className="flex h-full w-[300px] shrink-0 flex-col border-l border-white/[0.07] bg-[#101218]">
      <div className="flex items-center justify-between border-b border-white/[0.07] px-3.5 py-3">
        <div className="flex items-center gap-2 text-xs font-semibold uppercase tracking-wider text-slate-300">
          <Layers className="h-3.5 w-3.5 text-indigo-400" />
          <span>Session Inspector</span>
        </div>
        <button
          type="button"
          onClick={onClose}
          className="rounded p-1 text-slate-400 transition hover:bg-[#1b1f2b] hover:text-white"
        >
          <X className="h-4 w-4" />
        </button>
      </div>

      <div className="flex-1 space-y-4 overflow-y-auto p-3.5 text-xs">
        <section className="studio-card p-3">
          <div className="mb-2 flex items-center justify-between">
            <span className="text-[11px] font-semibold uppercase tracking-wider text-slate-400">
              Session Budget
            </span>
            <span className="rounded bg-white/[0.06] px-1.5 py-0.5 text-[10.5px] capitalize text-slate-300">
              {session ? session.status : "no session"}
            </span>
          </div>
          {budget ? (
            <div className="space-y-2.5">
              <div>
                <div className="mb-1 flex justify-between font-mono text-[11px] text-slate-400">
                  <span>Tokens</span>
                  <span>
                    {budget.tokens_used.toLocaleString()} /{" "}
                    {budget.max_total_tokens.toLocaleString()}
                  </span>
                </div>
                <div className="h-1.5 overflow-hidden rounded-full bg-[#0b0c10]">
                  <div
                    className="h-full rounded-full bg-indigo-500 transition-all"
                    style={{ width: `${tokPct}%` }}
                  />
                </div>
              </div>
              <div>
                <div className="mb-1 flex justify-between font-mono text-[11px] text-slate-400">
                  <span>Steps</span>
                  <span>
                    {budget.steps_used} / {budget.max_steps}
                  </span>
                </div>
                <div className="h-1.5 overflow-hidden rounded-full bg-[#0b0c10]">
                  <div
                    className="h-full rounded-full bg-emerald-400 transition-all"
                    style={{ width: `${stepPct}%` }}
                  />
                </div>
              </div>
              <div className="flex justify-between text-[11px] text-slate-400">
                <span>Max concurrency</span>
                <span className="font-mono text-slate-200">{budget.max_concurrency}</span>
              </div>
            </div>
          ) : (
            <p className="text-slate-500">
              Select or create a session to inspect token/step budgets.
            </p>
          )}
        </section>

        <section className="studio-card p-3">
          <div className="mb-2 flex items-center gap-1.5 text-[11px] font-semibold uppercase tracking-wider text-slate-400">
            <ShieldCheck className="h-3.5 w-3.5 text-emerald-400" />
            <span>Verification Gates</span>
          </div>
          <div className="flex flex-wrap gap-1.5">
            {["fmt", "clippy", "test"].map((gate) => (
              <span
                key={gate}
                className={`inline-flex items-center gap-1 rounded-full border px-2.5 py-0.5 font-mono text-[11px] ${gatePillClass}`}
              >
                {gate}: {gateStatus}
              </span>
            ))}
          </div>
        </section>

        <section className="studio-card p-3">
          <div className="mb-2 flex items-center justify-between">
            <span className="text-[11px] font-semibold uppercase tracking-wider text-slate-400">
              Task DAG ({dagNodes.length})
            </span>
          </div>
          {dagNodes.length === 0 ? (
            <p className="text-slate-500">
              No planned DAG nodes yet. Use <span className="font-mono text-slate-300">Plan DAG</span> in Chat.
            </p>
          ) : (
            <div className="space-y-1.5">
              {dagNodes.map((node) => (
                <div
                  key={node.id}
                  className="rounded-lg border border-white/[0.06] bg-[#0b0c10] p-2"
                >
                  <div className="flex items-center justify-between gap-2">
                    <span className="flex min-w-0 items-center gap-1.5 font-medium text-slate-200">
                      {dagStatusIcon(node.status)}
                      <span className="truncate">{node.title}</span>
                    </span>
                    <span className="shrink-0 rounded bg-indigo-500/15 px-1.5 py-0.5 font-mono text-[10px] text-indigo-300">
                      {node.role}
                    </span>
                  </div>
                  {node.depends_on.length > 0 && (
                    <div className="mt-1 truncate font-mono text-[10px] text-slate-500">
                      deps: {node.depends_on.join(", ")}
                    </div>
                  )}
                </div>
              ))}
            </div>
          )}
        </section>

        <section className="studio-card p-3">
          <div className="mb-2 flex items-center gap-1.5 text-[11px] font-semibold uppercase tracking-wider text-slate-400">
            <GitBranch className="h-3.5 w-3.5 text-sky-400" />
            <span>Worktrees ({session?.worktrees.length ?? 0})</span>
          </div>
          {!session || session.worktrees.length === 0 ? (
            <p className="text-slate-500">
              Workspace: <span className="font-mono text-slate-300">{snapshot.workspace ?? "default"}</span>
            </p>
          ) : (
            <div className="space-y-1.5">
              {session.worktrees.map((wt) => (
                <div
                  key={wt.task_id}
                  className="rounded-md border border-white/[0.06] bg-[#0b0c10] px-2 py-1.5 font-mono text-[11px]"
                >
                  <div className="text-sky-300">{wt.branch}</div>
                  <div className="truncate text-slate-500">{wt.path}</div>
                </div>
              ))}
            </div>
          )}
        </section>
      </div>
    </aside>
  );
}
