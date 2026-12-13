import { Brain, Pin, PinOff, Plus, Tag, Trash2 } from "lucide-react";
import type { MemoryEntry, MemoryScope } from "../../lib/types";
import type { DisplayedEntry } from "./MemoryTypes";

interface MemoryListProps {
  displayedEntries: DisplayedEntry[];
  selectedId: string | null;
  isCreating: boolean;
  scope: MemoryScope;
  searchQuery: string;
  onInspect: (entry: MemoryEntry) => void;
  onTogglePin: (entry: MemoryEntry) => void;
  onDelete: (entry: MemoryEntry) => void;
  onCreate: () => void;
}

export function MemoryList(props: MemoryListProps) {
  return (
    <div className="flex min-h-0 flex-col overflow-y-auto lg:col-span-7 xl:col-span-8">
      {props.displayedEntries.length === 0 ? (
        <div className="studio-card flex w-full flex-col items-center justify-center p-12 text-center">
          <Brain className="h-8 w-8 text-slate-600" />
          <p className="mt-3 text-sm font-medium text-slate-200">
            {props.searchQuery
              ? `No ${props.scope} memories match "${props.searchQuery}"`
              : `No ${props.scope} memories stored yet`}
          </p>
          <p className="mt-1 text-xs text-slate-400">
            Memories are stored as plain Markdown files with YAML frontmatter and indexed via
            SQLite FTS5. Nothing is hidden.
          </p>
          <button
            type="button"
            onClick={props.onCreate}
            className="mt-4 inline-flex items-center gap-1.5 rounded-lg bg-indigo-500 px-3.5 py-2 text-xs font-semibold text-white hover:bg-indigo-400"
          >
            <Plus className="h-3.5 w-3.5" />
            Create First Memory
          </button>
        </div>
      ) : (
        <div className="grid w-full grid-cols-1 gap-3 md:grid-cols-2">
          {props.displayedEntries.map(({ entry, snippet, score }) => {
            const isSelected = props.selectedId === entry.id && !props.isCreating;
            return (
              <div
                key={entry.id}
                onClick={() => props.onInspect(entry)}
                className={`studio-card flex cursor-pointer flex-col justify-between gap-3 p-4 transition ${
                  isSelected
                    ? "border-indigo-500/60 bg-[#181c28]"
                    : "hover:border-white/[0.15] hover:bg-[#161a24]"
                }`}
              >
                <div className="space-y-2">
                  <div className="flex items-start justify-between gap-2">
                    <h3 className="truncate text-sm font-semibold text-white">{entry.title}</h3>
                    <div className="flex shrink-0 items-center gap-1">
                      {entry.pinned && (
                        <span
                          title="Included in the static system-prompt prefix (prompt-cache safe)"
                          className="inline-flex items-center gap-1 rounded-full border border-amber-500/35 bg-amber-500/15 px-2 py-0.5 text-[10px] font-semibold text-amber-300"
                        >
                          <Pin className="h-2.5 w-2.5" />
                          Pinned · Static Prefix
                        </span>
                      )}
                      {score !== null && (
                        <span className="rounded bg-white/[0.06] px-1.5 py-0.5 font-mono text-[10px] text-slate-400">
                          {score.toFixed(2)}
                        </span>
                      )}
                    </div>
                  </div>

                  <p className="line-clamp-3 text-xs leading-relaxed text-slate-300">
                    {snippet || entry.content}
                  </p>
                </div>

                <div className="flex items-center justify-between gap-2 border-t border-white/[0.06] pt-2.5">
                  <div className="flex flex-wrap items-center gap-1">
                    {entry.tags.map((tag) => (
                      <span
                        key={tag}
                        className="inline-flex items-center gap-1 rounded bg-white/[0.05] px-1.5 py-0.5 font-mono text-[10px] text-slate-400"
                      >
                        <Tag className="h-2.5 w-2.5" />
                        {tag}
                      </span>
                    ))}
                  </div>

                  <div className="flex shrink-0 items-center gap-1">
                    <button
                      type="button"
                      onClick={(e) => {
                        e.stopPropagation();
                        props.onTogglePin(entry);
                      }}
                      title={
                        entry.pinned
                          ? "Unpin from static system-prompt prefix"
                          : "Pin to static system-prompt prefix"
                      }
                      className={`rounded-md p-1.5 transition ${
                        entry.pinned
                          ? "bg-amber-500/15 text-amber-300 hover:bg-amber-500/25"
                          : "text-slate-400 hover:bg-white/[0.08] hover:text-white"
                      }`}
                    >
                      {entry.pinned ? (
                        <PinOff className="h-3.5 w-3.5" />
                      ) : (
                        <Pin className="h-3.5 w-3.5" />
                      )}
                    </button>
                    <button
                      type="button"
                      onClick={(e) => {
                        e.stopPropagation();
                        props.onDelete(entry);
                      }}
                      title="Delete memory"
                      className="rounded-md p-1.5 text-slate-400 transition hover:bg-rose-500/15 hover:text-rose-300"
                    >
                      <Trash2 className="h-3.5 w-3.5" />
                    </button>
                  </div>
                </div>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}
