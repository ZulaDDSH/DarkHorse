import { useState } from "react";
import { FileCode2, GitBranch, ShieldCheck } from "lucide-react";
import type { DiffEntry, SessionView } from "../lib/types";

interface DiffsViewProps {
  diffs: DiffEntry[];
  planMarkdown: string;
  activeSession: SessionView | null;
}

export function DiffsView({ diffs, planMarkdown, activeSession }: DiffsViewProps) {
  const [selectedId, setSelectedId] = useState<string | null>(diffs[0]?.id ?? null);
  const [mode, setMode] = useState<"unified" | "split">("unified");

  const activeDiff = diffs.find((d) => d.id === selectedId) ?? diffs[0] ?? null;
  const session = activeSession?.session ?? null;
  const branchLabel = session?.worktrees[0]?.branch ?? "workspace/main";

  const gateState = session?.status === "completed"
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
          : "border-white/[0.08] bg-white/[0.04] text-slate-400";

  return (
    <div className="flex h-full flex-col">
      <div className="flex flex-wrap items-center justify-between gap-3 border-b border-white/[0.07] px-6 py-3">
        <div className="flex flex-wrap items-center gap-2.5">
          <span className="inline-flex items-center gap-1.5 rounded-full border border-sky-500/30 bg-sky-500/10 px-2.5 py-1 font-mono text-xs text-sky-300">
            <GitBranch className="h-3.5 w-3.5" />
            {branchLabel}
          </span>
          <div className="flex items-center gap-1.5">
            <ShieldCheck className="h-3.5 w-3.5 text-slate-400" />
            {["fmt", "clippy", "test"].map((gate) => (
              <span
                key={gate}
                className={`rounded-full border px-2 py-0.5 font-mono text-[11px] ${gateBadge}`}
              >
                {gate}: {gateState}
              </span>
            ))}
          </div>
        </div>

        <div className="flex items-center gap-1 rounded-lg border border-white/[0.08] bg-[#141720] p-0.5 text-xs">
          <button
            type="button"
            onClick={() => setMode("unified")}
            className={`rounded-md px-2.5 py-1 font-medium transition ${
              mode === "unified" ? "bg-indigo-500 text-white" : "text-slate-400 hover:text-white"
            }`}
          >
            Unified
          </button>
          <button
            type="button"
            onClick={() => setMode("split")}
            className={`rounded-md px-2.5 py-1 font-medium transition ${
              mode === "split" ? "bg-indigo-500 text-white" : "text-slate-400 hover:text-white"
            }`}
          >
            Side-by-Side
          </button>
        </div>
      </div>

      <div className="grid flex-1 grid-cols-1 overflow-hidden lg:grid-cols-[240px_1fr]">
        <div className="overflow-y-auto border-r border-white/[0.07] bg-[#101218] p-3">
          <div className="mb-2 text-[10.5px] font-semibold uppercase tracking-wider text-slate-500">
            Changed Files ({diffs.length})
          </div>
          {diffs.length === 0 ? (
            <div className="text-xs text-slate-500">No diffs captured yet.</div>
          ) : (
            <div className="space-y-1">
              {diffs.map((d) => (
                <button
                  key={d.id}
                  type="button"
                  onClick={() => setSelectedId(d.id)}
                  className={`flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-2 text-left font-mono text-xs transition ${
                    activeDiff?.id === d.id
                      ? "bg-[#1b1f2b] text-white"
                      : "text-slate-400 hover:bg-[#141720] hover:text-slate-200"
                  }`}
                >
                  <span className="flex min-w-0 items-center gap-1.5">
                    <FileCode2 className="h-3.5 w-3.5 shrink-0 text-indigo-400" />
                    <span className="truncate">{d.path}</span>
                  </span>
                  <span className="shrink-0 text-[10px] uppercase text-slate-500">{d.status}</span>
                </button>
              ))}
            </div>
          )}
        </div>

        <div className="space-y-4 overflow-y-auto p-5">
          {!activeDiff ? (
            <div className="studio-card p-8 text-center text-xs text-slate-500">
              No file diffs captured yet. Diffs stream automatically from edit/patch tool calls.
            </div>
          ) : (
            <div className="studio-card overflow-hidden">
              <div className="flex items-center justify-between border-b border-white/[0.07] bg-[#101218] px-4 py-2 font-mono text-xs text-slate-300">
                <span>{activeDiff.path}</span>
                <span className="rounded bg-white/[0.06] px-2 py-0.5 text-[10.5px]">
                  {activeDiff.status}
                </span>
              </div>
              {mode === "unified" ? (
                <pre className="overflow-x-auto bg-[#090a0f] p-3 font-mono text-xs leading-relaxed">
                  {activeDiff.unified_diff.split("\n").map((line, i) => {
                    const cls = line.startsWith("+")
                      ? "block bg-emerald-500/10 text-emerald-300 px-2"
                      : line.startsWith("-")
                        ? "block bg-rose-500/10 text-rose-300 px-2"
                        : line.startsWith("@@")
                          ? "block text-sky-400 px-2"
                          : "block text-slate-300 px-2";
                    return (
                      <span key={i} className={cls}>
                        {line || " "}
                      </span>
                    );
                  })}
                </pre>
              ) : (
                <div className="grid grid-cols-2 divide-x divide-white/[0.07] bg-[#090a0f] font-mono text-xs leading-relaxed">
                  <pre className="overflow-x-auto p-3">
                    {activeDiff.unified_diff
                      .split("\n")
                      .filter((l) => !l.startsWith("+"))
                      .map((line, i) => (
                        <span
                          key={i}
                          className={
                            line.startsWith("-")
                              ? "block bg-rose-500/10 px-2 text-rose-300"
                              : "block px-2 text-slate-400"
                          }
                        >
                          {line || " "}
                        </span>
                      ))}
                  </pre>
                  <pre className="overflow-x-auto p-3">
                    {activeDiff.unified_diff
                      .split("\n")
                      .filter((l) => !l.startsWith("-"))
                      .map((line, i) => (
                        <span
                          key={i}
                          className={
                            line.startsWith("+")
                              ? "block bg-emerald-500/10 px-2 text-emerald-300"
                              : "block px-2 text-slate-300"
                          }
                        >
                          {line || " "}
                        </span>
                      ))}
                  </pre>
                </div>
              )}
            </div>
          )}

          <div className="studio-card p-4">
            <div className="mb-2 text-[10.5px] font-bold uppercase tracking-widest text-slate-500">
              Execution Plan
            </div>
            <pre className="whitespace-pre-wrap rounded-lg border border-white/[0.06] bg-[#0b0c10] p-3 font-mono text-xs text-slate-300">
              {planMarkdown || "No execution plan recorded yet."}
            </pre>
          </div>
        </div>
      </div>
    </div>
  );
}
