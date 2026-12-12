import { useMemo, useState } from "react";
import {
  FileDiff,
  FolderGit2,
  KeyRound,
  Layers,
  MessageSquare,
  Network,
  Plus,
  RefreshCw,
  Search,
  ShieldAlert,
} from "lucide-react";
import type { StudioSnapshot, StudioViewId } from "../lib/types";

interface CommandPaletteProps {
  open: boolean;
  snapshot: StudioSnapshot;
  onClose: () => void;
  onNavigateView: (view: StudioViewId) => void;
  onSelectThread: (threadId: string) => void;
  onSelectSession: (projectId: string, sessionId: string) => void;
  onCreateThread: () => void;
  onRefresh: () => void;
}

interface PaletteItem {
  id: string;
  label: string;
  category: string;
  icon: JSX.Element;
  run: () => void;
}

export function CommandPalette({
  open,
  snapshot,
  onClose,
  onNavigateView,
  onSelectThread,
  onSelectSession,
  onCreateThread,
  onRefresh,
}: CommandPaletteProps) {
  const [query, setQuery] = useState("");

  const items = useMemo<PaletteItem[]>(() => {
    const list: PaletteItem[] = [
      {
        id: "view-chat",
        label: "Go to Chat & Threads",
        category: "Views",
        icon: <MessageSquare className="h-3.5 w-3.5 text-indigo-400" />,
        run: () => onNavigateView("chat"),
      },
      {
        id: "view-swarm",
        label: "Go to Swarm Board",
        category: "Views",
        icon: <Network className="h-3.5 w-3.5 text-sky-400" />,
        run: () => onNavigateView("swarm"),
      },
      {
        id: "view-diffs",
        label: "Go to Diffs & Gates",
        category: "Views",
        icon: <FileDiff className="h-3.5 w-3.5 text-emerald-400" />,
        run: () => onNavigateView("diffs"),
      },
      {
        id: "view-approvals",
        label: "Go to Approvals Inbox",
        category: "Views",
        icon: <ShieldAlert className="h-3.5 w-3.5 text-amber-400" />,
        run: () => onNavigateView("approvals"),
      },
      {
        id: "view-connectors",
        label: "Go to Connectors & MCP",
        category: "Views",
        icon: <KeyRound className="h-3.5 w-3.5 text-violet-400" />,
        run: () => onNavigateView("connectors"),
      },
      {
        id: "act-new-thread",
        label: "Create New Thread",
        category: "Actions",
        icon: <Plus className="h-3.5 w-3.5 text-emerald-400" />,
        run: () => onCreateThread(),
      },
      {
        id: "act-refresh",
        label: "Refresh Studio Snapshot",
        category: "Actions",
        icon: <RefreshCw className="h-3.5 w-3.5 text-slate-400" />,
        run: () => onRefresh(),
      },
    ];

    for (const pv of snapshot.hierarchy?.projects ?? []) {
      list.push({
        id: `proj-${pv.project.id}`,
        label: `Project: ${pv.project.name}`,
        category: "Projects",
        icon: <FolderGit2 className="h-3.5 w-3.5 text-indigo-400" />,
        run: () => onNavigateView("swarm"),
      });
      for (const sv of pv.sessions) {
        list.push({
          id: `sess-${sv.session.id}`,
          label: `Session: ${sv.session.title} (${sv.session.status})`,
          category: "Sessions",
          icon: <Layers className="h-3.5 w-3.5 text-sky-400" />,
          run: () => onSelectSession(pv.project.id, sv.session.id),
        });
      }
    }

    for (const th of snapshot.threads) {
      list.push({
        id: `thread-${th.summary.thread_id}`,
        label: `Thread: ${th.summary.title || th.summary.thread_id}`,
        category: "Threads",
        icon: <MessageSquare className="h-3.5 w-3.5 text-slate-400" />,
        run: () => {
          onSelectThread(th.summary.thread_id);
          onNavigateView("chat");
        },
      });
    }

    return list;
  }, [
    snapshot,
    onNavigateView,
    onSelectThread,
    onSelectSession,
    onCreateThread,
    onRefresh,
  ]);

  if (!open) return null;

  const q = query.trim().toLowerCase();
  const filtered = q
    ? items.filter(
        (item) =>
          item.label.toLowerCase().includes(q) ||
          item.category.toLowerCase().includes(q),
      )
    : items;

  return (
    <div
      className="fixed inset-0 z-50 flex items-start justify-center bg-black/65 px-4 pt-24 backdrop-blur-sm"
      onClick={onClose}
    >
      <div
        className="w-full max-w-xl overflow-hidden rounded-xl border border-white/[0.1] bg-[#141720] shadow-2xl"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="flex items-center gap-2.5 border-b border-white/[0.07] px-3.5 py-2.5">
          <Search className="h-4 w-4 text-slate-400" />
          <input
            autoFocus
            type="text"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Escape") onClose();
              if (e.key === "Enter" && filtered[0]) {
                filtered[0].run();
                setQuery("");
                onClose();
              }
            }}
            placeholder="Jump to view, project, session, thread, or action..."
            className="w-full bg-transparent text-sm text-white outline-none placeholder:text-slate-500"
          />
          <kbd className="rounded border border-white/[0.1] bg-[#0b0c10] px-1.5 py-0.5 font-mono text-[10px] text-slate-400">
            ESC
          </kbd>
        </div>

        <div className="max-h-80 overflow-y-auto p-2">
          {filtered.length === 0 ? (
            <div className="py-8 text-center text-xs text-slate-500">
              No matching commands or resources.
            </div>
          ) : (
            filtered.map((item) => (
              <button
                key={item.id}
                type="button"
                onClick={() => {
                  item.run();
                  setQuery("");
                  onClose();
                }}
                className="flex w-full items-center justify-between rounded-lg px-3 py-2 text-left text-xs text-slate-200 transition hover:bg-[#1b1f2b]"
              >
                <span className="flex items-center gap-2.5">
                  {item.icon}
                  <span>{item.label}</span>
                </span>
                <span className="text-[10.5px] text-slate-500">{item.category}</span>
              </button>
            ))
          )}
        </div>
      </div>
    </div>
  );
}
