import { useCallback, useEffect, useRef, useState } from "react";
import {
  AlertTriangle,
  Check,
  ChevronDown,
  ChevronRight,
  FileCode2,
  RefreshCw,
  Undo2,
} from "lucide-react";
import { gitAcceptFile, gitRevertFile, gitWorkspaceDiffs } from "../lib/tauri";
import type { WorkspaceDiffFile } from "../lib/types";

interface DiffDrawerPanelProps {
  workspacePath: string | null;
  refreshSignal: number;
  onNotify: (message: string, isError?: boolean) => void;
  onCountChange?: (count: number) => void;
}

function statusPill(status: string, untracked: boolean): { code: string; className: string } {
  if (untracked || status === "untracked") {
    return { code: "?", className: "border-sky-500/35 bg-sky-500/15 text-sky-300" };
  }
  switch (status) {
    case "added":
      return { code: "A", className: "border-emerald-500/35 bg-emerald-500/15 text-emerald-300" };
    case "deleted":
      return { code: "D", className: "border-rose-500/35 bg-rose-500/15 text-rose-300" };
    case "renamed":
      return { code: "R", className: "border-indigo-500/35 bg-indigo-500/15 text-indigo-300" };
    case "conflicted":
      return { code: "U", className: "border-amber-500/35 bg-amber-500/15 text-amber-300" };
    default:
      return { code: "M", className: "border-amber-500/35 bg-amber-500/15 text-amber-200" };
  }
}

export function DiffDrawerPanel({
  workspacePath,
  refreshSignal,
  onNotify,
  onCountChange,
}: DiffDrawerPanelProps) {
  const [files, setFiles] = useState<WorkspaceDiffFile[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [expandedPath, setExpandedPath] = useState<string | null>(null);
  const [busyPath, setBusyPath] = useState<string | null>(null);
  const [confirmRevertPath, setConfirmRevertPath] = useState<string | null>(null);
  const [staleMetadata, setStaleMetadata] = useState(false);
  const prevWorkspaceRef = useRef<{ value: string | null }>({ value: workspacePath });
  const [hasLoaded, setHasLoaded] = useState(false);

  const loadSeqRef = useRef(0);
  const workspaceRef = useRef(workspacePath);
  workspaceRef.current = workspacePath;
  const loadedForRef = useRef<string | null>(null);
  const [prevWorkspacePath, setPrevWorkspacePath] = useState(workspacePath);
  if (workspacePath !== prevWorkspacePath) {
    setPrevWorkspacePath(workspacePath);
    setFiles([]);
    setConfirmRevertPath(null);
    setExpandedPath(null);
    setError(null);
    setHasLoaded(false);
    loadedForRef.current = null;
  }

  const onCountChangeRef = useRef(onCountChange);
  onCountChangeRef.current = onCountChange;
  useEffect(() => {
    return () => {
      loadSeqRef.current++;
      onCountChangeRef.current?.(0);
    };
  }, []);

  const loadDiffs = useCallback(async () => {
    const seq = ++loadSeqRef.current;
    const requestedWorkspace = workspacePath;
    setLoading(true);
    try {
      const next = await gitWorkspaceDiffs(requestedWorkspace);
      if (seq !== loadSeqRef.current || workspaceRef.current !== requestedWorkspace) return;
      loadedForRef.current = requestedWorkspace;
      setFiles(next);
      setStaleMetadata(false);
      setError(null);
      onCountChange?.(next.length);
      setExpandedPath((prev) =>
        prev && next.some((f) => f.path === prev) ? prev : (next[0]?.path ?? null),
      );
    } catch (err) {
      if (seq !== loadSeqRef.current || workspaceRef.current !== requestedWorkspace) return;
      const msg = err instanceof Error ? err.message : String(err);
      setError(msg);
      setConfirmRevertPath(null);
      if (loadedForRef.current !== requestedWorkspace) {
        setFiles([]);
        onCountChange?.(0);
      }
    } finally {
      if (seq === loadSeqRef.current) {
        setLoading(false);
        setHasLoaded(true);
      }
    }
  }, [workspacePath, onCountChange]);

  const firstSignal = useRef(true);
  useEffect(() => {
    if (firstSignal.current) {
      firstSignal.current = false;
      void loadDiffs();
      return;
    }
    const timer = setTimeout(() => void loadDiffs(), 250);
    return () => clearTimeout(timer);
  }, [loadDiffs, refreshSignal]);

  useEffect(() => {
    if (prevWorkspaceRef.current.value === workspacePath) return;
    prevWorkspaceRef.current.value = workspacePath;
    loadSeqRef.current++;
    setBusyPath(null);
    setConfirmRevertPath(null);
    setStaleMetadata(false);
    setError(null);
  }, [workspacePath]);

  const handleAccept = async (file: WorkspaceDiffFile) => {
    if (busyPath || staleMetadata) return;
    setBusyPath(file.path);
    try {
      const msg = await gitAcceptFile(file.path, workspacePath);
      setStaleMetadata(true);
      onNotify(msg, false);
      await loadDiffs();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setBusyPath(null);
    }
  };

  const handleRevert = async (file: WorkspaceDiffFile) => {
    if (busyPath || staleMetadata) return;
    setBusyPath(file.path);
    setConfirmRevertPath(null);
    try {
      const msg = await gitRevertFile(file.path, file.untracked, workspacePath);
      setStaleMetadata(true);
      onNotify(msg, false);
      await loadDiffs();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setBusyPath(null);
    }
  };

  return (
    <div className="flex min-h-0 min-w-0 flex-1 flex-col">
      <div className="flex items-center justify-between gap-2 border-b border-white/[0.06] px-3.5 py-2 text-[11px] text-slate-400">
        <span className="min-w-0 truncate font-mono" title={workspacePath ?? "No workspace"}>
          {workspacePath || "No workspace configured"}
        </span>
        <button
          type="button"
          disabled={loading}
          onClick={() => void loadDiffs()}
          title="Refresh git workspace diffs"
          className="inline-flex shrink-0 items-center gap-1 rounded-md border border-white/[0.08] bg-[#141720] px-2 py-1 text-[11px] text-slate-300 transition hover:bg-[#1b1f2b] hover:text-white disabled:opacity-50"
        >
          <RefreshCw className={`h-3 w-3 ${loading ? "animate-spin" : ""}`} />
          <span>Refresh</span>
        </button>
      </div>

      <div className="min-w-0 flex-1 space-y-2.5 overflow-y-auto overflow-x-hidden p-3 text-xs">
        {error && (
          <div role="alert" className="rounded-lg border border-rose-500/35 bg-rose-500/10 p-3 text-rose-200">
            <div className="flex items-start gap-2">
              <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-rose-300" />
              <div className="min-w-0 flex-1">
                <div className="break-words text-[11.5px]">{error}</div>
                {files.length > 0 && (
                  <div className="mt-1 text-[11px] text-slate-400">
                    Showing last loaded files.
                  </div>
                )}
                <button
                  type="button"
                  disabled={loading}
                  onClick={() => void loadDiffs()}
                  className="mt-2 inline-flex items-center gap-1 rounded-md border border-white/[0.08] bg-[#141720] px-2 py-1 text-[11px] text-slate-200 transition hover:bg-[#1b1f2b] disabled:opacity-50"
                >
                  <RefreshCw className={`h-3 w-3 ${loading ? "animate-spin" : ""}`} />
                  Retry
                </button>
              </div>
            </div>
          </div>
        )}

        {loading && files.length === 0 && !error && (
          <div className="studio-card p-5 text-center text-slate-400">Loading git diffs…</div>
        )}

        {!loading && hasLoaded && !error && files.length === 0 && (
          <div className="studio-card p-5 text-center text-slate-400">
            Working tree is clean. Modified files appear here with per-file Accept and Revert
            actions.
          </div>
        )}

        {files.map((file) => {
          const isOpen = expandedPath === file.path;
          const isBusy = busyPath === file.path;
          const pill = statusPill(file.status, file.untracked);

          return (
            <div
              key={file.path}
              className="min-w-0 overflow-hidden rounded-xl border border-white/[0.08] bg-[#0d0f15]"
            >
              <div className="flex min-w-0 items-center justify-between gap-1.5 px-2.5 py-2">
                <button
                  type="button"
                  aria-expanded={isOpen}
                  onClick={() => setExpandedPath(isOpen ? null : file.path)}
                  className="flex min-w-0 flex-1 items-center gap-1.5 text-left"
                >
                  {isOpen ? (
                    <ChevronDown className="h-3.5 w-3.5 shrink-0 text-slate-400" />
                  ) : (
                    <ChevronRight className="h-3.5 w-3.5 shrink-0 text-slate-400" />
                  )}
                  <span
                    className={`inline-flex h-4 w-4 shrink-0 items-center justify-center rounded border font-mono text-[10px] font-semibold ${pill.className}`}
                  >
                    {pill.code}
                  </span>
                  <FileCode2 className="h-3.5 w-3.5 shrink-0 text-indigo-400" />
                  <span className="min-w-0 truncate font-mono text-[11.5px] text-slate-200" title={file.path}>
                    {file.path}
                  </span>
                </button>

                <div className="flex shrink-0 items-center gap-1 font-mono text-[10.5px]">
                  {file.staged && (
                    <span className="rounded bg-emerald-500/15 px-1.5 py-0.5 text-emerald-300">
                      staged
                    </span>
                  )}
                  {file.additions > 0 && (
                    <span className="text-emerald-300">+{file.additions}</span>
                  )}
                  {file.deletions > 0 && <span className="text-rose-300">-{file.deletions}</span>}
                </div>
              </div>

              <div className="flex flex-wrap items-center justify-end gap-1.5 border-t border-white/[0.05] bg-[#101218] px-2.5 py-1.5">
                {confirmRevertPath === file.path ? (
                  <>
                    <span className="text-[11px] text-rose-200">Discard changes?</span>
                    <button
                      type="button"
                      disabled={isBusy || staleMetadata}
                      onClick={() => void handleRevert(file)}
                      className="inline-flex items-center gap-1 rounded-md border border-rose-500/40 bg-rose-500/20 px-2 py-1 text-[11px] font-medium text-rose-200 transition hover:bg-rose-500/25 disabled:opacity-45"
                    >
                      Confirm Revert
                    </button>
                    <button
                      type="button"
                      disabled={isBusy}
                      onClick={() => setConfirmRevertPath(null)}
                      className="rounded-md border border-white/[0.08] bg-[#141720] px-2 py-1 text-[11px] text-slate-300 transition hover:text-white disabled:opacity-45"
                    >
                      Cancel
                    </button>
                  </>
                ) : (
                  <>
                    <button
                      type="button"
                      disabled={isBusy || busyPath !== null || staleMetadata}
                      onClick={() => void handleAccept(file)}
                      title={
                        staleMetadata
                          ? "Refresh required after last git change"
                          : file.staged
                            ? "Re-stage this file in git"
                            : "Stage this file in git"
                      }
                      className="inline-flex items-center gap-1 rounded-md border border-emerald-500/35 bg-emerald-500/15 px-2 py-1 text-[11px] font-medium text-emerald-200 transition hover:bg-emerald-500/25 disabled:opacity-45"
                    >
                      <Check className="h-3 w-3 shrink-0" />
                      <span>{isBusy ? "Working…" : file.staged ? "Accept" : "Accept"}</span>
                    </button>
                    <button
                      type="button"
                      disabled={isBusy || busyPath !== null || staleMetadata}
                      onClick={() => setConfirmRevertPath(file.path)}
                      title={
                        file.untracked
                          ? "Remove this untracked file"
                          : "Discard changes and restore file from HEAD"
                      }
                      className="inline-flex items-center gap-1 rounded-md border border-rose-500/35 bg-rose-500/15 px-2 py-1 text-[11px] font-medium text-rose-200 transition hover:bg-rose-500/25 disabled:opacity-45"
                    >
                      <Undo2 className="h-3 w-3 shrink-0" />
                      <span>Revert</span>
                    </button>
                  </>
                )}
              </div>

              {isOpen && (
                <pre className="max-h-64 overflow-auto border-t border-white/[0.06] bg-[#090a0f] p-2.5 font-mono text-[11px] leading-relaxed">
                  {file.unified_diff ? (
                    file.unified_diff.split("\n").map((line, i) => {
                      const cls =
                        line.startsWith("+") && !line.startsWith("+++")
                          ? "block bg-emerald-500/10 px-1.5 text-emerald-300"
                          : line.startsWith("-") && !line.startsWith("---")
                            ? "block bg-rose-500/10 px-1.5 text-rose-300"
                            : line.startsWith("@@")
                              ? "block px-1.5 text-sky-400"
                              : "block px-1.5 text-slate-400";
                      return (
                        <span key={i} className={cls}>
                          {line || " "}
                        </span>
                      );
                    })
                  ) : (
                    <span className="text-slate-500">(no textual diff preview)</span>
                  )}
                </pre>
              )}
            </div>
          );
        })}
      </div>
    </div>
  );
}
