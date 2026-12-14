import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  CheckCircle2,
  GitBranch,
  Layers,
  Plus,
  RefreshCw,
  Sparkles,
  XCircle,
} from "lucide-react";
import {
  boardCardApproveMerge,
  boardCardCreate,
  boardCardMove,
  boardCardReject,
  boardList,
  listenBoardUpdates,
} from "../../lib/tauri";
import type { BoardCard, BoardColumn } from "../../lib/types";
import { CardDetailDrawer } from "./CardDetailDrawer";

interface KanbanBoardProps {
  projectId?: string;
}

const LANES: { id: BoardColumn; label: string; accent: string; hint: string }[] = [
  { id: "pending", label: "Pending", accent: "border-slate-500/40", hint: "Backlog & triage" },
  { id: "auto", label: "Auto", accent: "border-indigo-400/50", hint: "Auto-lane worker queue" },
  { id: "in_progress", label: "In Progress", accent: "border-sky-400/50", hint: "Active agent work" },
  { id: "in_testing", label: "In Testing", accent: "border-amber-400/50", hint: "Ready for human review" },
  { id: "completed", label: "Completed", accent: "border-emerald-400/50", hint: "Merged & verified" },
];

export function KanbanBoard({ projectId }: KanbanBoardProps) {
  const [cards, setCards] = useState<BoardCard[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [draggedCardId, setDraggedCardId] = useState<string | null>(null);
  const [dragOverLane, setDragOverLane] = useState<BoardColumn | null>(null);

  const [newTitle, setNewTitle] = useState("");
  const [newDesc, setNewDesc] = useState("");
  const [newLane, setNewLane] = useState<BoardColumn>("pending");
  const [creating, setCreating] = useState(false);
  const refreshSeqRef = useRef(0);

  const refresh = useCallback(async () => {
    const seq = ++refreshSeqRef.current;
    setLoading(true);
    setError(null);
    try {
      const next = await boardList({ project_id: projectId });
      if (refreshSeqRef.current !== seq) return;
      setCards(next);
    } catch (err) {
      if (refreshSeqRef.current !== seq) return;
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      if (refreshSeqRef.current === seq) {
        setLoading(false);
      }
    }
  }, [projectId]);

  useEffect(() => {
    void refresh();
    return () => {
      refreshSeqRef.current += 1;
    };
  }, [refresh]);

  useEffect(() => {
    let active = true;
    let unlisten: (() => void) | null = null;
    void listenBoardUpdates((payload) => {
      if (!active) return;
      if (projectId && payload.project_id !== projectId) return;
      setCards((prev) => {
        const exists = prev.some((c) => c.id === payload.card.id);
        return exists
          ? prev.map((c) => (c.id === payload.card.id ? payload.card : c))
          : [...prev, payload.card];
      });
    }).then((fn) => {
      if (active) {
        unlisten = fn;
      } else {
        fn();
      }
    });
    return () => {
      active = false;
      unlisten?.();
    };
  }, [projectId]);

  const byLane = useMemo(() => {
    const grouped: Record<BoardColumn, BoardCard[]> = {
      pending: [],
      auto: [],
      in_progress: [],
      in_testing: [],
      completed: [],
    };
    for (const card of cards) {
      grouped[card.column]?.push(card);
    }
    return grouped;
  }, [cards]);

  const selectedCard = useMemo(
    () => cards.find((c) => c.id === selectedId) ?? null,
    [cards, selectedId],
  );

  const subtasksForSelected = useMemo(
    () => (selectedCard ? cards.filter((c) => c.parent_card_id === selectedCard.id) : []),
    [cards, selectedCard],
  );

  const handleCreate = async () => {
    const title = newTitle.trim();
    if (!title || creating) return;
    setCreating(true);
    setError(null);
    try {
      const created = await boardCardCreate({
        title,
        description: newDesc.trim(),
        project_id: projectId,
        column: newLane,
      });
      setCards((prev) =>
        prev.some((c) => c.id === created.id)
          ? prev.map((c) => (c.id === created.id ? created : c))
          : [...prev, created],
      );
      setNewTitle("");
      setNewDesc("");
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setCreating(false);
    }
  };

  const handleMove = async (cardId: string, column: BoardColumn) => {
    const updated = await boardCardMove({ card_id: cardId, column, project_id: projectId });
    setCards((prev) => prev.map((c) => (c.id === updated.id ? updated : c)));
  };

  const handleApproveMerge = async (cardId: string) => {
    const res = await boardCardApproveMerge({ card_id: cardId, project_id: projectId });
    setCards((prev) => prev.map((c) => (c.id === res.card.id ? res.card : c)));
  };

  const handleReject = async (cardId: string, reason: string) => {
    const updated = await boardCardReject({
      card_id: cardId,
      reason,
      target_column: "pending",
      project_id: projectId,
    });
    setCards((prev) => prev.map((c) => (c.id === updated.id ? updated : c)));
  };

  const handleCreateSubtask = async (parentCardId: string, title: string) => {
    const created = await boardCardCreate({
      title,
      parent_card_id: parentCardId,
      project_id: projectId,
      column: "pending",
    });
    setCards((prev) =>
      prev.some((c) => c.id === created.id)
        ? prev.map((c) => (c.id === created.id ? created : c))
        : [...prev, created],
    );
  };

  return (
    <div className="w-full space-y-4">
      <div className="flex flex-wrap items-center gap-2 rounded-xl border border-white/[0.08] bg-[#14161c] p-3.5">
        <input
          type="text"
          value={newTitle}
          onChange={(e) => setNewTitle(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter") void handleCreate();
          }}
          placeholder="New Kanban card title…"
          aria-label="New card title"
          className="min-w-[200px] flex-1 rounded-lg border border-white/[0.1] bg-[#0b0c10] px-3 py-1.5 text-[12.5px] text-white outline-none placeholder:text-slate-500 focus:border-indigo-400/60"
        />
        <input
          type="text"
          value={newDesc}
          onChange={(e) => setNewDesc(e.target.value)}
          placeholder="Short description (optional)…"
          aria-label="New card description"
          className="min-w-[200px] flex-1 rounded-lg border border-white/[0.1] bg-[#0b0c10] px-3 py-1.5 text-[12.5px] text-white outline-none placeholder:text-slate-500 focus:border-indigo-400/60"
        />
        <select
          value={newLane}
          onChange={(e) => setNewLane(e.target.value as BoardColumn)}
          aria-label="Initial lane"
          className="rounded-lg border border-white/[0.1] bg-[#0b0c10] px-2.5 py-1.5 text-[12px] text-slate-200 outline-none"
        >
          <option value="pending">Pending</option>
          <option value="auto">Auto</option>
        </select>
        <button
          type="button"
          disabled={!newTitle.trim() || creating}
          onClick={() => void handleCreate()}
          className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-500 px-3 py-1.5 text-[12.5px] font-semibold text-white transition hover:bg-indigo-400 disabled:opacity-40"
        >
          <Plus className="h-3.5 w-3.5" />
          {creating ? "Adding…" : "Add Card"}
        </button>
        <button
          type="button"
          onClick={() => void refresh()}
          aria-label="Refresh Kanban board"
          className="inline-flex items-center gap-1 rounded-lg border border-white/[0.1] px-2.5 py-1.5 text-[12px] text-slate-300 transition hover:bg-white/[0.06]"
        >
          <RefreshCw className={`h-3.5 w-3.5 ${loading ? "animate-spin" : ""}`} />
        </button>
      </div>

      {error && (
        <div className="rounded-lg border border-rose-500/40 bg-rose-950/35 px-3 py-2 text-[12px] text-rose-200">
          {error}
        </div>
      )}

      <div className="flex w-full gap-3 overflow-x-auto pb-2">
        {LANES.map((lane) => {
          const laneCards = byLane[lane.id];
          const isDropTarget = dragOverLane === lane.id;
          return (
            <div
              key={lane.id}
              onDragOver={(e) => {
                e.preventDefault();
                setDragOverLane(lane.id);
              }}
              onDragLeave={() => {
                if (dragOverLane === lane.id) setDragOverLane(null);
              }}
              onDrop={(e) => {
                e.preventDefault();
                setDragOverLane(null);
                const droppedId = e.dataTransfer.getData("text/plain") || draggedCardId;
                setDraggedCardId(null);
                if (droppedId) {
                  setError(null);
                  void handleMove(droppedId, lane.id).catch((err) => {
                    setError(err instanceof Error ? err.message : String(err));
                  });
                }
              }}
              className={`flex min-h-[360px] min-w-[260px] flex-1 flex-col rounded-xl border-t-2 border bg-[#13151b] p-3 transition ${
                lane.accent
              } ${isDropTarget ? "border-indigo-400/70 bg-indigo-950/20" : "border-white/[0.08]"}`}
            >
              <div className="flex items-center justify-between gap-2 pb-2.5">
                <div>
                  <div className="flex items-center gap-1.5 text-[12.5px] font-semibold text-white">
                    {lane.id === "auto" && <Sparkles className="h-3.5 w-3.5 text-indigo-400" />}
                    <span>{lane.label}</span>
                  </div>
                  <div className="text-[10.5px] text-slate-500">{lane.hint}</div>
                </div>
                <span className="rounded-full bg-white/[0.06] px-2 py-0.5 font-mono text-[11px] text-slate-300">
                  {laneCards.length}
                </span>
              </div>

              <div className="flex flex-1 flex-col gap-2">
                {laneCards.map((card) => {
                  const childCount = cards.filter((c) => c.parent_card_id === card.id).length;
                  const gates = card.implementation_summary?.verification_results ?? [];
                  const passedGates = gates.filter((g) => g.passed).length;
                  return (
                    <div
                      key={card.id}
                      role="button"
                      tabIndex={0}
                      draggable
                      onDragStart={(e) => {
                        setDraggedCardId(card.id);
                        e.dataTransfer.setData("text/plain", card.id);
                      }}
                      onDragEnd={() => {
                        setDraggedCardId(null);
                        setDragOverLane(null);
                      }}
                      onClick={() => setSelectedId(card.id)}
                      onKeyDown={(e) => {
                        if (e.key === "Enter" || e.key === " ") {
                          e.preventDefault();
                          setSelectedId(card.id);
                        }
                      }}
                      className="cursor-pointer rounded-lg border border-white/[0.08] bg-[#1a1d26] p-2.5 transition hover:border-indigo-400/45 hover:bg-[#1f232e] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-indigo-400"
                    >
                      <div className="text-[12.5px] font-medium text-white">{card.title}</div>
                      {card.description && (
                        <p className="mt-1 line-clamp-2 text-[11.5px] text-slate-400">
                          {card.description}
                        </p>
                      )}
                      <div className="mt-2 flex flex-wrap items-center gap-1.5">
                        {card.worktree_branch && (
                          <span className="inline-flex items-center gap-1 rounded bg-emerald-500/15 px-1.5 py-0.5 font-mono text-[10px] text-emerald-300">
                            <GitBranch className="h-2.5 w-2.5" />
                            <span className="max-w-[110px] truncate">{card.worktree_branch}</span>
                          </span>
                        )}
                        {childCount > 0 && (
                          <span className="inline-flex items-center gap-1 rounded bg-white/[0.06] px-1.5 py-0.5 font-mono text-[10px] text-slate-300">
                            <Layers className="h-2.5 w-2.5" />
                            {childCount}
                          </span>
                        )}
                        {gates.length > 0 && (
                          <span
                            className={`inline-flex items-center gap-1 rounded px-1.5 py-0.5 font-mono text-[10px] ${
                              passedGates === gates.length
                                ? "bg-emerald-500/15 text-emerald-300"
                                : "bg-rose-500/15 text-rose-300"
                            }`}
                          >
                            {passedGates === gates.length ? (
                              <CheckCircle2 className="h-2.5 w-2.5" />
                            ) : (
                              <XCircle className="h-2.5 w-2.5" />
                            )}
                            {passedGates}/{gates.length}
                          </span>
                        )}
                      </div>
                    </div>
                  );
                })}
                {laneCards.length === 0 && (
                  <div className="flex flex-1 items-center justify-center rounded-lg border border-dashed border-white/[0.06] p-4 text-center text-[11px] text-slate-600">
                    Drop card here
                  </div>
                )}
              </div>
            </div>
          );
        })}
      </div>

      {selectedCard && (
        <CardDetailDrawer
          card={selectedCard}
          subtasks={subtasksForSelected}
          onClose={() => setSelectedId(null)}
          onMove={handleMove}
          onApproveMerge={handleApproveMerge}
          onReject={handleReject}
          onCreateSubtask={handleCreateSubtask}
        />
      )}
    </div>
  );
}
