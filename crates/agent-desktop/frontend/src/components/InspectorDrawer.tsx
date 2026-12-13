import {
  CheckCircle2,
  Circle,
  Clock,
  FileDiff,
  GitBranch,
  Layers,
  ShieldCheck,
  X,
  XCircle,
} from "lucide-react";
import { useEffect } from "react";
import type { DagTaskStatus, SessionView, StudioSnapshot } from "../lib/types";
import { DiffDrawerPanel } from "./DiffDrawerPanel";

export type InspectorTab = "session" | "diffs";

interface InspectorDrawerProps {
  open: boolean;
  activeTab: InspectorTab;
  snapshot: StudioSnapshot;
  activeSession: SessionView | null;
  workspacePath: string | null;
  diffCount: number;
  selectedDiffFile?: string | null;
  selectedDiffFileSeq?: number;
  onChangeTab: (tab: InspectorTab) => void;
  onDiffCountChange: (count: number) => void;
  onNotify: (message: string, isError?: boolean) => void;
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
      return <Clock className="h-3.5 w-3.5 text-[#687080]" />;
    default:
      return <Circle className="h-3.5 w-3.5 text-[#687080]" />;
  }
}

export function InspectorDrawer({
  open,
  activeTab,
  snapshot,
  activeSession,
  workspacePath,
  diffCount,
  selectedDiffFile = null,
  selectedDiffFileSeq = 0,
  onChangeTab,
  onDiffCountChange,
  onNotify,
  onClose,
}: InspectorDrawerProps) {
  useEffect(() => {
    if (!open) return;
    const onKeyDown = (event: KeyboardEvent) => {
      const target = event.target as HTMLElement | null;
      const tag = target?.tagName ?? "";
      if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || target?.isContentEditable) return;
      if (event.key === "Escape") {
        event.preventDefault();
        onClose();
      }
    };
    document.addEventListener("keydown", onKeyDown);
    return () => document.removeEventListener("keydown", onKeyDown);
  }, [open, onClose]);

  if (!open) return null;

  const session = activeSession?.session ?? null;
  const dagNodes = session?.task_dag?.nodes ?? [];
  const budget = session?.budget;
  const tokPct =
    budget && budget.max_total_tokens > 0
      ? Math.min(100, Math.round((budget.tokens_used / budget.max_total_tokens) * 100))
      : 0;
  const stepPct =
    budget && budget.max_steps > 0
      ? Math.min(100, Math.round((budget.steps_used / budget.max_steps) * 100))
      : 0;

  const gateStatus =
    session?.status === "completed"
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
          : "border-[#2D313A] bg-[#141518] text-[#9AA2B1]";

  return (
    <aside
      aria-label="Inspector"
      className={`flex h-full w-full shrink-0 flex-col border-l border-[#2D313A] bg-[#191B1F] transition-[width] duration-150 sm:w-[300px] ${
        activeTab === "diffs" ? "sm:w-[380px] xl:w-[440px]" : ""
      }`}
    >
      <div className="flex h-[44px] shrink-0 items-center justify-between gap-2 border-b border-[#2D313A] px-3.5">
        <div className="flex items-center gap-1 rounded-lg border border-[#2D313A] bg-[#141518] p-0.5 text-[12px] font-medium" role="tablist" aria-label="Inspector tabs">
          <button
            type="button"
            role="tab"
            aria-selected={activeTab === "session"}
            onClick={() => onChangeTab("session")}
            className={`inline-flex items-center gap-1.5 rounded-md px-2.5 py-1 transition ${
              activeTab === "session"
                ? "bg-[#262A32] text-[#ECEEF2]"
                : "text-[#9AA2B1] hover:text-[#ECEEF2]"
            }`}
          >
            <Layers className="h-3.5 w-3.5 text-[#9AA2B1]" />
            <span>Session</span>
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={activeTab === "diffs"}
            onClick={() => onChangeTab("diffs")}
            className={`inline-flex items-center gap-1.5 rounded-md px-2.5 py-1 transition ${
              activeTab === "diffs"
                ? "bg-[#262A32] text-[#ECEEF2]"
                : "text-[#9AA2B1] hover:text-[#ECEEF2]"
            }`}
          >
            <FileDiff className="h-3.5 w-3.5 text-emerald-400" />
            <span>Diffs</span>
            {diffCount > 0 && (
              <span className="rounded-full bg-emerald-500/20 px-1.5 py-0.5 font-mono text-[10px] text-emerald-300">
                {diffCount}
              </span>
            )}
          </button>
        </div>
        <button
          type="button"
          onClick={onClose}
          aria-label="Close inspector drawer"
          title="Close right drawer (Esc)"
          className="shrink-0 rounded p-1 text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
        >
          <X className="h-4 w-4" />
        </button>
      </div>

      {activeTab === "diffs" ? (
        <DiffDrawerPanel
          workspacePath={workspacePath}
          refreshSignal={snapshot.diffs.length}
          selectedFilePath={selectedDiffFile}
          selectedFileSeq={selectedDiffFileSeq}
          onNotify={onNotify}
          onCountChange={onDiffCountChange}
        />
      ) : (
        <div className="flex-1 space-y-4 overflow-y-auto p-3.5 text-[13px]">
          <section className="studio-card p-3">
            <div className="mb-2 flex items-center justify-between gap-2">
              <span className="min-w-0 text-[12px] font-semibold text-[#9AA2B1]">Session Budget</span>
              <span className="max-w-[55%] shrink-0 truncate rounded bg-[#262A32] px-1.5 py-0.5 text-[11px] capitalize text-[#ECEEF2]" title={session ? session.status : "idle"}>
                {session ? session.status : "idle"}
              </span>
            </div>
            {budget ? (
              <div className="space-y-2.5">
                <div>
                  <div className="mb-1 flex items-baseline justify-between gap-2 font-mono text-[12px] text-[#9AA2B1]">
                    <span className="shrink-0">Tokens</span>
                    <span className="min-w-0 truncate text-right">
                      {budget.tokens_used.toLocaleString()} /{" "}
                      {budget.max_total_tokens.toLocaleString()}
                    </span>
                  </div>
                  <div className="h-1.5 overflow-hidden rounded-full bg-[#141518]">
                    <div
                      className="h-full rounded-full bg-[#ECEEF2]"
                      style={{ width: `${tokPct}%` }}
                    />
                  </div>
                </div>
                <div>
                  <div className="mb-1 flex items-baseline justify-between gap-2 font-mono text-[12px] text-[#9AA2B1]">
                    <span className="shrink-0">Steps</span>
                    <span className="min-w-0 truncate text-right">
                      {budget.steps_used} / {budget.max_steps}
                    </span>
                  </div>
                  <div className="h-1.5 overflow-hidden rounded-full bg-[#141518]">
                    <div
                      className="h-full rounded-full bg-emerald-400"
                      style={{ width: `${stepPct}%` }}
                    />
                  </div>
                </div>
                <div className="flex justify-between text-[12px] text-[#9AA2B1]">
                  <span>Max concurrency</span>
                  <span className="font-mono text-[#ECEEF2]">{budget.max_concurrency}</span>
                </div>
              </div>
            ) : (
              <p className="text-[#687080]">No active session budget yet.</p>
            )}
          </section>

          <section className="studio-card p-3">
            <div className="mb-2 flex items-center gap-1.5 text-[12px] font-semibold text-[#9AA2B1]">
              <ShieldCheck className="h-3.5 w-3.5 text-emerald-400" />
              <span>Verification Gates</span>
            </div>
            <div className="flex flex-wrap gap-1.5" title="Derived from the active session status">
              {["fmt", "clippy", "test"].map((gate) => (
                <span
                  key={gate}
                  className={`inline-flex shrink-0 items-center whitespace-nowrap rounded-full border px-2.5 py-0.5 font-mono text-[12px] ${gatePillClass}`}
                >
                  {gate}: {gateStatus}
                </span>
              ))}
            </div>
          </section>

          <section className="studio-card p-3">
            <div className="mb-2 text-[12px] font-semibold text-[#9AA2B1]">
              Task DAG ({dagNodes.length})
            </div>
            {dagNodes.length === 0 ? (
              <p className="text-[#687080]">No planned tasks yet.</p>
            ) : (
              <div className="space-y-1.5">
                {dagNodes.map((node) => (
                  <div
                    key={node.id}
                    className="rounded-lg border border-[#2D313A] bg-[#141518] p-2"
                  >
                    <div className="flex items-center justify-between gap-2">
                      <span className="flex min-w-0 flex-1 items-center gap-1.5 font-medium text-[#ECEEF2]">
                        <span className="inline-flex shrink-0">{dagStatusIcon(node.status)}</span>
                        <span className="min-w-0 truncate" title={node.title}>{node.title}</span>
                      </span>
                      <span className="shrink-0 rounded bg-[#262A32] px-1.5 py-0.5 font-mono text-[11px] whitespace-nowrap text-[#9AA2B1]">
                        {node.role}
                      </span>
                    </div>
                    <div className="mt-1 truncate font-mono text-[11px] text-[#687080]" title={`${node.status} · ${node.depends_on.length > 0 ? `depends on ${node.depends_on.join(", ")}` : "no dependencies"}`}>
                      {node.status}{node.depends_on.length > 0 ? ` · depends on ${node.depends_on.join(", ")}` : ""}
                    </div>
                  </div>
                ))}
              </div>
            )}
          </section>

          <section className="studio-card p-3">
            <div className="mb-2 flex items-center gap-1.5 text-[12px] font-semibold text-[#9AA2B1]">
              <GitBranch className="h-3.5 w-3.5 text-[#9AA2B1]" />
              <span>Worktrees ({session?.worktrees.length ?? 0})</span>
            </div>
            {!session || session.worktrees.length === 0 ? (
              <p className="truncate font-mono text-[12px] text-[#687080]">
                {snapshot.workspace ?? "Default workspace"}
              </p>
            ) : (
              <div className="space-y-1.5">
                {session.worktrees.map((wt) => (
                  <div
                    key={wt.task_id}
                    className="min-w-0 rounded-md border border-[#2D313A] bg-[#141518] px-2 py-1.5 font-mono text-[12px]"
                  >
                    <div className="truncate text-[#ECEEF2]" title={wt.branch}>{wt.branch}</div>
                    <div className="truncate text-[#687080]" title={wt.path}>{wt.path}</div>
                  </div>
                ))}
              </div>
            )}
          </section>
        </div>
      )}
    </aside>
  );
}
