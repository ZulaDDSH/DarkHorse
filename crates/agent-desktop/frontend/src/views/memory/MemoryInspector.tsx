import { Save, Trash2, X } from "lucide-react";
import type { MemoryEntry, MemoryScope } from "../../lib/types";

interface MemoryInspectorProps {
  isCreating: boolean;
  selectedEntry: MemoryEntry | null;
  scope: MemoryScope;
  draftTitle: string;
  draftTags: string;
  draftContent: string;
  draftPinned: boolean;
  saving: boolean;
  onDraftTitleChange: (value: string) => void;
  onDraftTagsChange: (value: string) => void;
  onDraftContentChange: (value: string) => void;
  onDraftPinnedChange: (value: boolean) => void;
  onClose: () => void;
  onSave: () => void;
  onDelete: (entry: MemoryEntry) => void;
}

export function MemoryInspector(props: MemoryInspectorProps) {
  return (
    <div className="studio-card flex min-h-0 flex-col overflow-hidden lg:col-span-5 xl:col-span-4">
      {!props.isCreating && !props.selectedEntry ? (
        <div className="flex flex-1 flex-col items-center justify-center p-8 text-center">
          <p className="text-sm font-medium text-slate-300">Memory Inspector</p>
          <p className="mt-1 text-xs text-slate-500">
            Select any memory card to inspect or edit its Markdown content, tags, and static
            prefix pin state.
          </p>
        </div>
      ) : (
        <div className="flex h-full flex-col">
          <div className="flex items-center justify-between border-b border-white/[0.07] px-4 py-3">
            <div>
              <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-300">
                {props.isCreating ? `New ${props.scope} Memory` : "Inspect & Edit Memory"}
              </h3>
              {props.selectedEntry && !props.isCreating && (
                <p className="mt-0.5 font-mono text-[10px] text-slate-500">
                  id: {props.selectedEntry.id}
                </p>
              )}
            </div>
            <button
              type="button"
              onClick={props.onClose}
              className="rounded p-1 text-slate-400 hover:bg-white/[0.08] hover:text-white"
            >
              <X className="h-4 w-4" />
            </button>
          </div>

          <div className="flex-1 space-y-3 overflow-y-auto p-4 text-xs">
            <div>
              <label className="mb-1 block text-[11px] font-medium text-slate-400">Title</label>
              <input
                type="text"
                value={props.draftTitle}
                onChange={(e) => props.onDraftTitleChange(e.target.value)}
                placeholder="e.g. Build & Test Conventions"
                className="w-full rounded-lg border border-white/[0.1] bg-[#0b0c10] px-3 py-2 text-xs text-white outline-none focus:border-indigo-500"
              />
            </div>

            <div>
              <label className="mb-1 block text-[11px] font-medium text-slate-400">
                Tags (comma-separated)
              </label>
              <input
                type="text"
                value={props.draftTags}
                onChange={(e) => props.onDraftTagsChange(e.target.value)}
                placeholder="rust, architecture, ci"
                className="w-full rounded-lg border border-white/[0.1] bg-[#0b0c10] px-3 py-2 font-mono text-xs text-white outline-none focus:border-indigo-500"
              />
            </div>

            <label className="flex cursor-pointer items-start gap-2.5 rounded-lg border border-amber-500/20 bg-amber-500/[0.06] p-3">
              <input
                type="checkbox"
                checked={props.draftPinned}
                onChange={(e) => props.onDraftPinnedChange(e.target.checked)}
                className="mt-0.5 rounded border-white/20 bg-[#0b0c10] text-amber-400"
              />
              <div>
                <div className="font-medium text-amber-200">Pin to Static System-Prompt Prefix</div>
                <div className="mt-0.5 text-[11px] text-amber-200/70">
                  Pinned memories are deterministically sorted into the static prompt prefix so
                  KV prompt caching stays warm.
                </div>
              </div>
            </label>

            <div className="flex flex-1 flex-col">
              <label className="mb-1 block text-[11px] font-medium text-slate-400">
                Markdown Content
              </label>
              <textarea
                rows={12}
                value={props.draftContent}
                onChange={(e) => props.onDraftContentChange(e.target.value)}
                placeholder="Write clear, human-readable Markdown notes..."
                className="w-full flex-1 resize-y rounded-lg border border-white/[0.1] bg-[#0b0c10] p-3 font-mono text-xs text-slate-100 outline-none focus:border-indigo-500"
              />
            </div>
          </div>

          <div className="flex items-center justify-between gap-2 border-t border-white/[0.07] bg-[#101218] px-4 py-3">
            {props.selectedEntry && !props.isCreating ? (
              <button
                type="button"
                onClick={() => props.onDelete(props.selectedEntry as MemoryEntry)}
                className="inline-flex items-center gap-1.5 rounded-lg border border-rose-500/30 bg-rose-500/10 px-3 py-1.5 text-xs font-medium text-rose-300 hover:bg-rose-500/20"
              >
                <Trash2 className="h-3.5 w-3.5" />
                Delete
              </button>
            ) : (
              <span />
            )}

            <button
              type="button"
              disabled={props.saving || !props.draftTitle.trim() || !props.draftContent.trim()}
              onClick={props.onSave}
              className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-500 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-indigo-400 disabled:opacity-40"
            >
              <Save className="h-3.5 w-3.5" />
              {props.saving
                ? "Saving..."
                : props.isCreating
                  ? "Save Memory"
                  : "Update Memory"}
            </button>
          </div>
        </div>
      )}
    </div>
  );
}
