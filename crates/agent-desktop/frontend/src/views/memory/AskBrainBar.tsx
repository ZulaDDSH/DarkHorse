import { useState } from "react";
import { Loader2, Search, Sparkles, X } from "lucide-react";
import type { MemoryAskResult, MemoryCitation } from "../../lib/types";
import { splitTextWithCitations } from "./citations";

interface AskBrainBarProps {
  query: string;
  onQueryChange: (next: string) => void;
  askMode: boolean;
  onToggleAskMode: (next: boolean) => void;
  asking: boolean;
  askResult: MemoryAskResult | null;
  onAsk: (question: string) => Promise<void>;
  onClearAsk: () => void;
  onClickCitation: (noteId: string) => void;
}

export function AskBrainBar({
  query,
  onQueryChange,
  askMode,
  onToggleAskMode,
  asking,
  askResult,
  onAsk,
  onClearAsk,
  onClickCitation,
}: AskBrainBarProps) {
  const [expanded, setExpanded] = useState(true);

  const handleSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    const trimmed = query.trim();
    if (!trimmed) return;
    if (askMode) {
      setExpanded(true);
      void onAsk(trimmed);
    }
  };

  return (
    <div className="relative flex flex-1 flex-col">
      <form onSubmit={handleSubmit} className="flex items-center gap-2">
        <div className="inline-flex rounded-lg border border-white/[0.08] bg-[#191B21] p-0.5 text-[11px]">
          <button
            type="button"
            onClick={() => onToggleAskMode(false)}
            className={`inline-flex items-center gap-1 rounded-md px-2.5 py-1 font-medium transition ${
              !askMode ? "bg-[#262934] text-white" : "text-slate-400 hover:text-slate-200"
            }`}
          >
            <Search className="h-3 w-3" />
            Search
          </button>
          <button
            type="button"
            onClick={() => onToggleAskMode(true)}
            className={`inline-flex items-center gap-1 rounded-md px-2.5 py-1 font-medium transition ${
              askMode ? "bg-indigo-500/25 text-indigo-200" : "text-slate-400 hover:text-slate-200"
            }`}
          >
            <Sparkles className="h-3 w-3" />
            Ask
          </button>
        </div>

        <div className="relative flex-1">
          <input
            type="text"
            value={query}
            onChange={(e) => onQueryChange(e.target.value)}
            placeholder={
              askMode
                ? "Ask your Second Brain (answers strictly from your notes with citations)..."
                : "Instant FTS5 search across notes, tags, and topics..."
            }
            className="w-full rounded-lg border border-white/[0.1] bg-[#191B21] py-1.5 pr-8 pl-3 text-xs text-white outline-none placeholder:text-slate-500 focus:border-indigo-500"
          />
          {query && (
            <button
              type="button"
              onClick={() => {
                onQueryChange("");
                onClearAsk();
              }}
              className="absolute top-1/2 right-2 -translate-y-1/2 rounded p-0.5 text-slate-400 hover:text-white"
            >
              <X className="h-3.5 w-3.5" />
            </button>
          )}
        </div>

        {askMode && (
          <button
            type="submit"
            disabled={asking || !query.trim()}
            className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-500 px-3 py-1.5 text-xs font-semibold text-white transition hover:bg-indigo-400 disabled:opacity-50"
          >
            {asking ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : <Sparkles className="h-3.5 w-3.5" />}
            Ask Brain
          </button>
        )}
      </form>

      {askMode && askResult && expanded && (
        <div className="absolute top-11 right-0 left-0 z-30 rounded-xl border border-indigo-500/30 bg-[#181A22]/98 p-4 shadow-2xl backdrop-blur-md">
          <div className="flex items-center justify-between gap-2 border-b border-white/[0.06] pb-2">
            <span className="inline-flex items-center gap-1.5 text-xs font-semibold text-indigo-300">
              <Sparkles className="h-3.5 w-3.5" />
              Cited Answer ({askResult.citations.length} source{askResult.citations.length === 1 ? "" : "s"})
            </span>
            <button
              type="button"
              onClick={() => setExpanded(false)}
              className="rounded p-1 text-slate-400 hover:bg-white/[0.06] hover:text-white"
            >
              <X className="h-3.5 w-3.5" />
            </button>
          </div>

          <div className="mt-2.5 text-xs leading-relaxed text-slate-200">
            {splitTextWithCitations(askResult.answer).map((seg, idx) =>
              seg.kind === "text" ? (
                <span key={idx}>{seg.text}</span>
              ) : (
                <button
                  key={`${seg.citation.noteId}-${idx}`}
                  type="button"
                  onClick={() => onClickCitation(seg.citation.noteId)}
                  className="mx-0.5 inline-flex items-center rounded border border-indigo-400/35 bg-indigo-500/15 px-1.5 py-0.5 font-mono text-[10px] text-indigo-200 transition hover:bg-indigo-500/30"
                >
                  {seg.citation.title}
                </button>
              ),
            )}
          </div>

          {askResult.citations.length > 0 && (
            <div className="mt-3 flex flex-wrap gap-1.5 border-t border-white/[0.06] pt-2.5">
              {askResult.citations.map((cit: MemoryCitation) => (
                <button
                  key={cit.note_id}
                  type="button"
                  onClick={() => onClickCitation(cit.note_id)}
                  className="inline-flex items-center gap-1.5 rounded-full border border-white/[0.1] bg-[#20232C] px-2.5 py-1 text-[11px] text-slate-200 transition hover:border-indigo-400/50 hover:text-white"
                >
                  <span className="h-1.5 w-1.5 rounded-full bg-indigo-400" />
                  <span className="max-w-[180px] truncate font-medium">{cit.title}</span>
                  {cit.project_name && (
                    <span className="font-mono text-[10px] text-slate-400">{cit.project_name}</span>
                  )}
                </button>
              ))}
            </div>
          )}
        </div>
      )}
    </div>
  );
}
