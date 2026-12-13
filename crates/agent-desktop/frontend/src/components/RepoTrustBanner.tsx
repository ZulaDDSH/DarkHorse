import { useEffect, useState } from "react";
import { ShieldAlert, ShieldCheck, X } from "lucide-react";
import { inspectRepoAgentsDir, type RepoAgentsInspection } from "../lib/tauri";

export const REPO_TRUST_STORAGE_KEY = "darkhorse.repoTrust.v1";

export type RepoTrustDecision = "trusted" | "ignored";

function normalizeWorkspaceKey(workspacePath: string): string {
  return workspacePath.trim().replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
}

export function loadRepoTrustMap(): Record<string, RepoTrustDecision> {
  if (typeof window === "undefined" || !window.localStorage) return {};
  try {
    const raw = window.localStorage.getItem(REPO_TRUST_STORAGE_KEY);
    if (!raw) return {};
    const parsed: unknown = JSON.parse(raw);
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) return {};
    const out: Record<string, RepoTrustDecision> = {};
    for (const [k, v] of Object.entries(parsed as Record<string, unknown>)) {
      if (v === "trusted" || v === "ignored") {
        out[k] = v;
      }
    }
    return out;
  } catch {
    return {};
  }
}

export function saveRepoTrustDecision(
  workspacePath: string,
  decision: RepoTrustDecision,
): void {
  if (typeof window === "undefined" || !window.localStorage) return;
  try {
    const map = loadRepoTrustMap();
    map[normalizeWorkspaceKey(workspacePath)] = decision;
    window.localStorage.setItem(REPO_TRUST_STORAGE_KEY, JSON.stringify(map));
  } catch {
    void 0;
  }
}

export interface RepoTrustBannerProps {
  workspacePath: string | null;
  onTrust?: (workspacePath: string, info: RepoAgentsInspection) => void;
  onIgnore?: (workspacePath: string) => void;
}

export function RepoTrustBanner({
  workspacePath,
  onTrust,
  onIgnore,
}: RepoTrustBannerProps) {
  const [inspection, setInspection] = useState<RepoAgentsInspection | null>(null);
  const [decided, setDecided] = useState(true);

  useEffect(() => {
    const trimmed = workspacePath?.trim() ?? "";
    if (!trimmed) {
      setInspection(null);
      setDecided(true);
      return;
    }

    const key = normalizeWorkspaceKey(trimmed);
    const existing = loadRepoTrustMap()[key];
    if (existing) {
      setInspection(null);
      setDecided(true);
      return;
    }

    let cancelled = false;
    void inspectRepoAgentsDir(trimmed)
      .then((result) => {
        if (cancelled) return;
        if (result.has_skills || result.has_mcp) {
          setInspection(result);
          setDecided(false);
        } else {
          setInspection(null);
          setDecided(true);
        }
      })
      .catch(() => {
        if (cancelled) return;
        setInspection(null);
        setDecided(true);
      });

    return () => {
      cancelled = true;
    };
  }, [workspacePath]);

  if (decided || !inspection || !workspacePath) {
    return null;
  }

  const foundParts: string[] = [];
  if (inspection.has_skills) {
    foundParts.push(
      inspection.skill_count > 0
        ? `${inspection.skill_count} skill${inspection.skill_count === 1 ? "" : "s"}`
        : "skills/",
    );
  }
  if (inspection.has_mcp) {
    foundParts.push("mcp.json");
  }

  const handleTrust = () => {
    saveRepoTrustDecision(workspacePath, "trusted");
    setDecided(true);
    onTrust?.(workspacePath, inspection);
  };

  const handleIgnore = () => {
    saveRepoTrustDecision(workspacePath, "ignored");
    setDecided(true);
    onIgnore?.(workspacePath);
  };

  return (
    <div
      role="region"
      aria-label="Repository .agents trust gate"
      className="flex w-full shrink-0 flex-wrap items-center justify-between gap-2 border-b border-indigo-500/25 bg-indigo-500/[0.08] px-4 py-1.5 text-[12px] text-indigo-100"
    >
      <div className="flex min-w-0 items-center gap-2">
        <ShieldAlert className="h-3.5 w-3.5 shrink-0 text-indigo-300" />
        <span className="truncate">
          This repo includes <code className="rounded bg-white/[0.08] px-1 py-0.5 font-mono text-[11px] text-indigo-200">.agents/</code>{" "}
          skills/MCP config — Trust &amp; Load or Ignore?
        </span>
        {foundParts.length > 0 && (
          <span className="hidden shrink-0 rounded-full border border-indigo-400/25 bg-indigo-500/15 px-2 py-0.5 font-mono text-[10px] text-indigo-200 sm:inline-flex">
            {foundParts.join(" · ")}
          </span>
        )}
      </div>

      <div className="flex shrink-0 items-center gap-1.5">
        <button
          type="button"
          onClick={handleTrust}
          className="inline-flex items-center gap-1 rounded-md border border-indigo-400/40 bg-indigo-500/25 px-2.5 py-0.5 text-[11px] font-medium text-indigo-100 transition hover:bg-indigo-500/35"
        >
          <ShieldCheck className="h-3 w-3" />
          <span>Trust</span>
        </button>
        <button
          type="button"
          onClick={handleIgnore}
          className="inline-flex items-center gap-1 rounded-md border border-[#2D313A] bg-[#191B1F] px-2.5 py-0.5 text-[11px] font-medium text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
        >
          <X className="h-3 w-3" />
          <span>Ignore</span>
        </button>
      </div>
    </div>
  );
}
