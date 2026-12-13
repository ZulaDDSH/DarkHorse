import {
  Brain,
  FolderGit2,
  Globe,
  Plus,
  RefreshCw,
  Search,
  Sparkles,
  X,
} from "lucide-react";
import type { MemoryScope } from "../../lib/types";

interface MemoryHeaderProps {
  scope: MemoryScope;
  onScopeChange: (scope: MemoryScope) => void;
  searchQuery: string;
  onSearchQueryChange: (value: string) => void;
  pinnedCount: number;
  workspacePath?: string | null;
  loading: boolean;
  onRefresh: () => void;
  onCreate: () => void;
}

export function MemoryHeader(props: MemoryHeaderProps) {
  return (
    <div className="w-full border-b border-white/[0.07] bg-[#0e1016] px-6 py-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-2.5">
          <Brain className="h-4 w-4 text-violet-400" />
          <div>
            <h2 className="text-sm font-semibold text-white">Transparent Memory Store</h2>
            <p className="text-xs text-slate-400">
              Inspect, edit, pin, or delete every Markdown memory. Only{" "}
              <span className="font-medium text-amber-300">Pinned</span> entries enter the static
              system-prompt prefix (prompt-cache safe).
            </p>
          </div>
        </div>

        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={props.onRefresh}
            className="inline-flex items-center gap-1.5 rounded-lg border border-white/[0.1] bg-[#141720] px-3 py-1.5 text-xs font-medium text-slate-300 transition hover:bg-[#1b1f2b] hover:text-white"
          >
            <RefreshCw className={`h-3.5 w-3.5 ${props.loading ? "animate-spin" : ""}`} />
            Refresh
          </button>
          <button
            type="button"
            onClick={props.onCreate}
            className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-500 px-3 py-1.5 text-xs font-semibold text-white transition hover:bg-indigo-400"
          >
            <Plus className="h-3.5 w-3.5" />
            New Memory
          </button>
        </div>
      </div>

      <div className="mt-3 flex flex-wrap items-center justify-between gap-3">
        <div className="inline-flex rounded-lg border border-white/[0.08] bg-[#141720] p-0.5">
          <button
            type="button"
            onClick={() => props.onScopeChange("project")}
            className={`inline-flex items-center gap-1.5 rounded-md px-3 py-1.5 text-xs font-medium transition ${
              props.scope === "project"
                ? "bg-[#22252d] text-white"
                : "text-slate-400 hover:text-slate-200"
            }`}
          >
            <FolderGit2 className="h-3.5 w-3.5 text-sky-400" />
            Project Scope
            <span className="font-mono text-[10px] text-slate-500">.darkhorse/memory/</span>
          </button>
          <button
            type="button"
            onClick={() => props.onScopeChange("global")}
            className={`inline-flex items-center gap-1.5 rounded-md px-3 py-1.5 text-xs font-medium transition ${
              props.scope === "global"
                ? "bg-[#22252d] text-white"
                : "text-slate-400 hover:text-slate-200"
            }`}
          >
            <Globe className="h-3.5 w-3.5 text-violet-400" />
            Global Scope
            <span className="font-mono text-[10px] text-slate-500">~/.darkhorse/memory/</span>
          </button>
        </div>

        <div className="flex min-w-[260px] flex-1 items-center gap-3">
          <div className="relative flex-1">
            <Search className="pointer-events-none absolute left-3 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-slate-400" />
            <input
              type="text"
              value={props.searchQuery}
              onChange={(e) => props.onSearchQueryChange(e.target.value)}
              placeholder={`FTS5 search ${props.scope} memories by title, tags, or content...`}
              className="w-full rounded-lg border border-white/[0.1] bg-[#141720] py-1.5 pr-8 pl-8 text-xs text-white outline-none placeholder:text-slate-500 focus:border-indigo-500"
            />
            {props.searchQuery && (
              <button
                type="button"
                onClick={() => props.onSearchQueryChange("")}
                className="absolute right-2 top-1/2 -translate-y-1/2 rounded p-0.5 text-slate-400 hover:text-white"
              >
                <X className="h-3.5 w-3.5" />
              </button>
            )}
          </div>

          <div className="flex shrink-0 items-center gap-2 text-xs">
            <span className="inline-flex items-center gap-1 rounded-full border border-amber-500/30 bg-amber-500/10 px-2.5 py-1 text-[11px] font-medium text-amber-300">
              <Sparkles className="h-3 w-3" />
              {props.pinnedCount} Pinned in Static Prefix
            </span>
            {props.scope === "project" && props.workspacePath && (
              <span className="hidden truncate font-mono text-[11px] text-slate-500 xl:inline">
                {props.workspacePath}
              </span>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
