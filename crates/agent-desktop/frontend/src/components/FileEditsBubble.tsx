import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { ChevronDown, ChevronUp, FileCode2, FileDiff, RefreshCw } from "lucide-react";
import { gitWorkspaceDiffs } from "../lib/tauri";
import type { WorkspaceDiffFile } from "../lib/types";

interface FileEditsBubbleProps {
  workspacePath: string | null;
  refreshSignal: number;
  onSelectFile: (filePath: string) => void;
  onCountChange?: (count: number) => void;
}

function statusBadge(status: string, untracked: boolean): { code: string; className: string } {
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
    default:
      return { code: "M", className: "border-amber-500/35 bg-amber-500/15 text-amber-200" };
  }
}

export function FileEditsBubble({
  workspacePath,
  refreshSignal,
  onSelectFile,
  onCountChange,
}: FileEditsBubbleProps) {
  const [files, setFiles] = useState<WorkspaceDiffFile[]>([]);
  const [expanded, setExpanded] = useState(false);
  const [loading, setLoading] = useState(false);
  const seqRef = useRef(0);
  const workspaceRef = useRef(workspacePath);
  workspaceRef.current = workspacePath;

  const loadFiles = useCallback(async () => {
    const seq = ++seqRef.current;
    const requested = workspacePath;
    if (!requested) {
      setFiles([]);
      onCountChange?.(0);
      return;
    }
    setLoading(true);
    try {
      const next = await gitWorkspaceDiffs(requested);
      if (seq !== seqRef.current || workspaceRef.current !== requested) return;
      setFiles(next);
      onCountChange?.(next.length);
    } catch {
      if (seq !== seqRef.current || workspaceRef.current !== requested) return;
      setFiles([]);
      onCountChange?.(0);
    } finally {
      if (seq === seqRef.current) {
        setLoading(false);
      }
    }
  }, [workspacePath, onCountChange]);

  const firstRef = useRef(true);
  useEffect(() => {
    if (firstRef.current) {
      firstRef.current = false;
      void loadFiles();
      return;
    }
    const timer = setTimeout(() => void loadFiles(), 300);
    return () => clearTimeout(timer);
  }, [loadFiles, refreshSignal]);

  const totals = useMemo(() => {
    let additions = 0;
    let deletions = 0;
    for (const f of files) {
      additions += f.additions;
      deletions += f.deletions;
    }
    return { additions, deletions };
  }, [files]);

  if (files.length === 0) return null;

  return (
    <div className="mb-2 w-full">
      {expanded && (
        <div
          style={{ backgroundColor: "#14161c" }}
          className="mb-1.5 overflow-hidden rounded-xl border border-[#2D313A] shadow-lg"
        >
          <div className="flex items-center justify-between border-b border-[#2D313A] px-3 py-1.5 text-[11px] text-[#9AA2B1]">
            <span className="font-medium text-[#ECEEF2]">
              Edited Files ({files.length}) — click a file to inspect diff
            </span>
            <button
              type="button"
              disabled={loading}
              onClick={() => void loadFiles()}
              title="Refresh edited files"
              className="inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[10.5px] text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2] disabled:opacity-50"
            >
              <RefreshCw className={`h-3 w-3 ${loading ? "animate-spin" : ""}`} />
              <span>Refresh</span>
            </button>
          </div>
          <div className="max-h-48 divide-y divide-white/[0.04] overflow-y-auto">
            {files.map((file) => {
              const badge = statusBadge(file.status, file.untracked);
              return (
                <button
                  key={file.path}
                  type="button"
                  onClick={() => onSelectFile(file.path)}
                  className="flex w-full items-center justify-between gap-2 px-3 py-1.5 text-left text-[12px] transition hover:bg-[#202329]"
                >
                  <span className="flex min-w-0 flex-1 items-center gap-2">
                    <span
                      className={`inline-flex h-4 w-4 shrink-0 items-center justify-center rounded border font-mono text-[10px] font-semibold ${badge.className}`}
                    >
                      {badge.code}
                    </span>
                    <FileCode2 className="h-3.5 w-3.5 shrink-0 text-indigo-400" />
                    <span
                      className="min-w-0 truncate font-mono text-[11.5px] text-[#ECEEF2]"
                      title={file.path}
                    >
                      {file.path}
                    </span>
                  </span>
                  <span className="flex shrink-0 items-center gap-1.5 font-mono text-[11px]">
                    {file.additions > 0 && (
                      <span className="text-emerald-400">+{file.additions}</span>
                    )}
                    {file.deletions > 0 && (
                      <span className="text-rose-400">-{file.deletions}</span>
                    )}
                    {file.additions === 0 && file.deletions === 0 && (
                      <span className="text-[#687080]">0</span>
                    )}
                  </span>
                </button>
              );
            })}
          </div>
        </div>
      )}

      <div className="flex items-center justify-between">
        <button
          type="button"
          aria-expanded={expanded}
          onClick={() => setExpanded((prev) => !prev)}
          className="inline-flex items-center gap-2 rounded-full border border-[#2D313A] bg-[#191B1F] px-3 py-1 text-[11.5px] font-medium text-[#ECEEF2] shadow-sm transition hover:border-[#4B5565] hover:bg-[#202329]"
        >
          <FileDiff className="h-3.5 w-3.5 text-indigo-400" />
          <span>
            {files.length} file{files.length === 1 ? "" : "s"} edited
          </span>
          <span className="flex items-center gap-1.5 font-mono text-[11px]">
            <span className="text-emerald-400">+{totals.additions}</span>
            <span className="text-rose-400">-{totals.deletions}</span>
          </span>
          {expanded ? (
            <ChevronDown className="h-3.5 w-3.5 text-[#9AA2B1]" />
          ) : (
            <ChevronUp className="h-3.5 w-3.5 text-[#9AA2B1]" />
          )}
        </button>
      </div>
    </div>
  );
}
