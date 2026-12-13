import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  Brain,
  FolderGit2,
  Globe,
  Pin,
  PinOff,
  Plus,
  RefreshCw,
  Save,
  Search,
  Sparkles,
  Tag,
  Trash2,
  X,
} from "lucide-react";
import type { MemoryEntry, MemoryScope, MemorySearchHit } from "../lib/types";

interface MemoryViewProps {
  workspacePath?: string | null;
  projectId?: string | null;
  onListMemory: (scope: MemoryScope) => Promise<MemoryEntry[]>;
  onSearchMemory: (scope: MemoryScope, query: string) => Promise<MemorySearchHit[]>;
  onSaveMemory: (entry: {
    id?: string;
    scope: MemoryScope;
    title: string;
    content: string;
    tags: string[];
    pinned: boolean;
  }) => Promise<MemoryEntry | null>;
  onDeleteMemory: (scope: MemoryScope, id: string) => Promise<void>;
  onPinMemory: (scope: MemoryScope, id: string, pinned: boolean) => Promise<void>;
  onNotify: (message: string, isError?: boolean) => void;
}

export function MemoryView({
  workspacePath,
  projectId,
  onListMemory,
  onSearchMemory,
  onSaveMemory,
  onDeleteMemory,
  onPinMemory,
  onNotify,
}: MemoryViewProps) {
  const [scope, setScope] = useState<MemoryScope>("project");
  const [entries, setEntries] = useState<MemoryEntry[]>([]);
  const [searchQuery, setSearchQuery] = useState("");
  const [searchHits, setSearchHits] = useState<MemorySearchHit[] | null>(null);
  const [loading, setLoading] = useState(false);

  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [isCreating, setIsCreating] = useState(false);
  const [draftTitle, setDraftTitle] = useState("");
  const [draftTags, setDraftTags] = useState("");
  const [draftContent, setDraftContent] = useState("");
  const [draftPinned, setDraftPinned] = useState(false);
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [pendingDeleteId, setPendingDeleteId] = useState<string | null>(null);
  const searchSeqRef = useRef(0);
  const listSeqRef = useRef(0);
  const draftRevisionRef = useRef(0);
  const editorIdentityRef = useRef<string | null>(null);

  const loadEntries = useCallback(async () => {
    const seq = ++listSeqRef.current;
    setLoading(true);
    setLoadError(null);
    try {
      const list = await onListMemory(scope);
      if (seq !== listSeqRef.current) return;
      setEntries(list);
      setSearchHits(null);
    } catch (err) {
      if (seq !== listSeqRef.current) return;
      const message = err instanceof Error ? err.message : String(err);
      setLoadError(message);
      onNotify(message, true);
    } finally {
      if (seq === listSeqRef.current) setLoading(false);
    }
  }, [onListMemory, onNotify, scope]);

  useEffect(() => {
    void loadEntries();
  }, [loadEntries, projectId]);

  useEffect(() => {
    const q = searchQuery.trim();
    if (!q) {
      setSearchHits(null);
      return;
    }
    const seq = ++searchSeqRef.current;
    const handle = window.setTimeout(() => {
      void onSearchMemory(scope, q)
        .then((hits) => {
          if (seq !== searchSeqRef.current) return;
          setSearchHits(hits);
        })
        .catch((err) => {
          if (seq !== searchSeqRef.current) return;
          onNotify(err instanceof Error ? err.message : String(err), true);
        });
    }, 180);
    return () => {
      window.clearTimeout(handle);
      if (seq === searchSeqRef.current) searchSeqRef.current += 1;
    };
  }, [onNotify, onSearchMemory, scope, searchQuery]);

  const displayedEntries = useMemo(() => {
    if (searchHits !== null) {
      return searchHits.map((h) => ({ entry: h.entry, snippet: h.snippet, score: h.score }));
    }
    return entries.map((entry) => ({ entry, snippet: null as string | null, score: null as number | null }));
  }, [entries, searchHits]);

  const pinnedCount = useMemo(
    () => entries.filter((e) => e.pinned).length,
    [entries],
  );

  const selectedEntry = useMemo(() => {
    if (!selectedId) return null;
    return (
      entries.find((e) => e.id === selectedId) ??
      searchHits?.find((h) => h.entry.id === selectedId)?.entry ??
      null
    );
  }, [entries, searchHits, selectedId]);

  const bumpDraft = () => {
    draftRevisionRef.current += 1;
  };

  const startInspect = (entry: MemoryEntry) => {
    editorIdentityRef.current = entry.id;
    bumpDraft();
    setIsCreating(false);
    setSelectedId(entry.id);
    setDraftTitle(entry.title);
    setDraftTags(entry.tags.join(", "));
    setDraftContent(entry.content);
    setDraftPinned(entry.pinned);
    setSaveError(null);
    if (pendingDeleteId !== entry.id) setPendingDeleteId(null);
  };

  const startCreate = () => {
    editorIdentityRef.current = "new";
    bumpDraft();
    setSelectedId(null);
    setIsCreating(true);
    setDraftTitle("");
    setDraftTags("");
    setDraftContent("");
    setDraftPinned(false);
    setSaveError(null);
    setPendingDeleteId(null);
  };

  const handleSave = async () => {
    const title = draftTitle.trim();
    const content = draftContent.trim();
    if (!title || !content) {
      const message = !title ? "Title is required." : "Content is required.";
      setSaveError(message);
      onNotify(message, true);
      return;
    }
    const savingWasCreating = isCreating;
    const savingEditorId = isCreating ? "new" : (selectedEntry?.id ?? editorIdentityRef.current);
    const savingRevision = draftRevisionRef.current;
    const savingPinned = draftPinned;
    const savingScope = scope;
    setSaving(true);
    setSaveError(null);
    try {
      const tags = draftTags
        .split(",")
        .map((t) => t.trim())
        .filter(Boolean);
      const saved = await onSaveMemory({
        id: savingWasCreating ? undefined : (selectedEntry?.id ?? undefined),
        scope: savingScope,
        title,
        content,
        tags,
        pinned: savingPinned,
      });
      const savedEntry = saved ?? null;
      await loadEntries();
      const stillSameEditor = editorIdentityRef.current === savingEditorId;
      const stillSameDraft = draftRevisionRef.current === savingRevision;
      if (stillSameEditor && stillSameDraft) {
        if (savedEntry) {
          editorIdentityRef.current = savedEntry.id;
          setIsCreating(false);
          setSelectedId(savedEntry.id);
          setDraftTitle(savedEntry.title);
          setDraftTags((savedEntry.tags ?? []).join(", "));
          setDraftContent(savedEntry.content);
          setDraftPinned(Boolean(savedEntry.pinned));
        } else if (!savingWasCreating) {
          setDraftTitle(title);
          setDraftContent(content);
          setDraftPinned(savingPinned);
        }
        setPendingDeleteId(null);
      } else if (stillSameEditor && savedEntry && savingWasCreating) {
        setSelectedId((prev) => prev ?? savedEntry.id);
      }
      onNotify(savingWasCreating ? `Saved memory "${title}"` : `Updated memory "${title}"`);
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      setSaveError(message);
      onNotify(message, true);
    } finally {
      setSaving(false);
    }
  };

  const handleDelete = async (entry: MemoryEntry) => {
    if (pendingDeleteId !== entry.id) {
      setPendingDeleteId(entry.id);
      onNotify(`Click Delete again to confirm deleting "${entry.title}"`);
      return;
    }
    setBusyId(entry.id);
    try {
      await onDeleteMemory(entry.scope, entry.id);
      setPendingDeleteId((prev) => (prev === entry.id ? null : prev));
      if (editorIdentityRef.current === entry.id) {
        editorIdentityRef.current = null;
        bumpDraft();
        setSelectedId(null);
        setIsCreating(false);
      }
      await loadEntries();
      onNotify(`Deleted memory "${entry.title}"`);
    } catch (err) {
      setPendingDeleteId((prev) => (prev === entry.id ? null : prev));
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setBusyId((prev) => (prev === entry.id ? null : prev));
    }
  };

  const handleTogglePin = async (entry: MemoryEntry) => {
    setBusyId(entry.id);
    try {
      await onPinMemory(entry.scope, entry.id, !entry.pinned);
      if (selectedId === entry.id) {
        setDraftPinned(!entry.pinned);
      }
      await loadEntries();
      onNotify(
        !entry.pinned
          ? `Pinned "${entry.title}" to static prompt prefix`
          : `Unpinned "${entry.title}"`,
      );
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setBusyId(null);
    }
  };

  return (
    <div className="flex h-full w-full flex-col overflow-hidden">
      <div className="w-full border-b border-white/[0.07] bg-[#0e1016] px-6 py-4">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex items-center gap-2.5">
            <Brain className="h-4 w-4 text-violet-400" />
            <div>
              <h2 className="text-sm font-semibold text-white">Transparent Memory Store</h2>
              <p className="text-xs text-slate-400">
                Inspect, edit, pin, or delete every Markdown memory. Only{" "}
                <span className="font-medium text-amber-300">Pinned</span> entries enter the
                static system-prompt prefix (prompt-cache safe).
              </p>
            </div>
          </div>

          <div className="flex shrink-0 items-center gap-2">
            <button
              type="button"
              disabled={loading}
              onClick={() => void loadEntries()}
              className="inline-flex items-center gap-1.5 rounded-lg border border-white/[0.1] bg-[#141720] px-3 py-1.5 text-xs font-medium text-slate-300 transition hover:bg-[#1b1f2b] hover:text-white disabled:opacity-50"
            >
              <RefreshCw className={`h-3.5 w-3.5 ${loading ? "animate-spin" : ""}`} />
              Refresh
            </button>
            <button
              type="button"
              onClick={startCreate}
              className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-500 px-3 py-1.5 text-xs font-semibold text-white transition hover:bg-indigo-400"
            >
              <Plus className="h-3.5 w-3.5" />
              New Memory
            </button>
          </div>
        </div>

        <div className="mt-3 flex flex-wrap items-center justify-between gap-3">
          <div className="inline-flex shrink-0 rounded-lg border border-white/[0.08] bg-[#141720] p-0.5">
            <button
              type="button"
              onClick={() => {
                editorIdentityRef.current = null;
                bumpDraft();
                setScope("project");
                setSelectedId(null);
                setIsCreating(false);
                setSaveError(null);
                setPendingDeleteId(null);
              }}
              className={`inline-flex items-center gap-1.5 rounded-md px-3 py-1.5 text-xs font-medium transition ${
                scope === "project"
                  ? "bg-[#22252d] text-white"
                  : "text-slate-400 hover:text-slate-200"
              }`}
            >
              <FolderGit2 className="h-3.5 w-3.5 text-sky-400" />
              Project Scope
              <span className="font-mono text-[10px] text-slate-500">
                .darkhorse/memory/
              </span>
            </button>
            <button
              type="button"
              onClick={() => {
                editorIdentityRef.current = null;
                bumpDraft();
                setScope("global");
                setSelectedId(null);
                setIsCreating(false);
                setSaveError(null);
                setPendingDeleteId(null);
              }}
              className={`inline-flex items-center gap-1.5 rounded-md px-3 py-1.5 text-xs font-medium transition ${
                scope === "global"
                  ? "bg-[#22252d] text-white"
                  : "text-slate-400 hover:text-slate-200"
              }`}
            >
              <Globe className="h-3.5 w-3.5 text-violet-400" />
              Global Scope
              <span className="font-mono text-[10px] text-slate-500">
                ~/.darkhorse/memory/
              </span>
            </button>
          </div>

          <div className="flex min-w-0 flex-1 items-center gap-3">
            <div className="relative min-w-0 flex-1">
              <Search className="pointer-events-none absolute left-3 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-slate-400" />
              <input
                type="text"
                value={searchQuery}
                onChange={(e) => setSearchQuery(e.target.value)}
                placeholder={`FTS5 search ${scope} memories by title, tags, or content...`}
                className="w-full rounded-lg border border-white/[0.1] bg-[#141720] py-1.5 pr-8 pl-8 text-xs text-white outline-none placeholder:text-slate-500 focus:border-indigo-500"
              />
              {searchQuery && (
                <button
                  type="button"
                  onClick={() => setSearchQuery("")}
                  className="absolute right-2 top-1/2 -translate-y-1/2 rounded p-0.5 text-slate-400 hover:text-white"
                >
                  <X className="h-3.5 w-3.5" />
                </button>
              )}
            </div>

            <div className="flex shrink-0 items-center gap-2 text-xs">
              <span className="inline-flex items-center gap-1 rounded-full border border-amber-500/30 bg-amber-500/10 px-2.5 py-1 text-[11px] font-medium text-amber-300">
                <Sparkles className="h-3 w-3" />
                {pinnedCount} Pinned in Static Prefix
              </span>
              {scope === "project" && workspacePath && (
                <span className="hidden truncate font-mono text-[11px] text-slate-500 xl:inline">
                  {workspacePath}
                </span>
              )}
            </div>
          </div>
        </div>
      </div>

      {loadError && (
        <div role="alert" className="flex w-full items-center justify-between gap-3 border-b border-rose-500/30 bg-rose-500/10 px-6 py-2 text-xs text-rose-200">
          <span className="min-w-0 truncate">Failed to load {scope} memories: {loadError}</span>
          <button type="button" onClick={() => void loadEntries()} className="shrink-0 rounded-md border border-rose-400/40 px-2 py-1 font-medium hover:bg-rose-500/20">Retry</button>
        </div>
      )}
      <div className="grid min-h-0 w-full flex-1 grid-cols-1 gap-5 overflow-hidden p-6 lg:grid-cols-12">
        <div className="flex min-h-0 flex-col overflow-y-auto lg:col-span-7 xl:col-span-8">
          {displayedEntries.length === 0 ? (
            <div className="studio-card flex w-full flex-col items-center justify-center p-12 text-center">
              <Brain className="h-8 w-8 text-slate-600" />
              <p className="mt-3 text-sm font-medium text-slate-200">
                {loading ? `Loading ${scope} memories…` : searchQuery ? `No ${scope} memories match "${searchQuery}"` : `No ${scope} memories stored yet`}
              </p>
              <p className="mt-1 text-xs text-slate-400">
                Memories are stored as plain Markdown files with YAML frontmatter and indexed via
                SQLite FTS5. Nothing is hidden.
              </p>
              {searchQuery ? (
                <button type="button" onClick={() => setSearchQuery("")} className="mt-4 inline-flex items-center gap-1.5 rounded-lg border border-white/[0.1] bg-[#141720] px-3.5 py-2 text-xs font-medium text-slate-200 hover:bg-[#1b1f2b]">Clear Search</button>
              ) : (
                <button
                  type="button"
                  onClick={startCreate}
                  className="mt-4 inline-flex items-center gap-1.5 rounded-lg bg-indigo-500 px-3.5 py-2 text-xs font-semibold text-white hover:bg-indigo-400"
                >
                  <Plus className="h-3.5 w-3.5" />
                  Create First Memory
                </button>
              )}
            </div>
          ) : (
            <div className="w-full divide-y divide-[#2D313A]/70 rounded-lg border border-[#2D313A] bg-[#141518]">
              {displayedEntries.map(({ entry, snippet, score }) => {
                const isSelected = selectedId === entry.id && !isCreating;
                return (
                  <div
                    key={entry.id}
                    onClick={() => startInspect(entry)}
                    className={`group flex cursor-pointer items-center justify-between gap-3 px-3.5 py-2.5 transition ${
                      isSelected
                        ? "bg-indigo-500/15"
                        : "hover:bg-[#202329]"
                    }`}
                  >
                    <div className="min-w-0 flex-1 pr-1">
                      <div className="flex min-w-0 items-center gap-2">
                        <h3 className="truncate text-[13px] font-medium text-[#ECEEF2]">
                          {entry.title}
                        </h3>
                        {entry.pinned && (
                          <span
                            title="Included in the static system-prompt prefix (prompt-cache safe)"
                            className="inline-flex shrink-0 items-center gap-1 rounded-full border border-amber-500/35 bg-amber-500/15 px-1.5 py-0.5 text-[10px] font-medium text-amber-300"
                          >
                            <Pin className="h-2.5 w-2.5" />
                            Pinned
                          </span>
                        )}
                        {score !== null && (
                          <span className="shrink-0 rounded bg-[#262A32] px-1.5 py-0.5 font-mono text-[10px] text-[#9AA2B1]">
                            {score.toFixed(2)}
                          </span>
                        )}
                        {entry.tags.slice(0, 3).map((tag) => (
                          <span
                            key={tag}
                            className="hidden shrink-0 items-center gap-0.5 rounded bg-[#262A32] px-1.5 py-0.5 font-mono text-[10px] text-[#9AA2B1] sm:inline-flex"
                          >
                            <Tag className="h-2.5 w-2.5" />
                            {tag}
                          </span>
                        ))}
                      </div>
                      <p className="mt-0.5 truncate text-[12px] text-[#9AA2B1]">
                        {snippet || entry.content}
                      </p>
                    </div>

                    <div className="flex shrink-0 items-center gap-1">
                      <button
                        type="button"
                        disabled={busyId === entry.id}
                        onClick={(e) => {
                          e.stopPropagation();
                          void handleTogglePin(entry);
                        }}
                        title={
                          entry.pinned
                            ? "Unpin from static system-prompt prefix"
                            : "Pin to static system-prompt prefix"
                        }
                        className={`rounded-md p-1.5 transition ${
                          entry.pinned
                            ? "bg-amber-500/15 text-amber-300 hover:bg-amber-500/25"
                            : "text-[#9AA2B1] hover:bg-[#262A32] hover:text-[#ECEEF2]"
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
                        disabled={busyId === entry.id}
                        onClick={(e) => {
                          e.stopPropagation();
                          void handleDelete(entry);
                        }}
                        title={pendingDeleteId === entry.id ? "Click again to confirm delete" : "Delete memory"}
                        className={`rounded-md p-1.5 transition disabled:opacity-50 ${pendingDeleteId === entry.id ? "bg-rose-500/25 text-rose-200" : "text-[#9AA2B1] hover:bg-rose-500/15 hover:text-rose-300"}`}
                      >
                        <Trash2 className="h-3.5 w-3.5" />
                      </button>
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>

        <div className="studio-card flex min-h-0 flex-col overflow-hidden lg:col-span-5 xl:col-span-4">
          {!isCreating && !selectedEntry ? (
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
                    {isCreating ? `New ${scope} Memory` : "Inspect & Edit Memory"}
                  </h3>
                  {selectedEntry && !isCreating && (
                    <p className="mt-0.5 font-mono text-[10px] text-slate-500">
                      id: {selectedEntry.id}
                    </p>
                  )}
                </div>
                <button
                  type="button"
                  onClick={() => {
                    editorIdentityRef.current = null;
                    bumpDraft();
                    setIsCreating(false);
                    setSelectedId(null);
                    setSaveError(null);
                    setPendingDeleteId(null);
                  }}
                  className="rounded p-1 text-slate-400 hover:bg-white/[0.08] hover:text-white"
                >
                  <X className="h-4 w-4" />
                </button>
              </div>

              {saveError && (
                <div role="alert" className="border-b border-rose-500/30 bg-rose-500/10 px-4 py-2 text-[11px] text-rose-200">
                  {saveError}
                </div>
              )}
              <div className="flex-1 space-y-3 overflow-y-auto p-4 text-xs">
                <div>
                  <label className="mb-1 block text-[11px] font-medium text-slate-400">
                    Title
                  </label>
                  <input
                    type="text"
                    value={draftTitle}
                    onChange={(e) => setDraftTitle(e.target.value)}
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
                    value={draftTags}
                    onChange={(e) => setDraftTags(e.target.value)}
                    placeholder="rust, architecture, ci"
                    className="w-full rounded-lg border border-white/[0.1] bg-[#0b0c10] px-3 py-2 font-mono text-xs text-white outline-none focus:border-indigo-500"
                  />
                </div>

                <label className="flex cursor-pointer items-start gap-2.5 rounded-lg border border-amber-500/20 bg-amber-500/[0.06] p-3">
                  <input
                    type="checkbox"
                    checked={draftPinned}
                    onChange={(e) => setDraftPinned(e.target.checked)}
                    className="mt-0.5 rounded border-white/20 bg-[#0b0c10] text-amber-400"
                  />
                  <div>
                    <div className="font-medium text-amber-200">
                      Pin to Static System-Prompt Prefix
                    </div>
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
                    value={draftContent}
                    onChange={(e) => setDraftContent(e.target.value)}
                    placeholder="Write clear, human-readable Markdown notes..."
                    className="w-full flex-1 resize-y rounded-lg border border-white/[0.1] bg-[#0b0c10] p-3 font-mono text-xs text-slate-100 outline-none focus:border-indigo-500"
                  />
                </div>
              </div>

              <div className="flex items-center justify-between gap-2 border-t border-white/[0.07] bg-[#101218] px-4 py-3">
                {selectedEntry && !isCreating ? (
                  <button
                    type="button"
                    disabled={busyId === selectedEntry.id || saving}
                    onClick={() => void handleDelete(selectedEntry)}
                    className="inline-flex items-center gap-1.5 rounded-lg border border-rose-500/30 bg-rose-500/10 px-3 py-1.5 text-xs font-medium text-rose-300 hover:bg-rose-500/20 disabled:opacity-50"
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                    {pendingDeleteId === selectedEntry.id ? "Confirm Delete" : "Delete"}
                  </button>
                ) : (
                  <span />
                )}

                <button
                  type="button"
                  disabled={saving}
                  onClick={() => void handleSave()}
                  title={!draftTitle.trim() || !draftContent.trim() ? "Title and content are required" : undefined}
                  className="inline-flex shrink-0 items-center gap-1.5 rounded-lg bg-indigo-500 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-indigo-400 disabled:opacity-40"
                >
                  <Save className="h-3.5 w-3.5" />
                  {saving ? "Saving..." : isCreating ? "Save Memory" : "Update Memory"}
                </button>
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
