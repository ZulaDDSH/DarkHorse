import { useCallback, useEffect, useMemo, useState } from "react";
import {
  AlertCircle,
  AlertTriangle,
  Check,
  Copy,
  Download,
  ExternalLink,
  Info,
  RefreshCw,
  Search,
  Trash2,
  Upload,
} from "lucide-react";
import {
  buildGitHubIssueBody,
  clearFrontendLogs,
  formatDiagnosticLogText,
  getFrontendLogs,
  subscribeFrontendLogs,
  type AppLogEntry,
  type AppLogLevel,
} from "../lib/appLogger";
import {
  clearAppLogs,
  getAppLogs,
  openExternalUrl,
  uploadLogsGithubIssue,
} from "../lib/tauri";

const GITHUB_REPO_NEW_ISSUE_URL = "https://github.com/ZulaDDSH/DarkHorse/issues/new";

export function LogsSettingsPanel({
  onNotify,
}: {
  onNotify?: (message: string, isError?: boolean) => void;
}) {
  const [backendLogs, setBackendLogs] = useState<AppLogEntry[]>([]);
  const [frontendLogs, setFrontendLogs] = useState<AppLogEntry[]>(() => getFrontendLogs());
  const [levelFilter, setLevelFilter] = useState<"all" | AppLogLevel>("all");
  const [query, setQuery] = useState("");
  const [copied, setCopied] = useState(false);
  const [uploading, setUploading] = useState(false);
  const [issueTitle, setIssueTitle] = useState("");
  const [issueUrl, setIssueUrl] = useState<string | null>(null);
  const [refreshing, setRefreshing] = useState(false);

  const loadBackend = useCallback(async () => {
    setRefreshing(true);
    try {
      const raw = await getAppLogs();
      setBackendLogs(
        raw.map((entry) => ({
          id: `be-${entry.id}`,
          timestamp: entry.timestamp,
          level: (entry.level === "error" || entry.level === "warn" ? entry.level : "info") as AppLogLevel,
          source: "backend",
          target: entry.target,
          message: entry.message,
        })),
      );
    } catch {
      setBackendLogs([]);
    } finally {
      setRefreshing(false);
    }
  }, []);

  useEffect(() => {
    void loadBackend();
    const unsub = subscribeFrontendLogs(() => {
      setFrontendLogs(getFrontendLogs());
    });
    const timer = window.setInterval(() => {
      void loadBackend();
    }, 5000);
    return () => {
      unsub();
      window.clearInterval(timer);
    };
  }, [loadBackend]);

  const allEntries = useMemo(() => {
    const merged = [...backendLogs, ...frontendLogs];
    merged.sort((a, b) => b.timestamp.localeCompare(a.timestamp));
    return merged;
  }, [backendLogs, frontendLogs]);

  const counts = useMemo(() => {
    let error = 0;
    let warn = 0;
    let info = 0;
    for (const entry of allEntries) {
      if (entry.level === "error") error += 1;
      else if (entry.level === "warn") warn += 1;
      else info += 1;
    }
    return { all: allEntries.length, error, warn, info };
  }, [allEntries]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    return allEntries.filter((entry) => {
      if (levelFilter !== "all" && entry.level !== levelFilter) return false;
      if (!q) return true;
      return (
        entry.message.toLowerCase().includes(q) ||
        entry.target.toLowerCase().includes(q) ||
        entry.source.toLowerCase().includes(q) ||
        entry.level.toLowerCase().includes(q)
      );
    });
  }, [allEntries, levelFilter, query]);

  const handleCopy = async () => {
    const text = formatDiagnosticLogText(filtered);
    try {
      await navigator.clipboard.writeText(text);
      setCopied(true);
      onNotify?.(`Copied ${filtered.length} log entries to clipboard`);
      window.setTimeout(() => setCopied(false), 1800);
    } catch (err) {
      onNotify?.(
        `Failed to copy logs: ${err instanceof Error ? err.message : String(err)}`,
        true,
      );
    }
  };

  const handleDownload = () => {
    const text = formatDiagnosticLogText(filtered);
    const stamp = new Date().toISOString().replace(/[:.]/g, "-").slice(0, 19);
    const blob = new Blob([text], { type: "text/plain;charset=utf-8" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = `darkhorse-logs-${stamp}.log`;
    document.body.appendChild(a);
    a.click();
    document.body.removeChild(a);
    URL.revokeObjectURL(url);
    onNotify?.(`Downloaded darkhorse-logs-${stamp}.log`);
  };

  const handleUploadGitHubIssue = async () => {
    const title = issueTitle.trim() || `DarkHorse Studio logs (${counts.error} errors, ${counts.warn} warnings)`;
    const chronological = [...filtered].reverse();
    const body = buildGitHubIssueBody(chronological, issueTitle);
    setUploading(true);
    setIssueUrl(null);
    try {
      const createdUrl = await uploadLogsGithubIssue(title, body);
      setIssueUrl(createdUrl);
      onNotify?.(`Created GitHub issue: ${createdUrl}`);
    } catch (err) {
      const truncatedBody = body.slice(0, 6000);
      const fallbackUrl = `${GITHUB_REPO_NEW_ISSUE_URL}?title=${encodeURIComponent(title)}&body=${encodeURIComponent(truncatedBody)}`;
      try {
        await openExternalUrl(fallbackUrl);
        onNotify?.(
          `Direct gh CLI upload unavailable (${err instanceof Error ? err.message : String(err)}); opened pre-filled GitHub issue in browser.`,
        );
      } catch (openErr) {
        onNotify?.(
          `Could not upload or open GitHub issue: ${openErr instanceof Error ? openErr.message : String(openErr)}`,
          true,
        );
      }
    } finally {
      setUploading(false);
    }
  };

  const handleClear = async () => {
    clearFrontendLogs();
    setFrontendLogs([]);
    try {
      await clearAppLogs();
      setBackendLogs([]);
    } catch {
      setBackendLogs([]);
    }
    onNotify?.("Cleared diagnostic logs");
  };

  return (
    <div className="flex h-full w-full flex-col overflow-hidden p-6">
      <div className="flex flex-wrap items-center justify-between gap-3 border-b border-[#2D313A] pb-4">
        <div>
          <h2 className="text-[15px] font-semibold text-[#ECEEF2]">Diagnostic Logs</h2>
          <p className="mt-0.5 text-[12px] text-[#9AA2B1]">
            Live errors, warnings, and info events from both the desktop UI and embedded Rust harness.
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            onClick={() => void loadBackend()}
            disabled={refreshing}
            className="inline-flex items-center gap-1.5 rounded-lg border border-[#2D313A] bg-[#191B1F] px-3 py-1.5 text-[12px] font-medium text-[#ECEEF2] transition hover:bg-[#262A32]"
          >
            <RefreshCw className={`h-3.5 w-3.5 ${refreshing ? "animate-spin" : ""}`} />
            Refresh
          </button>
          <button
            type="button"
            onClick={() => void handleCopy()}
            className="inline-flex items-center gap-1.5 rounded-lg border border-[#2D313A] bg-[#191B1F] px-3 py-1.5 text-[12px] font-medium text-[#ECEEF2] transition hover:bg-[#262A32]"
          >
            {copied ? <Check className="h-3.5 w-3.5 text-emerald-400" /> : <Copy className="h-3.5 w-3.5" />}
            {copied ? "Copied" : "Copy Logs"}
          </button>
          <button
            type="button"
            onClick={handleDownload}
            className="inline-flex items-center gap-1.5 rounded-lg border border-[#2D313A] bg-[#191B1F] px-3 py-1.5 text-[12px] font-medium text-[#ECEEF2] transition hover:bg-[#262A32]"
          >
            <Download className="h-3.5 w-3.5" />
            Download
          </button>
          <button
            type="button"
            onClick={() => void handleUploadGitHubIssue()}
            disabled={uploading}
            className="inline-flex items-center gap-1.5 rounded-lg border border-indigo-400/40 bg-indigo-500/20 px-3 py-1.5 text-[12px] font-medium text-indigo-100 transition hover:bg-indigo-500/30 disabled:opacity-50"
          >
            <Upload className="h-3.5 w-3.5" />
            {uploading ? "Uploading…" : "Upload to GitHub Issue"}
          </button>
          <button
            type="button"
            onClick={() => void handleClear()}
            className="inline-flex items-center gap-1.5 rounded-lg border border-[#2D313A] bg-[#191B1F] px-3 py-1.5 text-[12px] font-medium text-rose-300 transition hover:bg-rose-500/15"
          >
            <Trash2 className="h-3.5 w-3.5" />
            Clear
          </button>
        </div>
      </div>

      <div className="mt-3 flex flex-wrap items-center gap-2">
        <div className="flex items-center gap-1 rounded-lg border border-[#2D313A] bg-[#191B1F] p-0.5">
          {(
            [
              { id: "all", label: `All (${counts.all})` },
              { id: "error", label: `Errors (${counts.error})` },
              { id: "warn", label: `Warnings (${counts.warn})` },
              { id: "info", label: `Info (${counts.info})` },
            ] as const
          ).map((tab) => (
            <button
              key={tab.id}
              type="button"
              onClick={() => setLevelFilter(tab.id)}
              className={`rounded-md px-2.5 py-1 text-[12px] font-medium transition ${
                levelFilter === tab.id
                  ? "bg-[#262A32] text-[#ECEEF2]"
                  : "text-[#9AA2B1] hover:text-[#ECEEF2]"
              }`}
            >
              {tab.label}
            </button>
          ))}
        </div>

        <div className="relative min-w-[200px] flex-1">
          <Search className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-[#9AA2B1]" />
          <input
            type="text"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Filter logs by message, source, or module…"
            className="w-full rounded-lg border border-[#2D313A] bg-[#141518] py-1.5 pl-8 pr-3 text-[12px] text-[#ECEEF2] outline-none placeholder:text-[#9AA2B1]/70 focus:border-indigo-400/60"
          />
        </div>

        <input
          type="text"
          value={issueTitle}
          onChange={(e) => setIssueTitle(e.target.value)}
          placeholder="Optional GitHub issue title…"
          className="w-64 rounded-lg border border-[#2D313A] bg-[#141518] px-3 py-1.5 text-[12px] text-[#ECEEF2] outline-none placeholder:text-[#9AA2B1]/70 focus:border-indigo-400/60"
        />
      </div>

      {issueUrl && (
        <div className="mt-3 flex items-center justify-between gap-2 rounded-lg border border-emerald-500/30 bg-emerald-500/10 px-3 py-2 text-[12px] text-emerald-200">
          <span className="truncate">GitHub issue created: {issueUrl}</span>
          <button
            type="button"
            onClick={() => void openExternalUrl(issueUrl)}
            className="inline-flex shrink-0 items-center gap-1 rounded-md border border-emerald-400/30 px-2 py-0.5 text-[11px] font-medium hover:bg-emerald-500/20"
          >
            Open <ExternalLink className="h-3 w-3" />
          </button>
        </div>
      )}

      <div className="mt-3 min-h-0 flex-1 overflow-y-auto rounded-lg border border-[#2D313A] bg-[#141518] font-mono text-[11.5px]">
        {filtered.length === 0 ? (
          <div className="flex h-full items-center justify-center p-8 text-[#9AA2B1]">
            No matching log entries yet.
          </div>
        ) : (
          <div className="divide-y divide-[#2D313A]/60">
            {filtered.map((entry) => (
              <div key={entry.id} className="flex items-start gap-2.5 px-3 py-2 hover:bg-[#202329]">
                <span className="mt-0.5 shrink-0">
                  {entry.level === "error" ? (
                    <AlertCircle className="h-3.5 w-3.5 text-rose-400" />
                  ) : entry.level === "warn" ? (
                    <AlertTriangle className="h-3.5 w-3.5 text-amber-400" />
                  ) : (
                    <Info className="h-3.5 w-3.5 text-sky-400" />
                  )}
                </span>
                <span className="shrink-0 text-[10.5px] text-[#9AA2B1]">
                  {entry.timestamp.slice(11, 23)}
                </span>
                <span
                  className={`shrink-0 rounded px-1.5 py-0.5 text-[10px] font-semibold uppercase ${
                    entry.level === "error"
                      ? "bg-rose-500/20 text-rose-300"
                      : entry.level === "warn"
                        ? "bg-amber-500/20 text-amber-300"
                        : "bg-sky-500/15 text-sky-300"
                  }`}
                >
                  {entry.level}
                </span>
                <span className="shrink-0 rounded bg-[#262A32] px-1.5 py-0.5 text-[10px] text-[#9AA2B1]">
                  {entry.source}:{entry.target}
                </span>
                <span className="min-w-0 flex-1 whitespace-pre-wrap break-words text-[#ECEEF2]">
                  {entry.message}
                </span>
              </div>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
