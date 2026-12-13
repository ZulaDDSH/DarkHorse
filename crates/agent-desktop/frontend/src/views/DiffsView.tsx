import { useCallback, useEffect, useRef, useState } from "react";
import { AlertTriangle, Check, FileCode2, GitBranch, RefreshCw, ShieldCheck, Undo2 } from "lucide-react";
import { gitAcceptFile, gitRevertFile, gitWorkspaceDiffs } from "../lib/tauri";
import type { DiffEntry, SessionView, WorkspaceDiffFile } from "../lib/types";

interface DiffsViewProps {
  diffs: DiffEntry[];
  planMarkdown: string;
  activeSession: SessionView | null;
  workspacePath?: string | null;
  onNotify?: (message: string, isError?: boolean) => void;
}

function diffLineClass(line: string): string {
  if (line.startsWith("+++") || line.startsWith("---")) return "block px-2 text-[#9AA2B1]";
  if (line.startsWith("+")) return "block bg-emerald-500/10 px-2 text-emerald-300";
  if (line.startsWith("-")) return "block bg-rose-500/10 px-2 text-rose-300";
  if (line.startsWith("@@")) return "block px-2 text-sky-300";
  return "block px-2 text-[#9AA2B1]";
}

function UnifiedDiff({ diff, mode }: { diff: string; mode: "unified" | "split" }) {
  if (!diff.trim()) {
    return (
      <div className="bg-[#141518] p-4 font-mono text-[12.5px] text-[#687080]">
        (no textual diff preview)
      </div>
    );
  }
  if (mode === "unified") {
    return (
      <pre className="overflow-x-auto bg-[#141518] p-3 font-mono text-[12.5px] leading-relaxed">
        {diff.split("\n").map((line, i) => (
          <span key={i} className={diffLineClass(line)}>
            {line || " "}
          </span>
        ))}
      </pre>
    );
  }
  return (
    <div className="grid grid-cols-1 divide-y divide-[#2D313A] bg-[#141518] font-mono text-[12.5px] leading-relaxed sm:grid-cols-2 sm:divide-x sm:divide-y-0">
      <pre className="overflow-x-auto p-3">
        {diff
          .split("\n")
          .filter((l) => !l.startsWith("+"))
          .map((line, i) => (
            <span key={i} className={line.startsWith("-") && !line.startsWith("---") ? "block bg-rose-500/10 px-2 text-rose-300" : "block px-2 text-[#9AA2B1]"}>
              {line || " "}
            </span>
          ))}
      </pre>
      <pre className="overflow-x-auto p-3">
        {diff
          .split("\n")
          .filter((l) => !l.startsWith("-"))
          .map((line, i) => (
            <span key={i} className={line.startsWith("+") && !line.startsWith("+++") ? "block bg-emerald-500/10 px-2 text-emerald-300" : "block px-2 text-[#ECEEF2]"}>
              {line || " "}
            </span>
          ))}
      </pre>
    </div>
  );
}

export function DiffsView({ diffs, planMarkdown, activeSession, workspacePath, onNotify }: DiffsViewProps) {
  const [mode, setMode] = useState<"unified" | "split">("unified");
  const [selectedSnapshotId, setSelectedSnapshotId] = useState<string | null>(null);
  const [liveFiles, setLiveFiles] = useState<WorkspaceDiffFile[]>([]);
  const [selectedLivePath, setSelectedLivePath] = useState<string | null>(null);
  const [loadingLive, setLoadingLive] = useState(false);
  const [liveError, setLiveError] = useState<string | null>(null);
  const [busyPath, setBusyPath] = useState<string | null>(null);
  const [confirmRevertPath, setConfirmRevertPath] = useState<string | null>(null);
  const [staleMetadata, setStaleMetadata] = useState(false);
  const [notice, setNotice] = useState<{ message: string; isError: boolean } | null>(null);
  const [prevEffectiveWorkspace, setPrevEffectiveWorkspace] = useState<string | null>(workspacePath ?? null);

  const effectiveWorkspace = workspacePath ?? null;
  if (effectiveWorkspace !== prevEffectiveWorkspace) {
    setPrevEffectiveWorkspace(effectiveWorkspace);
    setLiveFiles([]);
    setConfirmRevertPath(null);
    setSelectedLivePath(null);
  }
  const session = activeSession?.session ?? null;
  const branchLabel = session?.worktrees[0]?.branch ?? "workspace/main";

  const gateState =
    session?.status === "completed"
      ? "pass"
      : session?.status === "verifying"
        ? "running"
        : session?.status === "failed"
          ? "fail"
          : "pending";

  const gateBadge =
    gateState === "pass"
      ? "border-emerald-500/35 bg-emerald-500/15 text-emerald-300"
      : gateState === "running"
        ? "border-amber-500/35 bg-amber-500/15 text-amber-300"
        : gateState === "fail"
          ? "border-rose-500/35 bg-rose-500/15 text-rose-300"
          : "border-[#2D313A] bg-[#191B1F] text-[#9AA2B1]";

  const notify = useCallback(
    (message: string, isError = false) => {
      setNotice({ message, isError });
      onNotify?.(message, isError);
    },
    [onNotify],
  );

  const loadSeqRef = useRef(0);
  const loadedWorkspaceRef = useRef<string | null>(null);
  const workspaceRef = useRef(effectiveWorkspace);
  workspaceRef.current = effectiveWorkspace;
  useEffect(() => {
    if (effectiveWorkspace === loadedWorkspaceRef.current) return;
    loadSeqRef.current++;
    setBusyPath(null);
    setConfirmRevertPath(null);
    setStaleMetadata(false);
    setLiveError(null);
  }, [effectiveWorkspace]);
  const loadLiveDiffs = useCallback(async () => {
    const seq = ++loadSeqRef.current;
    const requestedWorkspace = effectiveWorkspace;
    setLoadingLive(true);
    try {
      const next = await gitWorkspaceDiffs(requestedWorkspace);
      if (seq !== loadSeqRef.current || workspaceRef.current !== requestedWorkspace) return;
      loadedWorkspaceRef.current = requestedWorkspace;
      setLiveFiles(next);
      setStaleMetadata(false);
      setLiveError(null);
      setSelectedLivePath((prev) =>
        prev && next.some((f) => f.path === prev) ? prev : null,
      );
    } catch (err) {
      if (seq !== loadSeqRef.current || workspaceRef.current !== requestedWorkspace) return;
      if (loadedWorkspaceRef.current !== requestedWorkspace) setLiveFiles([]);
      setLiveError(err instanceof Error ? err.message : String(err));
      setConfirmRevertPath(null);
    } finally {
      if (seq === loadSeqRef.current) setLoadingLive(false);
    }
  }, [effectiveWorkspace]);

  useEffect(() => {
    void loadLiveDiffs();
  }, [loadLiveDiffs]);

  useEffect(() => {
    if (selectedSnapshotId && !diffs.some((d) => d.id === selectedSnapshotId)) {
      setSelectedSnapshotId(null);
    }
  }, [diffs, selectedSnapshotId]);

  const activeLiveFile = liveFiles.find((f) => f.path === selectedLivePath) ?? liveFiles[0] ?? null;
  const activeSnapshotDiff =
    diffs.find((d) => d.id === selectedSnapshotId) ?? (activeLiveFile ? null : (diffs[0] ?? null));
  const showingLive = activeLiveFile !== null && (selectedLivePath !== null || activeSnapshotDiff === null || !selectedSnapshotId);
  const displayPath = showingLive ? activeLiveFile?.path : activeSnapshotDiff?.path;
  const displayStatus = showingLive ? activeLiveFile?.status : activeSnapshotDiff?.status;
  const displayDiff = showingLive ? (activeLiveFile?.unified_diff ?? "") : (activeSnapshotDiff?.unified_diff ?? "");

  const handleAccept = async (file: WorkspaceDiffFile) => {
    if (busyPath || staleMetadata) return;
    setBusyPath(file.path);
    try {
      const msg = await gitAcceptFile(file.path, effectiveWorkspace);
      setStaleMetadata(true);
      notify(msg, false);
      await loadLiveDiffs();
    } catch (err) {
      notify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setBusyPath(null);
    }
  };

  const handleRevert = async (file: WorkspaceDiffFile) => {
    if (busyPath || staleMetadata) return;
    setBusyPath(file.path);
    setConfirmRevertPath(null);
    try {
      const msg = await gitRevertFile(file.path, file.untracked, effectiveWorkspace);
      setStaleMetadata(true);
      notify(msg, false);
      await loadLiveDiffs();
    } catch (err) {
      notify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setBusyPath(null);
    }
  };

  const liveActionButtons = (file: WorkspaceDiffFile) => {
    const isBusy = busyPath === file.path;
    if (confirmRevertPath === file.path) {
      return (
        <span className="inline-flex shrink-0 flex-wrap items-center gap-1.5">
          <span className="text-[11px] text-rose-200">Discard changes?</span>
          <button
            type="button"
            disabled={isBusy || staleMetadata}
            onClick={() => void handleRevert(file)}
            className="inline-flex items-center gap-1 rounded-md border border-rose-500/40 bg-rose-500/20 px-2 py-1 text-[11px] font-medium text-rose-200 transition hover:bg-rose-500/30 disabled:opacity-45"
          >
            Confirm Revert
          </button>
          <button
            type="button"
            disabled={isBusy}
            onClick={() => setConfirmRevertPath(null)}
            className="rounded-md border border-[#2D313A] bg-[#141518] px-2 py-1 text-[11px] text-[#9AA2B1] transition hover:text-[#ECEEF2] disabled:opacity-45"
          >
            Cancel
          </button>
        </span>
      );
    }
    return (
      <span className="inline-flex shrink-0 items-center gap-1.5">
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
          <Check className="h-3 w-3" />
          <span>{isBusy ? "Working…" : "Accept"}</span>
        </button>
        <button
          type="button"
          disabled={isBusy || busyPath !== null || staleMetadata}
          onClick={() => setConfirmRevertPath(file.path)}
          title={file.untracked ? "Remove this untracked file" : "Discard changes and restore file from HEAD"}
          className="inline-flex items-center gap-1 rounded-md border border-rose-500/35 bg-rose-500/15 px-2 py-1 text-[11px] font-medium text-rose-200 transition hover:bg-rose-500/25 disabled:opacity-45"
        >
          <Undo2 className="h-3 w-3" />
          <span>Revert</span>
        </button>
      </span>
    );
  };

  return (
    <div className="flex h-full w-full flex-col">
      <div className="flex flex-wrap items-center justify-between gap-3 border-b border-[#2D313A] px-6 py-3">
        <div className="flex min-w-0 flex-wrap items-center gap-2.5">
          <span className="inline-flex max-w-[320px] items-center gap-1.5 rounded-full border border-[#2D313A] bg-[#191B1F] px-2.5 py-1 font-mono text-[12px] text-[#ECEEF2]" title={branchLabel}>
            <GitBranch className="h-3.5 w-3.5 shrink-0 text-[#9AA2B1]" />
            <span className="truncate">{branchLabel}</span>
          </span>
          <div className="flex flex-wrap items-center gap-1.5" title="Derived from the active session status">
            <ShieldCheck className="h-3.5 w-3.5 shrink-0 text-[#9AA2B1]" />
            {["fmt", "clippy", "test"].map((gate) => (
              <span key={gate} className={`shrink-0 rounded-full border px-2.5 py-0.5 font-mono text-[12px] ${gateBadge}`}>
                {gate}: {gateState}
              </span>
            ))}
          </div>
        </div>

        <div className="flex shrink-0 flex-wrap items-center gap-2">
          <button
            type="button"
            disabled={loadingLive}
            onClick={() => void loadLiveDiffs()}
            title="Refresh git workspace diffs"
            className="inline-flex items-center gap-1.5 rounded-lg border border-[#2D313A] bg-[#191B1F] px-2.5 py-1.5 text-[13px] text-[#ECEEF2] transition hover:bg-[#262A32] disabled:opacity-50"
          >
            <RefreshCw className={`h-3.5 w-3.5 ${loadingLive ? "animate-spin" : ""}`} />
            <span>{loadingLive ? "Refreshing…" : "Refresh"}</span>
          </button>
          <div className="flex items-center gap-1 rounded-lg border border-[#2D313A] bg-[#191B1F] p-0.5 text-[13px]">
            <button
              type="button"
              aria-pressed={mode === "unified"}
              onClick={() => setMode("unified")}
              className={`rounded-md px-2.5 py-1 font-medium transition ${mode === "unified" ? "bg-[#262A32] text-[#ECEEF2]" : "text-[#9AA2B1] hover:text-[#ECEEF2]"}`}
            >
              Unified
            </button>
            <button
              type="button"
              aria-pressed={mode === "split"}
              onClick={() => setMode("split")}
              className={`rounded-md px-2.5 py-1 font-medium transition ${mode === "split" ? "bg-[#262A32] text-[#ECEEF2]" : "text-[#9AA2B1] hover:text-[#ECEEF2]"}`}
            >
              Side-by-Side
            </button>
          </div>
        </div>
      </div>

      <div className="grid flex-1 grid-cols-1 overflow-hidden lg:grid-cols-[280px_minmax(0,1fr)]">
        <div className="min-h-0 overflow-y-auto border-r border-[#2D313A] bg-[#191B1F] p-3">
          <div className="mb-2 text-[12px] font-medium text-[#687080]">
            Workspace Files ({liveFiles.length})
          </div>
          {loadingLive && liveFiles.length === 0 ? (
            <div className="text-[13px] text-[#687080]">Loading git diffs…</div>
          ) : liveError && liveFiles.length === 0 ? (
            <div className="space-y-2">
              <div role="alert" className="rounded-lg border border-rose-500/35 bg-rose-500/10 p-3 text-[12px] leading-relaxed text-rose-200">
                <span className="flex items-start gap-2">
                  <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-rose-300" />
                  <span className="min-w-0 break-words">{liveError}</span>
                </span>
              </div>
              <button
                type="button"
                disabled={loadingLive}
                onClick={() => void loadLiveDiffs()}
                className="inline-flex items-center gap-1.5 rounded-md border border-[#2D313A] bg-[#141518] px-2.5 py-1.5 text-[12px] text-[#ECEEF2] transition hover:bg-[#262A32] disabled:opacity-50"
              >
                <RefreshCw className={`h-3.5 w-3.5 ${loadingLive ? "animate-spin" : ""}`} />
                Retry
              </button>
            </div>
          ) : liveFiles.length === 0 ? (
            <div className="text-[13px] leading-relaxed text-[#687080]">
              Working tree is clean. Modified files appear here after Refresh.
            </div>
          ) : (
            <div className="space-y-1.5">
              {liveFiles.map((file) => {
                const isActive = showingLive && (activeLiveFile?.path === file.path);
                return (
                  <div key={file.path} className={`rounded-lg border p-2 ${isActive ? "border-[#4B5565] bg-[#262A32]" : "border-transparent hover:bg-[#202329]"}`}>
                    <button
                      type="button"
                      onClick={() => {
                        setSelectedLivePath(file.path);
                        setSelectedSnapshotId(null);
                      }}
                      aria-pressed={isActive}
                      className="flex w-full min-w-0 items-center justify-between gap-2 text-left"
                    >
                      <span className="flex min-w-0 items-center gap-1.5">
                        <FileCode2 className="h-3.5 w-3.5 shrink-0 text-[#9AA2B1]" />
                        <span className="truncate font-mono text-[12px] text-[#ECEEF2]" title={file.path}>{file.path}</span>
                      </span>
                      <span className="shrink-0 font-mono text-[10px] uppercase text-[#687080]">{file.status}{file.staged ? " · staged" : ""}</span>
                    </button>
                    <div className="mt-1.5 flex flex-wrap items-center justify-between gap-1.5 pl-5">
                      <span className="shrink-0 font-mono text-[10.5px]">
                        {file.additions > 0 && <span className="text-emerald-300">+{file.additions} </span>}
                        {file.deletions > 0 && <span className="text-rose-300">-{file.deletions}</span>}
                      </span>
                      {liveActionButtons(file)}
                    </div>
                  </div>
                );
              })}
            </div>
          )}

          {diffs.length > 0 && (
            <>
              <div className="mt-4 mb-2 text-[12px] font-medium text-[#687080]">
                Tool-output Diffs ({diffs.length})
              </div>
              <div className="space-y-1">
                {diffs.map((d) => {
                  const isActive = !showingLive && activeSnapshotDiff?.id === d.id;
                  return (
                    <button
                      key={d.id}
                      type="button"
                      onClick={() => {
                        setSelectedSnapshotId(d.id);
                        setSelectedLivePath(null);
                      }}
                      aria-pressed={isActive}
                      className={`flex w-full min-w-0 items-center justify-between gap-2 rounded-lg px-2.5 py-2 text-left font-mono text-[12px] transition ${isActive ? "bg-[#262A32] text-[#ECEEF2]" : "text-[#9AA2B1] hover:bg-[#202329] hover:text-[#ECEEF2]"}`}
                    >
                      <span className="flex min-w-0 items-center gap-1.5">
                        <FileCode2 className="h-3.5 w-3.5 shrink-0 text-[#9AA2B1]" />
                        <span className="truncate" title={d.path}>{d.path}</span>
                      </span>
                      <span className="shrink-0 text-[10px] uppercase text-[#687080]">{d.status}</span>
                    </button>
                  );
                })}
              </div>
              <p className="mt-1.5 text-[11px] leading-relaxed text-[#687080]">
                Tool-output diffs are captured previews and have no git Accept/Revert actions.
              </p>
            </>
          )}
        </div>

        <div className="min-w-0 space-y-4 overflow-y-auto p-5">
          {notice && (
            <div role={notice.isError ? "alert" : "status"} className={`flex items-start gap-2 rounded-lg border p-3 text-[13px] ${notice.isError ? "border-rose-500/35 bg-rose-500/10 text-rose-200" : "border-emerald-500/35 bg-emerald-500/10 text-emerald-200"}`}>
              {notice.isError && <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />}
              <span className="min-w-0 flex-1 break-words">{notice.message}</span>
              <button type="button" onClick={() => setNotice(null)} aria-label="Dismiss message" className="shrink-0 rounded px-1 text-[#9AA2B1] transition hover:text-[#ECEEF2]">✕</button>
            </div>
          )}
          {liveError && liveFiles.length > 0 && (
            <div role="alert" className="rounded-lg border border-rose-500/35 bg-rose-500/10 p-3 text-[13px] text-rose-200">
              Refresh failed, showing last loaded files: {liveError}
            </div>
          )}
          {!displayPath ? (
            <div className="studio-card space-y-3 p-8 text-center">
              <p className="text-[13px] text-[#687080]">
                {liveError ? "Live git diffs could not be loaded. Retry the refresh or check a tool-output diff on the left." : "No file diffs captured yet. Refresh to load live workspace diffs."}
              </p>
              <button
                type="button"
                disabled={loadingLive}
                onClick={() => void loadLiveDiffs()}
                className="inline-flex items-center gap-1.5 rounded-lg border border-[#2D313A] bg-[#191B1F] px-3 py-1.5 text-[13px] text-[#ECEEF2] transition hover:bg-[#262A32] disabled:opacity-50"
              >
                <RefreshCw className={`h-3.5 w-3.5 ${loadingLive ? "animate-spin" : ""}`} />
                Refresh diffs
              </button>
            </div>
          ) : (
            <div className="studio-card min-w-0 overflow-hidden">
              <div className="flex flex-wrap items-center justify-between gap-2 border-b border-[#2D313A] bg-[#191B1F] px-4 py-2">
                <span className="min-w-0 truncate font-mono text-[12px] text-[#ECEEF2]" title={displayPath}>{displayPath}</span>
                <span className="inline-flex shrink-0 flex-wrap items-center gap-2">
                  {showingLive && activeLiveFile && liveActionButtons(activeLiveFile)}
                  <span className="rounded bg-[#262A32] px-2 py-0.5 font-mono text-[11px] text-[#9AA2B1]">{displayStatus}</span>
                </span>
              </div>
              <UnifiedDiff diff={displayDiff} mode={mode} />
            </div>
          )}

          <div className="studio-card p-4">
            <div className="mb-2 text-[11px] font-semibold uppercase tracking-widest text-[#687080]">
              Execution Plan
            </div>
            <pre className="whitespace-pre-wrap break-words rounded-lg border border-[#2D313A] bg-[#141518] p-3 font-mono text-[12.5px] text-[#9AA2B1]">
              {planMarkdown || "No execution plan recorded yet."}
            </pre>
          </div>
        </div>
      </div>
    </div>
  );
}
