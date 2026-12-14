import { useCallback, useEffect, useMemo, useState } from "react";
import {
  AlertTriangle,
  Check,
  CheckCircle2,
  FolderGit2,
  GitBranch,
  History,
  Loader2,
  RefreshCw,
  Shield,
  Trash2,
} from "lucide-react";
import {
  gitWorktreeCleanupMerged,
  gitWorktreeList,
  gitWorktreePrune,
  gitWorktreeRemove,
  type WorktreeInfo,
} from "../lib/tauri";

const WORKTREE_LOG_KEY = "darkhorse.worktree.log.v1";
const MAX_LOG_ENTRIES = 50;

interface WorktreeLogEntry {
  id: string;
  timestamp: string;
  action: string;
  detail: string;
  isError?: boolean;
}

type WorktreeFilter = "all" | "merged_clean" | "dirty" | "clean" | "prunable";

function loadWorktreeLogs(): WorktreeLogEntry[] {
  if (typeof window === "undefined" || !window.localStorage) return [];
  try {
    const raw = window.localStorage.getItem(WORKTREE_LOG_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed.slice(0, MAX_LOG_ENTRIES) as WorktreeLogEntry[];
  } catch {
    return [];
  }
}

function saveWorktreeLogs(entries: WorktreeLogEntry[]): void {
  if (typeof window === "undefined" || !window.localStorage) return;
  try {
    window.localStorage.setItem(WORKTREE_LOG_KEY, JSON.stringify(entries.slice(0, MAX_LOG_ENTRIES)));
  } catch {
    void 0;
  }
}

interface WorktreeLoggerPanelProps {
  workspace?: string | null;
  onNotify?: (message: string, isError?: boolean) => void;
  onWorktreeSummaryChange?: (summary: {
    total: number;
    mergedClean: number;
    dirty: number;
    prunable: number;
  }) => void;
}

export function WorktreeLoggerPanel({
  workspace,
  onNotify,
  onWorktreeSummaryChange,
}: WorktreeLoggerPanelProps) {
  const [worktrees, setWorktrees] = useState<WorktreeInfo[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [filter, setFilter] = useState<WorktreeFilter>("all");
  const [deleteBranches, setDeleteBranches] = useState(true);
  const [busyPath, setBusyPath] = useState<string | null>(null);
  const [bulkBusy, setBulkBusy] = useState(false);
  const [confirmForcePath, setConfirmForcePath] = useState<string | null>(null);
  const [logs, setLogs] = useState<WorktreeLogEntry[]>(() => loadWorktreeLogs());

  const appendLog = useCallback((action: string, detail: string, isError = false) => {
    setLogs((prev) => {
      const next: WorktreeLogEntry[] = [
        {
          id: `${Date.now()}-${Math.random().toString(36).slice(2, 7)}`,
          timestamp: new Date().toLocaleTimeString(),
          action,
          detail,
          isError,
        },
        ...prev,
      ].slice(0, MAX_LOG_ENTRIES);
      saveWorktreeLogs(next);
      return next;
    });
  }, []);

  const refresh = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const list = await gitWorktreeList(workspace);
      setWorktrees(list);
      const mergedClean = list.filter((w) => w.category === "merged_clean").length;
      const dirty = list.filter((w) => w.category === "dirty").length;
      const prunable = list.filter((w) => w.category === "prunable").length;
      onWorktreeSummaryChange?.({
        total: list.length,
        mergedClean,
        dirty,
        prunable,
      });
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      setError(msg);
      appendLog("Scan failed", msg, true);
    } finally {
      setLoading(false);
    }
  }, [workspace, appendLog, onWorktreeSummaryChange]);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  const counts = useMemo(() => {
    const mergedClean = worktrees.filter((w) => w.category === "merged_clean").length;
    const dirty = worktrees.filter((w) => w.category === "dirty").length;
    const clean = worktrees.filter((w) => w.category === "clean").length;
    const prunable = worktrees.filter((w) => w.category === "prunable").length;
    return {
      total: worktrees.length,
      mergedClean,
      dirty,
      clean,
      prunable,
    };
  }, [worktrees]);

  const filteredWorktrees = useMemo(() => {
    if (filter === "all") return worktrees;
    return worktrees.filter((w) => w.category === filter);
  }, [worktrees, filter]);

  const handleCleanupMerged = async () => {
    setBulkBusy(true);
    try {
      const res = await gitWorktreeCleanupMerged(deleteBranches, workspace);
      const msg =
        res.removed.length > 0
          ? `Cleaned ${res.removed.length} merged worktree${res.removed.length === 1 ? "" : "s"}${res.failed.length > 0 ? ` (${res.failed.length} failed)` : ""}.`
          : "No already-merged clean worktrees to remove.";
      appendLog("Clean merged", msg, res.failed.length > 0);
      onNotify?.(msg, res.failed.length > 0);
      await refresh();
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      appendLog("Clean merged failed", msg, true);
      onNotify?.(msg, true);
    } finally {
      setBulkBusy(false);
    }
  };

  const handlePrune = async () => {
    setBulkBusy(true);
    try {
      const out = await gitWorktreePrune(workspace);
      appendLog("Prune refs", out);
      onNotify?.(out);
      await refresh();
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      appendLog("Prune failed", msg, true);
      onNotify?.(msg, true);
    } finally {
      setBulkBusy(false);
    }
  };

  const handleRemoveOne = async (wt: WorktreeInfo, force: boolean) => {
    setBusyPath(wt.path);
    setConfirmForcePath(null);
    try {
      const msg = await gitWorktreeRemove(wt.path, force, deleteBranches, workspace);
      appendLog(force ? "Force removed dirty worktree" : "Removed worktree", msg);
      onNotify?.(msg);
      await refresh();
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      appendLog("Remove failed", `${wt.path}: ${msg}`, true);
      onNotify?.(msg, true);
    } finally {
      setBusyPath(null);
    }
  };

  return (
    <div className="w-full space-y-5">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div>
          <h2 className="text-[15px] font-semibold text-[#ECEEF2]">
            Git Worktree Logger &amp; Cleanup
          </h2>
          <p className="mt-0.5 text-[12.5px] text-[#9AA2B1]">
            Track every AI-spawned worktree, safely wipe old ones already merged into main, and
            inspect or force-clean dirty worktrees.
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            disabled={loading || bulkBusy}
            onClick={() => void refresh()}
            className="inline-flex items-center gap-1.5 rounded-lg border border-[#2D313A] bg-[#191B1F] px-3 py-1.5 text-[12px] font-medium text-[#ECEEF2] transition hover:bg-[#262A32] disabled:opacity-50"
          >
            <RefreshCw className={`h-3.5 w-3.5 ${loading ? "animate-spin" : ""}`} />
            <span>Scan Worktrees</span>
          </button>
          <button
            type="button"
            disabled={bulkBusy || loading}
            onClick={() => void handlePrune()}
            className="inline-flex items-center gap-1.5 rounded-lg border border-[#2D313A] bg-[#191B1F] px-3 py-1.5 text-[12px] font-medium text-[#ECEEF2] transition hover:bg-[#262A32] disabled:opacity-50"
          >
            <span>Prune Stale Refs</span>
          </button>
          <button
            type="button"
            disabled={bulkBusy || loading || counts.mergedClean === 0}
            onClick={() => void handleCleanupMerged()}
            className="inline-flex items-center gap-1.5 rounded-lg bg-emerald-500 px-3.5 py-1.5 text-[12px] font-semibold text-slate-950 transition hover:bg-emerald-400 disabled:opacity-40"
          >
            {bulkBusy ? (
              <Loader2 className="h-3.5 w-3.5 animate-spin" />
            ) : (
              <Trash2 className="h-3.5 w-3.5" />
            )}
            <span>Clean All Merged ({counts.mergedClean})</span>
          </button>
        </div>
      </div>

      <div className="grid w-full grid-cols-2 gap-3 lg:grid-cols-4">
        <div className="rounded-xl border border-[#2D313A] bg-[#191B1F] p-3.5">
          <div className="text-[11px] font-medium uppercase tracking-wider text-[#9AA2B1]">
            Total Worktrees
          </div>
          <div className="mt-1 text-2xl font-semibold text-[#ECEEF2]">{counts.total}</div>
          <div className="mt-0.5 text-[11.5px] text-[#687080]">Including main workspace</div>
        </div>
        <div className="rounded-xl border border-emerald-500/30 bg-emerald-950/15 p-3.5">
          <div className="text-[11px] font-medium uppercase tracking-wider text-emerald-300">
            Merged &amp; Safe to Clean
          </div>
          <div className="mt-1 text-2xl font-semibold text-emerald-200">{counts.mergedClean}</div>
          <div className="mt-0.5 text-[11.5px] text-emerald-300/75">Already committed to main</div>
        </div>
        <div className="rounded-xl border border-amber-500/30 bg-amber-950/15 p-3.5">
          <div className="text-[11px] font-medium uppercase tracking-wider text-amber-300">
            Dirty Worktrees
          </div>
          <div className="mt-1 text-2xl font-semibold text-amber-200">{counts.dirty}</div>
          <div className="mt-0.5 text-[11.5px] text-amber-300/75">Uncommitted changes inside</div>
        </div>
        <div className="rounded-xl border border-violet-500/30 bg-violet-950/15 p-3.5">
          <div className="text-[11px] font-medium uppercase tracking-wider text-violet-300">
            Stale / Prunable
          </div>
          <div className="mt-1 text-2xl font-semibold text-violet-200">{counts.prunable}</div>
          <div className="mt-0.5 text-[11.5px] text-violet-300/75">Missing folder or broken ref</div>
        </div>
      </div>

      <div className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-[#2D313A] bg-[#191B1F] px-4 py-2.5">
        <div className="flex flex-wrap items-center gap-1.5">
          {(
            [
              ["all", `All (${counts.total})`],
              ["merged_clean", `Merged & Clean (${counts.mergedClean})`],
              ["dirty", `Dirty (${counts.dirty})`],
              ["clean", `Unmerged Clean (${counts.clean})`],
              ["prunable", `Prunable (${counts.prunable})`],
            ] as [WorktreeFilter, string][]
          ).map(([id, label]) => (
            <button
              key={id}
              type="button"
              onClick={() => setFilter(id)}
              className={`rounded-lg px-2.5 py-1 text-[12px] font-medium transition ${
                filter === id
                  ? "bg-indigo-500/20 text-indigo-200 ring-1 ring-indigo-400/40"
                  : "text-[#9AA2B1] hover:bg-[#262A32] hover:text-[#ECEEF2]"
              }`}
            >
              {label}
            </button>
          ))}
        </div>

        <label className="inline-flex cursor-pointer items-center gap-2 text-[12px] text-[#9AA2B1]">
          <input
            type="checkbox"
            checked={deleteBranches}
            onChange={(e) => setDeleteBranches(e.target.checked)}
            className="h-3.5 w-3.5 rounded border-[#2D313A] bg-[#141518] accent-indigo-500"
          />
          <span>Also delete local branch when removing</span>
        </label>
      </div>

      {error && (
        <div className="rounded-xl border border-rose-500/40 bg-rose-950/20 px-4 py-3 text-[12.5px] text-rose-200">
          {error}
        </div>
      )}

      <div className="grid w-full grid-cols-1 gap-3 xl:grid-cols-2">
        {filteredWorktrees.length === 0 ? (
          <div className="col-span-full rounded-xl border border-[#2D313A] bg-[#191B1F] p-8 text-center text-[13px] text-[#9AA2B1]">
            {loading ? "Scanning git worktrees..." : "No worktrees match this filter."}
          </div>
        ) : (
          filteredWorktrees.map((wt) => {
            const isBusy = busyPath === wt.path;
            const confirmingForce = confirmForcePath === wt.path;
            return (
              <div
                key={wt.path}
                className={`flex flex-col justify-between gap-3 rounded-xl border p-4 ${
                  wt.is_main
                    ? "border-indigo-500/35 bg-[#191B1F]"
                    : wt.category === "dirty"
                      ? "border-amber-500/35 bg-amber-950/10"
                      : wt.category === "merged_clean"
                        ? "border-emerald-500/30 bg-emerald-950/10"
                        : "border-[#2D313A] bg-[#191B1F]"
                }`}
              >
                <div className="space-y-2">
                  <div className="flex flex-wrap items-start justify-between gap-2">
                    <div className="min-w-0 flex-1">
                      <div className="flex flex-wrap items-center gap-2">
                        <FolderGit2 className="h-4 w-4 shrink-0 text-[#9AA2B1]" />
                        <span className="truncate font-mono text-[12.5px] font-semibold text-[#ECEEF2]">
                          {wt.path}
                        </span>
                      </div>
                      <div className="mt-1 flex flex-wrap items-center gap-2 text-[11.5px] text-[#9AA2B1]">
                        <span className="inline-flex items-center gap-1 rounded bg-[#262A32] px-1.5 py-0.5 font-mono text-[11px] text-[#D0D5DF]">
                          <GitBranch className="h-3 w-3" />
                          {wt.branch ?? (wt.is_detached ? "detached HEAD" : "unknown")}
                        </span>
                        {wt.head_sha && (
                          <span className="font-mono text-[11px] text-[#687080]">
                            {wt.head_sha.slice(0, 7)}
                          </span>
                        )}
                        {wt.last_commit_age && (
                          <span className="text-[#687080]">· {wt.last_commit_age}</span>
                        )}
                      </div>
                    </div>

                    {wt.is_main ? (
                      <span className="inline-flex items-center gap-1 rounded-full bg-indigo-500/20 px-2.5 py-0.5 text-[11px] font-medium text-indigo-200">
                        <Shield className="h-3 w-3" />
                        Main Workspace
                      </span>
                    ) : wt.category === "merged_clean" ? (
                      <span className="inline-flex items-center gap-1 rounded-full bg-emerald-500/20 px-2.5 py-0.5 text-[11px] font-medium text-emerald-300">
                        <CheckCircle2 className="h-3 w-3" />
                        Merged &amp; Clean
                      </span>
                    ) : wt.category === "dirty" ? (
                      <span className="inline-flex items-center gap-1 rounded-full bg-amber-500/20 px-2.5 py-0.5 text-[11px] font-medium text-amber-300">
                        <AlertTriangle className="h-3 w-3" />
                        Dirty ({wt.dirty_count} file{wt.dirty_count === 1 ? "" : "s"})
                      </span>
                    ) : wt.category === "prunable" ? (
                      <span className="rounded-full bg-violet-500/20 px-2.5 py-0.5 text-[11px] font-medium text-violet-300">
                        Prunable
                      </span>
                    ) : (
                      <span className="rounded-full bg-[#262A32] px-2.5 py-0.5 text-[11px] font-medium text-[#9AA2B1]">
                        Unmerged Clean
                      </span>
                    )}
                  </div>

                  {wt.last_commit_subject && (
                    <p className="truncate text-[12px] text-[#9AA2B1]">
                      Last commit: <span className="text-[#D0D5DF]">{wt.last_commit_subject}</span>
                    </p>
                  )}

                  {wt.is_dirty && wt.dirty_files.length > 0 && (
                    <div className="rounded-lg border border-amber-500/25 bg-[#121318] p-2.5 font-mono text-[11px] text-amber-200/90">
                      <div className="mb-1 text-[10.5px] font-sans font-medium text-amber-300">
                        Uncommitted files ({wt.dirty_count}):
                      </div>
                      <div className="max-h-24 space-y-0.5 overflow-y-auto">
                        {wt.dirty_files.map((f) => (
                          <div key={f} className="truncate">
                            {f}
                          </div>
                        ))}
                        {wt.dirty_count > wt.dirty_files.length && (
                          <div className="text-amber-300/70">
                            + {wt.dirty_count - wt.dirty_files.length} more...
                          </div>
                        )}
                      </div>
                    </div>
                  )}
                </div>

                {!wt.is_main && (
                  <div className="flex flex-wrap items-center justify-end gap-2 border-t border-[#2D313A]/70 pt-3">
                    {wt.is_dirty ? (
                      confirmingForce ? (
                        <>
                          <span className="mr-auto text-[11.5px] text-rose-300">
                            Discard {wt.dirty_count} uncommitted file
                            {wt.dirty_count === 1 ? "" : "s"} and delete worktree?
                          </span>
                          <button
                            type="button"
                            onClick={() => setConfirmForcePath(null)}
                            className="rounded-lg border border-[#2D313A] bg-[#141518] px-2.5 py-1 text-[11.5px] text-[#ECEEF2] hover:bg-[#262A32]"
                          >
                            Cancel
                          </button>
                          <button
                            type="button"
                            disabled={isBusy}
                            onClick={() => void handleRemoveOne(wt, true)}
                            className="inline-flex items-center gap-1 rounded-lg bg-rose-500 px-3 py-1 text-[11.5px] font-semibold text-white hover:bg-rose-400 disabled:opacity-50"
                          >
                            {isBusy ? (
                              <Loader2 className="h-3 w-3 animate-spin" />
                            ) : (
                              <Trash2 className="h-3 w-3" />
                            )}
                            <span>Confirm Force Clean</span>
                          </button>
                        </>
                      ) : (
                        <button
                          type="button"
                          disabled={isBusy}
                          onClick={() => setConfirmForcePath(wt.path)}
                          className="inline-flex items-center gap-1.5 rounded-lg border border-amber-500/40 bg-amber-500/15 px-3 py-1.5 text-[12px] font-medium text-amber-200 transition hover:bg-amber-500/25 disabled:opacity-50"
                        >
                          <Trash2 className="h-3.5 w-3.5" />
                          <span>Force Clean Dirty Worktree</span>
                        </button>
                      )
                    ) : (
                      <button
                        type="button"
                        disabled={isBusy}
                        onClick={() => void handleRemoveOne(wt, wt.category === "prunable")}
                        className="inline-flex items-center gap-1.5 rounded-lg border border-[#2D313A] bg-[#141518] px-3 py-1.5 text-[12px] font-medium text-[#ECEEF2] transition hover:border-emerald-500/40 hover:bg-emerald-500/15 hover:text-emerald-200 disabled:opacity-50"
                      >
                        {isBusy ? (
                          <Loader2 className="h-3.5 w-3.5 animate-spin" />
                        ) : (
                          <Check className="h-3.5 w-3.5" />
                        )}
                        <span>Remove Worktree</span>
                      </button>
                    )}
                  </div>
                )}
              </div>
            );
          })
        )}
      </div>

      <div className="rounded-xl border border-[#2D313A] bg-[#191B1F]">
        <div className="flex items-center justify-between border-b border-[#2D313A] px-4 py-2.5">
          <div className="flex items-center gap-2 text-[12.5px] font-semibold text-[#ECEEF2]">
            <History className="h-4 w-4 text-[#9AA2B1]" />
            <span>Cleanup Activity Log</span>
          </div>
          {logs.length > 0 && (
            <button
              type="button"
              onClick={() => {
                setLogs([]);
                saveWorktreeLogs([]);
              }}
              className="text-[11.5px] text-[#9AA2B1] hover:text-[#ECEEF2]"
            >
              Clear Log
            </button>
          )}
        </div>
        <div className="max-h-48 divide-y divide-[#2D313A]/60 overflow-y-auto">
          {logs.length === 0 ? (
            <div className="px-4 py-4 text-[12px] text-[#687080]">
              No worktree cleanups logged yet. Actions you run here are recorded automatically.
            </div>
          ) : (
            logs.map((entry) => (
              <div
                key={entry.id}
                className="flex flex-wrap items-baseline justify-between gap-2 px-4 py-2 text-[12px]"
              >
                <div className="min-w-0 flex-1">
                  <span
                    className={`font-medium ${entry.isError ? "text-rose-300" : "text-[#ECEEF2]"}`}
                  >
                    {entry.action}
                  </span>
                  <span className="ml-2 text-[#9AA2B1]">{entry.detail}</span>
                </div>
                <span className="shrink-0 font-mono text-[11px] text-[#687080]">
                  {entry.timestamp}
                </span>
              </div>
            ))
          )}
        </div>
      </div>
    </div>
  );
}
