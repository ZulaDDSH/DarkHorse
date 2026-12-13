import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  ChevronDown,
  ChevronRight,
  ChevronUp,
  ExternalLink,
  FileCode2,
  FileDiff,
  RefreshCw,
} from "lucide-react";
import { gitWorkspaceDiffs } from "../lib/tauri";
import type { WorkspaceDiffFile } from "../lib/types";

interface FileEditsBubbleProps {
  workspacePath: string | null;
  refreshSignal: number;
  onSelectFile: (filePath: string) => void;
  onCountChange?: (count: number) => void;
}

const MAX_INLINE_CHIPS = 4;
const MAX_DIFF_PREVIEW_LINES = 24;

function statusBadge(status: string, untracked: boolean): { code: string; className: string; dotClass: string } {
  if (untracked || status === "untracked") {
    return {
      code: "?",
      className: "border-sky-500/35 bg-sky-500/15 text-sky-300",
      dotClass: "bg-sky-400",
    };
  }
  switch (status) {
    case "added":
      return {
        code: "A",
        className: "border-emerald-500/35 bg-emerald-500/15 text-emerald-300",
        dotClass: "bg-emerald-400",
      };
    case "deleted":
      return {
        code: "D",
        className: "border-rose-500/35 bg-rose-500/15 text-rose-300",
        dotClass: "bg-rose-400",
      };
    case "renamed":
      return {
        code: "R",
        className: "border-indigo-500/35 bg-indigo-500/15 text-indigo-300",
        dotClass: "bg-indigo-400",
      };
    default:
      return {
        code: "M",
        className: "border-amber-500/35 bg-amber-500/15 text-amber-200",
        dotClass: "bg-amber-400",
      };
  }
}

function fileBasename(filePath: string): string {
  const normalized = filePath.replace(/\\/g, "/");
  const idx = normalized.lastIndexOf("/");
  return idx >= 0 ? normalized.slice(idx + 1) : normalized;
}

function previewDiffLines(unifiedDiff: string): { lines: string[]; truncated: boolean; totalLines: number } {
  const all = unifiedDiff.split(/\r?\n/);
  if (all.length <= MAX_DIFF_PREVIEW_LINES) {
    return { lines: all, truncated: false, totalLines: all.length };
  }
  return {
    lines: all.slice(0, MAX_DIFF_PREVIEW_LINES),
    truncated: true,
    totalLines: all.length,
  };
}

export function FileEditsBubble({
  workspacePath,
  refreshSignal,
  onSelectFile,
  onCountChange,
}: FileEditsBubbleProps) {
  const [files, setFiles] = useState<WorkspaceDiffFile[]>([]);
  const [expanded, setExpanded] = useState(false);
  const [previewFile, setPreviewFile] = useState<string | null>(null);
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

  const visibleChips = files.slice(0, MAX_INLINE_CHIPS);
  const remainingCount = Math.max(0, files.length - visibleChips.length);

  return (
    <div className="mb-2 w-full">
      {expanded && (
        <div
          style={{ backgroundColor: "#14161c" }}
          className="mb-1.5 w-full overflow-hidden rounded-xl border border-[#2D313A] shadow-lg"
        >
          <div className="flex items-center justify-between border-b border-[#2D313A] px-3 py-1.5 text-[11px] text-[#9AA2B1]">
            <span className="font-medium text-[#ECEEF2]">
              Edited {files.length} file{files.length === 1 ? "" : "s"}{" "}
              <span className="font-mono text-[10.5px] font-normal text-[#9AA2B1]">
                (<span className="text-emerald-400">+{totals.additions}</span> /{" "}
                <span className="text-rose-400">-{totals.deletions}</span>)
              </span>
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
          <div className="max-h-64 divide-y divide-white/[0.04] overflow-y-auto">
            {files.map((file) => {
              const badge = statusBadge(file.status, file.untracked);
              const isPreviewOpen = previewFile === file.path;
              const hasDiff = Boolean(file.unified_diff && file.unified_diff.trim().length > 0);
              const diffPreview = isPreviewOpen && hasDiff ? previewDiffLines(file.unified_diff) : null;
              return (
                <div key={file.path} className="w-full">
                  <div className="flex w-full items-center justify-between gap-2 px-3 py-1.5 text-[12px] transition hover:bg-[#202329]">
                    <div className="flex min-w-0 flex-1 items-center gap-2">
                      {hasDiff ? (
                        <button
                          type="button"
                          onClick={() => setPreviewFile(isPreviewOpen ? null : file.path)}
                          title={isPreviewOpen ? "Hide diff preview" : "Preview diff inline"}
                          className="shrink-0 rounded p-0.5 text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
                        >
                          {isPreviewOpen ? (
                            <ChevronDown className="h-3.5 w-3.5" />
                          ) : (
                            <ChevronRight className="h-3.5 w-3.5" />
                          )}
                        </button>
                      ) : (
                        <span className="w-4 shrink-0" />
                      )}
                      <span
                        className={`inline-flex h-4 w-4 shrink-0 items-center justify-center rounded border font-mono text-[10px] font-semibold ${badge.className}`}
                      >
                        {badge.code}
                      </span>
                      <FileCode2 className="h-3.5 w-3.5 shrink-0 text-indigo-400" />
                      <button
                        type="button"
                        onClick={() => onSelectFile(file.path)}
                        className="min-w-0 flex-1 truncate text-left font-mono text-[11.5px] text-[#ECEEF2] hover:text-indigo-300"
                        title={file.path}
                      >
                        {file.path}
                      </button>
                    </div>
                    <div className="flex shrink-0 items-center gap-2">
                      <span className="flex items-center gap-1 font-mono text-[11px]">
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
                      <button
                        type="button"
                        onClick={() => onSelectFile(file.path)}
                        title={`Open diff for ${file.path}`}
                        className="inline-flex items-center gap-1 rounded border border-[#2D313A] bg-[#191B1F] px-1.5 py-0.5 text-[10.5px] font-medium text-[#9AA2B1] transition hover:border-indigo-400/40 hover:bg-[#262A32] hover:text-[#ECEEF2]"
                      >
                        <span>Diff</span>
                        <ExternalLink className="h-2.5 w-2.5" />
                      </button>
                    </div>
                  </div>
                  {diffPreview && (
                    <div className="border-t border-white/[0.05] bg-[#0F1115] px-3 py-2 font-mono text-[11px] leading-relaxed">
                      <pre className="max-h-48 overflow-auto whitespace-pre">
                        {diffPreview.lines.map((line, idx) => (
                          <div
                            key={idx}
                            className={
                              line.startsWith("+") && !line.startsWith("+++")
                                ? "bg-emerald-500/10 text-emerald-300"
                                : line.startsWith("-") && !line.startsWith("---")
                                  ? "bg-rose-500/10 text-rose-300"
                                  : line.startsWith("@@")
                                    ? "text-sky-300"
                                    : "text-[#9AA2B1]"
                            }
                          >
                            {line}
                          </div>
                        ))}
                      </pre>
                      {diffPreview.truncated && (
                        <div className="mt-1.5 flex items-center justify-between border-t border-white/[0.05] pt-1.5 text-[10.5px] text-[#7D8596]">
                          <span>
                            Showing {MAX_DIFF_PREVIEW_LINES} of {diffPreview.totalLines} lines
                          </span>
                          <button
                            type="button"
                            onClick={() => onSelectFile(file.path)}
                            className="font-sans font-medium text-indigo-300 hover:text-indigo-200"
                          >
                            Open full diff
                          </button>
                        </div>
                      )}
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        </div>
      )}

      <div
        role="button"
        tabIndex={0}
        aria-expanded={expanded}
        onClick={() => setExpanded((prev) => !prev)}
        onKeyDown={(e) => {
          if (e.key === "Enter" || e.key === " ") {
            e.preventDefault();
            setExpanded((prev) => !prev);
          }
        }}
        className="flex w-full cursor-pointer items-center justify-between gap-2 rounded-lg border border-[#2D313A] bg-[#191B1F] px-3 py-1.5 text-[11.5px] text-[#ECEEF2] shadow-sm transition hover:border-[#4B5565] hover:bg-[#202329]"
      >
        <div className="flex min-w-0 flex-1 items-center gap-2 overflow-hidden">
          <FileDiff className="h-3.5 w-3.5 shrink-0 text-indigo-400" />
          <span className="shrink-0 font-medium">
            Edited {files.length} file{files.length === 1 ? "" : "s"}
          </span>
          <span className="shrink-0 font-mono text-[11px] text-[#9AA2B1]">
            (<span className="text-emerald-400">+{totals.additions}</span> /{" "}
            <span className="text-rose-400">-{totals.deletions}</span>)
          </span>
          <div className="hidden min-w-0 flex-1 items-center gap-1 overflow-hidden sm:flex">
            {visibleChips.map((file) => {
              const badge = statusBadge(file.status, file.untracked);
              return (
                <button
                  key={file.path}
                  type="button"
                  title={`${file.path} (+${file.additions} / -${file.deletions}) — click to open diff`}
                  onClick={(e) => {
                    e.stopPropagation();
                    onSelectFile(file.path);
                  }}
                  className="inline-flex max-w-[132px] shrink-0 items-center gap-1 rounded border border-[#2D313A] bg-[#141518] px-1.5 py-0.5 font-mono text-[10.5px] text-[#C5CBD6] transition hover:border-indigo-400/50 hover:text-white"
                >
                  <span className={`h-1.5 w-1.5 shrink-0 rounded-full ${badge.dotClass}`} />
                  <span className="truncate">{fileBasename(file.path)}</span>
                </button>
              );
            })}
            {remainingCount > 0 && (
              <span className="shrink-0 rounded border border-[#2D313A] bg-[#141518] px-1.5 py-0.5 font-mono text-[10px] text-[#7D8596]">
                +{remainingCount} more
              </span>
            )}
          </div>
        </div>
        <span className="flex shrink-0 items-center gap-1 text-[#9AA2B1]">
          {expanded ? (
            <ChevronDown className="h-3.5 w-3.5" />
          ) : (
            <ChevronUp className="h-3.5 w-3.5" />
          )}
        </span>
      </div>
    </div>
  );
}
