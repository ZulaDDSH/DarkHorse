import { useCallback, useEffect, useMemo, useState } from "react";
import type { MemoryEntry, MemoryScope, MemorySearchHit } from "../../lib/types";
import { MemoryHeader } from "./MemoryHeader";
import { MemoryInspector } from "./MemoryInspector";
import { MemoryList } from "./MemoryList";
import type { DisplayedEntry, MemoryViewProps } from "./MemoryTypes";

export type { MemoryViewProps } from "./MemoryTypes";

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

  const loadEntries = useCallback(async () => {
    setLoading(true);
    try {
      const list = await onListMemory(scope);
      setEntries(list);
      setSearchHits(null);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setLoading(false);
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
    const handle = window.setTimeout(() => {
      void onSearchMemory(scope, q)
        .then((hits) => {
          setSearchHits(hits);
        })
        .catch((err) => {
          onNotify(err instanceof Error ? err.message : String(err), true);
        });
    }, 180);
    return () => window.clearTimeout(handle);
  }, [onNotify, onSearchMemory, scope, searchQuery]);

  const displayedEntries: DisplayedEntry[] = useMemo(() => {
    if (searchHits !== null) {
      return searchHits.map((h) => ({ entry: h.entry, snippet: h.snippet, score: h.score }));
    }
    return entries.map((entry) => ({
      entry,
      snippet: null as string | null,
      score: null as number | null,
    }));
  }, [entries, searchHits]);

  const pinnedCount = useMemo(() => entries.filter((e) => e.pinned).length, [entries]);

  const selectedEntry = useMemo(() => {
    if (!selectedId) return null;
    return (
      entries.find((e) => e.id === selectedId) ??
      searchHits?.find((h) => h.entry.id === selectedId)?.entry ??
      null
    );
  }, [entries, searchHits, selectedId]);

  const startInspect = (entry: MemoryEntry) => {
    setIsCreating(false);
    setSelectedId(entry.id);
    setDraftTitle(entry.title);
    setDraftTags(entry.tags.join(", "));
    setDraftContent(entry.content);
    setDraftPinned(entry.pinned);
  };

  const startCreate = () => {
    setSelectedId(null);
    setIsCreating(true);
    setDraftTitle("");
    setDraftTags("");
    setDraftContent("");
    setDraftPinned(false);
  };

  const handleScopeChange = (nextScope: MemoryScope) => {
    setScope(nextScope);
    setSelectedId(null);
    setIsCreating(false);
  };

  const handleSave = async () => {
    const title = draftTitle.trim();
    const content = draftContent.trim();
    if (!title || !content) return;
    setSaving(true);
    try {
      const tags = draftTags
        .split(",")
        .map((t) => t.trim())
        .filter(Boolean);
      const saved = await onSaveMemory({
        id: isCreating ? undefined : (selectedEntry?.id ?? undefined),
        scope,
        title,
        content,
        tags,
        pinned: draftPinned,
      });
      await loadEntries();
      if (saved) {
        setIsCreating(false);
        setSelectedId(saved.id);
      }
      onNotify(isCreating ? `Saved memory "${title}"` : `Updated memory "${title}"`);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setSaving(false);
    }
  };

  const handleDelete = async (entry: MemoryEntry) => {
    try {
      await onDeleteMemory(entry.scope, entry.id);
      if (selectedId === entry.id) {
        setSelectedId(null);
      }
      await loadEntries();
      onNotify(`Deleted memory "${entry.title}"`);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    }
  };

  const handleTogglePin = async (entry: MemoryEntry) => {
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
    }
  };

  return (
    <div className="flex h-full w-full flex-col overflow-hidden">
      <MemoryHeader
        scope={scope}
        onScopeChange={handleScopeChange}
        searchQuery={searchQuery}
        onSearchQueryChange={setSearchQuery}
        pinnedCount={pinnedCount}
        workspacePath={workspacePath}
        loading={loading}
        onRefresh={() => void loadEntries()}
        onCreate={startCreate}
      />

      <div className="grid min-h-0 w-full flex-1 grid-cols-1 gap-5 overflow-hidden p-6 lg:grid-cols-12">
        <MemoryList
          displayedEntries={displayedEntries}
          selectedId={selectedId}
          isCreating={isCreating}
          scope={scope}
          searchQuery={searchQuery}
          onInspect={startInspect}
          onTogglePin={(entry) => void handleTogglePin(entry)}
          onDelete={(entry) => void handleDelete(entry)}
          onCreate={startCreate}
        />
        <MemoryInspector
          isCreating={isCreating}
          selectedEntry={selectedEntry}
          scope={scope}
          draftTitle={draftTitle}
          draftTags={draftTags}
          draftContent={draftContent}
          draftPinned={draftPinned}
          saving={saving}
          onDraftTitleChange={setDraftTitle}
          onDraftTagsChange={setDraftTags}
          onDraftContentChange={setDraftContent}
          onDraftPinnedChange={setDraftPinned}
          onClose={() => {
            setIsCreating(false);
            setSelectedId(null);
          }}
          onSave={() => void handleSave()}
          onDelete={(entry) => void handleDelete(entry)}
        />
      </div>
    </div>
  );
}
