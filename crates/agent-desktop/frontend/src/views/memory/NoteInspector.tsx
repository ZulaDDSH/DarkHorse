import { useEffect, useState } from "react";
import {
  ArrowUpRight,
  Link2,
  MessageSquarePlus,
  Pin,
  PinOff,
  Save,
  Trash2,
  X,
} from "lucide-react";
import type { MemoryEntry, MemoryKind, MemoryScope } from "../../lib/types";

interface NoteInspectorProps {
  entry: MemoryEntry | null;
  isCreating: boolean;
  defaultScope: MemoryScope;
  projectId?: string | null;
  allEntries: MemoryEntry[];
  onClose: () => void;
  onSelectNote: (noteId: string) => void;
  onSave: (payload: {
    id?: string;
    scope: MemoryScope;
    title: string;
    content: string;
    tags: string[];
    pinned: boolean;
    kind: MemoryKind;
    topic?: string | null;
    links?: string[];
    supersedes?: string | null;
  }) => Promise<void>;
  onDelete: (entry: MemoryEntry) => Promise<void>;
  onTogglePin: (entry: MemoryEntry) => Promise<void>;
  onPullIntoThread?: (entry: MemoryEntry) => void;
  onOpenSourceThread?: (threadId: string) => void;
}

const KINDS: MemoryKind[] = ["note", "decision", "voice", "session_distill", "commitment"];

export function NoteInspector({
  entry,
  isCreating,
  defaultScope,
  allEntries,
  onClose,
  onSelectNote,
  onSave,
  onDelete,
  onTogglePin,
  onPullIntoThread,
  onOpenSourceThread,
}: NoteInspectorProps) {
  const [title, setTitle] = useState("");
  const [content, setContent] = useState("");
  const [tags, setTags] = useState("");
  const [topic, setTopic] = useState("");
  const [kind, setKind] = useState<MemoryKind>("note");
  const [pinned, setPinned] = useState(false);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    if (isCreating) {
      setTitle("");
      setContent("");
      setTags("");
      setTopic("");
      setKind("note");
      setPinned(false);
    } else if (entry) {
      setTitle(entry.title);
      setContent(entry.content);
      setTags(entry.tags.join(", "));
      setTopic(entry.topic ?? "");
      setKind(entry.kind ?? "note");
      setPinned(entry.pinned);
    }
  }, [entry, isCreating]);

  if (!entry && !isCreating) return null;

  const entryMap = new Map(allEntries.map((e) => [e.id, e]));
  const linkedNotes = (entry?.links ?? [])
    .map((id) => entryMap.get(id))
    .filter((n): n is MemoryEntry => Boolean(n));
  const supersededNote = entry?.supersedes ? entryMap.get(entry.supersedes) ?? null : null;

  const handleSave = async () => {
    const cleanTitle = title.trim();
    const cleanContent = content.trim();
    if (!cleanTitle || !cleanContent) return;
    setSaving(true);
    try {
      await onSave({
        id: isCreating ? undefined : entry?.id,
        scope: entry?.scope ?? defaultScope,
        title: cleanTitle,
        content: cleanContent,
        tags: tags
          .split(",")
          .map((t) => t.trim())
          .filter(Boolean),
        pinned,
        kind,
        topic: topic.trim() || null,
        links: entry?.links ?? [],
        supersedes: entry?.supersedes ?? null,
      });
    } finally {
      setSaving(false);
    }
  };

  return (
    <aside className="flex h-full w-full max-w-[420px] shrink-0 flex-col border-l border-white/[0.08] bg-[#16181E]">
      <div className="flex items-center justify-between border-b border-white/[0.07] px-4 py-3">
        <div>
          <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-200">
            {isCreating ? "New Note" : "Note Inspector"}
          </h3>
          {entry && <p className="font-mono text-[10px] text-slate-500">{entry.id}</p>}
        </div>
        <button
          type="button"
          onClick={onClose}
          className="rounded p-1 text-slate-400 hover:bg-white/[0.06] hover:text-white"
        >
          <X className="h-4 w-4" />
        </button>
      </div>

      <div className="flex-1 space-y-3 overflow-y-auto p-4 text-xs">
        {entry && !isCreating && (
          <div className="flex flex-wrap gap-2">
            {onPullIntoThread && (
              <button
                type="button"
                onClick={() => onPullIntoThread(entry)}
                className="inline-flex items-center gap-1.5 rounded-lg border border-indigo-400/35 bg-indigo-500/15 px-2.5 py-1.5 text-[11px] font-medium text-indigo-200 transition hover:bg-indigo-500/25"
              >
                <MessageSquarePlus className="h-3.5 w-3.5" />
                Pull into Active Thread
              </button>
            )}
            {entry.source_thread_id && onOpenSourceThread && (
              <button
                type="button"
                onClick={() => onOpenSourceThread(entry.source_thread_id!)}
                className="inline-flex items-center gap-1.5 rounded-lg border border-white/[0.1] bg-[#20232B] px-2.5 py-1.5 text-[11px] font-medium text-slate-200 transition hover:bg-[#272B35]"
              >
                <ArrowUpRight className="h-3.5 w-3.5" />
                Open Source Thread
              </button>
            )}
          </div>
        )}

        <div>
          <label className="mb-1 block text-[11px] text-slate-400">Title</label>
          <input
            type="text"
            value={title}
            onChange={(e) => setTitle(e.target.value)}
            placeholder="Note title..."
            className="w-full rounded-lg border border-white/[0.1] bg-[#101217] px-3 py-1.5 text-xs text-white outline-none focus:border-indigo-500"
          />
        </div>

        <div className="grid grid-cols-2 gap-2">
          <div>
            <label className="mb-1 block text-[11px] text-slate-400">Kind</label>
            <select
              value={kind}
              onChange={(e) => setKind(e.target.value as MemoryKind)}
              className="w-full rounded-lg border border-white/[0.1] bg-[#101217] px-2.5 py-1.5 text-xs text-white outline-none focus:border-indigo-500"
            >
              {KINDS.map((k) => (
                <option key={k} value={k}>
                  {k}
                </option>
              ))}
            </select>
          </div>
          <div>
            <label className="mb-1 block text-[11px] text-slate-400">Topic</label>
            <input
              type="text"
              value={topic}
              onChange={(e) => setTopic(e.target.value)}
              placeholder="e.g. architecture"
              className="w-full rounded-lg border border-white/[0.1] bg-[#101217] px-2.5 py-1.5 text-xs text-white outline-none focus:border-indigo-500"
            />
          </div>
        </div>

        <div>
          <label className="mb-1 block text-[11px] text-slate-400">Tags (comma separated)</label>
          <input
            type="text"
            value={tags}
            onChange={(e) => setTags(e.target.value)}
            placeholder="rust, memory, graph"
            className="w-full rounded-lg border border-white/[0.1] bg-[#101217] px-3 py-1.5 text-xs text-white outline-none focus:border-indigo-500"
          />
        </div>

        <div>
          <label className="mb-1 block text-[11px] text-slate-400">Markdown Body</label>
          <textarea
            rows={10}
            value={content}
            onChange={(e) => setContent(e.target.value)}
            placeholder="Write Markdown notes, [[note-id]] links, or `- [ ]` commitments..."
            className="w-full rounded-lg border border-white/[0.1] bg-[#101217] p-3 font-mono text-xs text-slate-200 outline-none focus:border-indigo-500"
          />
        </div>

        <label className="flex items-center gap-2 text-xs text-slate-300">
          <input
            type="checkbox"
            checked={pinned}
            onChange={(e) => setPinned(e.target.checked)}
            className="rounded border-white/20 bg-[#101217]"
          />
          Pin to static system-prompt prefix
        </label>

        {(linkedNotes.length > 0 || supersededNote) && (
          <div className="space-y-2 border-t border-white/[0.07] pt-3">
            {supersededNote && (
              <div>
                <p className="mb-1 text-[11px] text-amber-300">Supersedes</p>
                <button
                  type="button"
                  onClick={() => onSelectNote(supersededNote.id)}
                  className="inline-flex items-center gap-1.5 rounded-md border border-amber-500/30 bg-amber-500/10 px-2 py-1 text-[11px] text-amber-200 hover:bg-amber-500/20"
                >
                  <Link2 className="h-3 w-3" />
                  {supersededNote.title}
                </button>
              </div>
            )}
            {linkedNotes.length > 0 && (
              <div>
                <p className="mb-1 text-[11px] text-slate-400">Linked Notes</p>
                <div className="flex flex-wrap gap-1.5">
                  {linkedNotes.map((ln) => (
                    <button
                      key={ln.id}
                      type="button"
                      onClick={() => onSelectNote(ln.id)}
                      className="inline-flex items-center gap-1 rounded-md border border-white/[0.1] bg-[#20232B] px-2 py-1 text-[11px] text-slate-200 hover:border-indigo-400/50"
                    >
                      <Link2 className="h-3 w-3 text-indigo-400" />
                      {ln.title}
                    </button>
                  ))}
                </div>
              </div>
            )}
          </div>
        )}
      </div>

      <div className="flex items-center justify-between gap-2 border-t border-white/[0.07] px-4 py-3">
        <div className="flex items-center gap-1">
          {entry && !isCreating && (
            <>
              <button
                type="button"
                onClick={() => void onTogglePin(entry)}
                className="rounded-lg border border-white/[0.1] p-1.5 text-slate-300 hover:bg-white/[0.06] hover:text-amber-300"
                title={entry.pinned ? "Unpin" : "Pin"}
              >
                {entry.pinned ? <PinOff className="h-3.5 w-3.5" /> : <Pin className="h-3.5 w-3.5" />}
              </button>
              <button
                type="button"
                onClick={() => void onDelete(entry)}
                className="rounded-lg border border-white/[0.1] p-1.5 text-slate-300 hover:bg-rose-500/15 hover:text-rose-300"
                title="Delete note"
              >
                <Trash2 className="h-3.5 w-3.5" />
              </button>
            </>
          )}
        </div>
        <button
          type="button"
          disabled={saving || !title.trim() || !content.trim()}
          onClick={() => void handleSave()}
          className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-500 px-3 py-1.5 text-xs font-semibold text-white transition hover:bg-indigo-400 disabled:opacity-50"
        >
          <Save className="h-3.5 w-3.5" />
          {saving ? "Saving..." : isCreating ? "Create Note" : "Save Changes"}
        </button>
      </div>
    </aside>
  );
}
