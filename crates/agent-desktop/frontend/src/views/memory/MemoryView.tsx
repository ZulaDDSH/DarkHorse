import { useCallback, useEffect, useMemo, useState } from "react";
import {
  Brain,
  FolderTree,
  GitCommitHorizontal,
  Orbit,
  Plus,
  RefreshCw,
  Sparkles,
  Sun,
} from "lucide-react";
import type {
  GraphSnapshot,
  MemoryAskResult,
  MemoryEntry,
  MemoryKind,
  MemoryOrganizeResult,
  MemoryScope,
  MemorySearchHit,
  MemoryVoiceIngestResult,
} from "../../lib/types";
import { AskBrainBar } from "./AskBrainBar";
import { ConstellationCanvas } from "./ConstellationCanvas";
import type { LayoutMode } from "./layouts";
import { NoteInspector } from "./NoteInspector";
import { OrganizeDrawer } from "./OrganizeDrawer";
import { VoiceCaptureButton } from "./VoiceCaptureButton";

export interface MemoryViewProps {
  workspacePath?: string | null;
  projectId?: string | null;
  initialSelectedNoteId?: string | null;
  onListMemory: (scope: MemoryScope) => Promise<MemoryEntry[]>;
  onSearchMemory: (scope: MemoryScope, query: string) => Promise<MemorySearchHit[]>;
  onSaveMemory: (entry: {
    id?: string;
    scope: MemoryScope;
    title: string;
    content: string;
    tags: string[];
    pinned: boolean;
    kind?: MemoryKind;
    topic?: string | null;
    links?: string[];
    supersedes?: string | null;
  }) => Promise<MemoryEntry | null>;
  onDeleteMemory: (scope: MemoryScope, id: string) => Promise<void>;
  onPinMemory: (scope: MemoryScope, id: string, pinned: boolean) => Promise<void>;
  onFetchGraph: (projectId?: string | null) => Promise<GraphSnapshot>;
  onAskBrain: (question: string, projectId?: string | null) => Promise<MemoryAskResult>;
  onOrganize: (params: {
    apply?: boolean;
    undo_snapshot_id?: string | null;
    project_id?: string | null;
  }) => Promise<MemoryOrganizeResult>;
  onIngestVoice: (params: {
    audio_base64: string;
    mime_type: string;
    project_id?: string | null;
  }) => Promise<MemoryVoiceIngestResult>;
  onPullIntoThread?: (entry: MemoryEntry) => void;
  onOpenSourceThread?: (threadId: string) => void;
  onNotify: (message: string, isError?: boolean) => void;
}

const LAYOUT_MODES: { id: LayoutMode; label: string; icon: typeof Orbit }[] = [
  { id: "clusters", label: "Clusters", icon: Orbit },
  { id: "folders", label: "Folders", icon: FolderTree },
  { id: "timeline", label: "Timeline", icon: GitCommitHorizontal },
  { id: "wheel", label: "Wheel", icon: Sun },
];

export function MemoryView({
  projectId,
  initialSelectedNoteId,
  onListMemory,
  onSearchMemory,
  onSaveMemory,
  onDeleteMemory,
  onPinMemory,
  onFetchGraph,
  onAskBrain,
  onOrganize,
  onIngestVoice,
  onPullIntoThread,
  onOpenSourceThread,
  onNotify,
}: MemoryViewProps) {
  const [layoutMode, setLayoutMode] = useState<LayoutMode>("clusters");
  const [snapshot, setSnapshot] = useState<GraphSnapshot>({ nodes: [], edges: [], projects: [] });
  const [entries, setEntries] = useState<MemoryEntry[]>([]);
  const [loading, setLoading] = useState(false);

  const [query, setQuery] = useState("");
  const [askMode, setAskMode] = useState(false);
  const [asking, setAsking] = useState(false);
  const [askResult, setAskResult] = useState<MemoryAskResult | null>(null);
  const [searchHitIds, setSearchHitIds] = useState<Set<string>>(new Set());

  const [selectedNoteId, setSelectedNoteId] = useState<string | null>(initialSelectedNoteId ?? null);
  const [isCreating, setIsCreating] = useState(false);

  const [organizeOpen, setOrganizeOpen] = useState(false);
  const [organizing, setOrganizing] = useState(false);
  const [organizeResult, setOrganizeResult] = useState<MemoryOrganizeResult | null>(null);
  const [lastRollbackId, setLastRollbackId] = useState<string | null>(null);

  useEffect(() => {
    if (initialSelectedNoteId) {
      setSelectedNoteId(initialSelectedNoteId);
      setIsCreating(false);
    }
  }, [initialSelectedNoteId]);

  const refreshAll = useCallback(async () => {
    setLoading(true);
    try {
      const [graph, projList, globList] = await Promise.all([
        onFetchGraph(null),
        onListMemory("project").catch(() => [] as MemoryEntry[]),
        onListMemory("global").catch(() => [] as MemoryEntry[]),
      ]);
      setSnapshot(graph);
      const merged = new Map<string, MemoryEntry>();
      for (const e of [...projList, ...globList]) merged.set(e.id, e);
      setEntries(Array.from(merged.values()));
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setLoading(false);
    }
  }, [onFetchGraph, onListMemory, onNotify]);

  useEffect(() => {
    void refreshAll();
  }, [refreshAll, projectId]);

  useEffect(() => {
    if (askMode) {
      setSearchHitIds(new Set());
      return;
    }
    const q = query.trim();
    if (!q) {
      setSearchHitIds(new Set());
      return;
    }
    const timer = window.setTimeout(() => {
      void Promise.all([
        onSearchMemory("project", q).catch(() => [] as MemorySearchHit[]),
        onSearchMemory("global", q).catch(() => [] as MemorySearchHit[]),
      ]).then(([pHits, gHits]) => {
        setSearchHitIds(new Set([...pHits, ...gHits].map((h) => h.entry.id)));
      });
    }, 120);
    return () => window.clearTimeout(timer);
  }, [askMode, onSearchMemory, query]);

  const highlightedNoteIds = useMemo(() => {
    const ids = new Set<string>(searchHitIds);
    if (askResult) {
      for (const c of askResult.citations) ids.add(c.note_id);
    }
    return ids;
  }, [askResult, searchHitIds]);

  const selectedEntry = useMemo(
    () => (selectedNoteId ? entries.find((e) => e.id === selectedNoteId) ?? null : null),
    [entries, selectedNoteId],
  );

  const handleAsk = async (question: string) => {
    setAsking(true);
    try {
      const res = await onAskBrain(question, null);
      setAskResult(res);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setAsking(false);
    }
  };

  const handleOpenOrganize = async () => {
    setOrganizeOpen(true);
    setSelectedNoteId(null);
    setIsCreating(false);
    setOrganizing(true);
    try {
      const res = await onOrganize({ apply: false, project_id: null });
      setOrganizeResult(res);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setOrganizing(false);
    }
  };

  const handleApplyOrganize = async () => {
    setOrganizing(true);
    try {
      const res = await onOrganize({ apply: true, project_id: null });
      setOrganizeResult(res);
      if (res.rollback_snapshot_id) setLastRollbackId(res.rollback_snapshot_id);
      await refreshAll();
      onNotify(`Organized ${res.suggestions.length} note(s)`);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setOrganizing(false);
    }
  };

  const handleUndoOrganize = async (snapshotId: string) => {
    setOrganizing(true);
    try {
      const res = await onOrganize({ undo_snapshot_id: snapshotId });
      setLastRollbackId(null);
      await refreshAll();
      onNotify(`Reverted ${res.undone_notes} note(s)`);
      const nextDry = await onOrganize({ apply: false });
      setOrganizeResult(nextDry);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setOrganizing(false);
    }
  };

  return (
    <div className="flex h-full w-full flex-col overflow-hidden bg-[#141518]">
      <header className="flex w-full flex-wrap items-center gap-3 border-b border-white/[0.07] bg-[#121317] px-4 py-2.5">
        <div className="flex items-center gap-2">
          <Brain className="h-4 w-4 text-indigo-400" />
          <span className="text-xs font-semibold text-white">Second Brain</span>
          <span className="rounded bg-white/[0.06] px-1.5 py-0.5 font-mono text-[10px] text-slate-400">
            {snapshot.nodes.length} notes
          </span>
        </div>

        <AskBrainBar
          query={query}
          onQueryChange={setQuery}
          askMode={askMode}
          onToggleAskMode={setAskMode}
          asking={asking}
          askResult={askResult}
          onAsk={handleAsk}
          onClearAsk={() => setAskResult(null)}
          onClickCitation={(noteId) => {
            setOrganizeOpen(false);
            setIsCreating(false);
            setSelectedNoteId(noteId);
          }}
        />

        <div className="inline-flex rounded-lg border border-white/[0.08] bg-[#191B21] p-0.5">
          {LAYOUT_MODES.map((m) => {
            const Icon = m.icon;
            return (
              <button
                key={m.id}
                type="button"
                onClick={() => setLayoutMode(m.id)}
                className={`inline-flex items-center gap-1 rounded-md px-2.5 py-1 text-[11px] font-medium transition ${
                  layoutMode === m.id
                    ? "bg-[#272B36] text-white"
                    : "text-slate-400 hover:text-slate-200"
                }`}
              >
                <Icon className="h-3 w-3" />
                {m.label}
              </button>
            );
          })}
        </div>

        <div className="flex items-center gap-1.5">
          <VoiceCaptureButton
            projectId={projectId}
            onIngestVoice={onIngestVoice}
            onCaptured={(res) => {
              void refreshAll();
              setSelectedNoteId(res.note.id);
              onNotify(`Saved voice note "${res.note.title}"`);
            }}
          />
          <button
            type="button"
            onClick={() => void handleOpenOrganize()}
            className="inline-flex items-center gap-1.5 rounded-lg border border-white/[0.1] bg-[#191B21] px-2.5 py-1.5 text-xs font-medium text-slate-200 transition hover:bg-[#232732]"
          >
            <Sparkles className="h-3.5 w-3.5 text-indigo-400" />
            Organize
          </button>
          <button
            type="button"
            onClick={() => {
              setOrganizeOpen(false);
              setSelectedNoteId(null);
              setIsCreating(true);
            }}
            className="inline-flex items-center gap-1 rounded-lg bg-indigo-500 px-2.5 py-1.5 text-xs font-semibold text-white hover:bg-indigo-400"
          >
            <Plus className="h-3.5 w-3.5" />
            Note
          </button>
          <button
            type="button"
            onClick={() => void refreshAll()}
            className="rounded-lg border border-white/[0.1] bg-[#191B21] p-1.5 text-slate-300 hover:text-white"
            title="Refresh graph"
          >
            <RefreshCw className={`h-3.5 w-3.5 ${loading ? "animate-spin" : ""}`} />
          </button>
        </div>
      </header>

      <div className="flex min-h-0 w-full flex-1 overflow-hidden">
        <div className="min-w-0 flex-1">
          <ConstellationCanvas
            snapshot={snapshot}
            mode={layoutMode}
            selectedNoteId={selectedNoteId}
            highlightedNoteIds={highlightedNoteIds}
            onSelectNote={(noteId) => {
              setOrganizeOpen(false);
              setIsCreating(false);
              setSelectedNoteId(noteId);
            }}
          />
        </div>

        <NoteInspector
          entry={selectedEntry}
          isCreating={isCreating}
          defaultScope={projectId ? "project" : "global"}
          projectId={projectId}
          allEntries={entries}
          onClose={() => {
            setSelectedNoteId(null);
            setIsCreating(false);
          }}
          onSelectNote={(noteId) => {
            setIsCreating(false);
            setSelectedNoteId(noteId);
          }}
          onSave={async (payload) => {
            const saved = await onSaveMemory(payload);
            await refreshAll();
            if (saved) {
              setIsCreating(false);
              setSelectedNoteId(saved.id);
            }
            onNotify(isCreating ? `Created "${payload.title}"` : `Updated "${payload.title}"`);
          }}
          onDelete={async (entry) => {
            await onDeleteMemory(entry.scope, entry.id);
            setSelectedNoteId(null);
            await refreshAll();
            onNotify(`Deleted "${entry.title}"`);
          }}
          onTogglePin={async (entry) => {
            await onPinMemory(entry.scope, entry.id, !entry.pinned);
            await refreshAll();
            onNotify(entry.pinned ? `Unpinned "${entry.title}"` : `Pinned "${entry.title}"`);
          }}
          onPullIntoThread={onPullIntoThread}
          onOpenSourceThread={onOpenSourceThread}
        />

        <OrganizeDrawer
          open={organizeOpen}
          loading={organizing}
          result={organizeResult}
          lastRollbackId={lastRollbackId}
          onClose={() => setOrganizeOpen(false)}
          onRefreshDryRun={handleOpenOrganize}
          onApply={handleApplyOrganize}
          onUndo={handleUndoOrganize}
        />
      </div>
    </div>
  );
}
