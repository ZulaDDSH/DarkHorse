import { useMemo, useState, type ReactNode } from "react";
import {
  Boxes,
  Brain,
  FileDiff,
  Folder,
  Globe,
  KeyRound,
  Layers,
  MessageSquare,
  MessageSquareDashed,
  Network,
  Plus,
  RefreshCw,
  Search,
  Settings,
  ShieldAlert,
} from "lucide-react";
import { deduplicateProjects, folderBasename } from "./NewThreadModal";
import { deriveThreadTitle } from "./Sidebar";
import type { StudioSnapshot, StudioViewId } from "../lib/types";

interface CommandPaletteProps {
  open: boolean;
  snapshot: StudioSnapshot;
  onClose: () => void;
  onNavigateView: (view: StudioViewId) => void;
  onSelectThread: (threadId: string) => void;
  onSelectSession: (projectId: string, sessionId: string) => void;
  onCreateThread: () => void;
  onOpenBtw?: (initialPrompt?: string) => void;
  onRefresh: () => void;
}

interface PaletteItem {
  id: string;
  label: string;
  category: string;
  icon: ReactNode;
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
  onOpenBtw,
  onRefresh,
}: CommandPaletteProps) {
  const [query, setQuery] = useState("");

  const items = useMemo<PaletteItem[]>(() => {
    const list: PaletteItem[] = [
      ...(onOpenBtw
        ? [
            {
              id: "action-btw",
              label: query.trim().toLowerCase().startsWith("/btw ")
                ? `/btw ${query.trim().slice(5).trim()}`
                : "/btw — Open Side Chat (non-interrupting)",
              category: "Actions",
              icon: <MessageSquareDashed className="h-3.5 w-3.5 text-indigo-400" />,
              run: () => {
                const q = query.trim();
                const prompt = q.toLowerCase().startsWith("/btw ") ? q.slice(5).trim() : undefined;
                onOpenBtw(prompt);
              },
            },
          ]
        : []),
      {
        id: "view-chat",
        label: "Go to Chat",
        category: "Views",
        icon: <MessageSquare className="h-3.5 w-3.5 text-[#9AA2B1]" />,
        run: () => onNavigateView("chat"),
      },
      {
        id: "view-swarm",
        label: "Go to Swarm Board",
        category: "Views",
        icon: <Network className="h-3.5 w-3.5 text-[#9AA2B1]" />,
        run: () => onNavigateView("swarm"),
      },
      {
        id: "view-diffs",
        label: "Go to Diffs",
        category: "Views",
        icon: <FileDiff className="h-3.5 w-3.5 text-[#9AA2B1]" />,
        run: () => onNavigateView("diffs"),
      },
      {
        id: "view-approvals",
        label: "Go to Approvals",
        category: "Views",
        icon: <ShieldAlert className="h-3.5 w-3.5 text-amber-400" />,
        run: () => onNavigateView("approvals"),
      },
      {
        id: "view-connectors",
        label: "Go to Connectors & MCP",
        category: "Views",
        icon: <KeyRound className="h-3.5 w-3.5 text-[#9AA2B1]" />,
        run: () => onNavigateView("connectors"),
      },
      {
        id: "view-settings",
        label: "Go to Studio Settings",
        category: "Views",
        icon: <Settings className="h-3.5 w-3.5 text-slate-300" />,
        run: () => onNavigateView("settings"),
      },
      {
        id: "view-memory",
        label: "Go to Memory Store",
        category: "Views",
        icon: <Brain className="h-3.5 w-3.5 text-violet-400" />,
        run: () => onNavigateView("memory"),
      },
      {
        id: "view-browser",
        label: "Go to Built-In Browser",
        category: "Views",
        icon: <Globe className="h-3.5 w-3.5 text-sky-400" />,
        run: () => onNavigateView("browser"),
      },
      {
        id: "view-plugins",
        label: "Go to Plugin Marketplace",
        category: "Views",
        icon: <Boxes className="h-3.5 w-3.5 text-indigo-400" />,
        run: () => onNavigateView("plugins"),
      },
      {
        id: "act-new-thread",
        label: "New Thread",
        category: "Actions",
        icon: <Plus className="h-3.5 w-3.5 text-[#ECEEF2]" />,
        run: () => onCreateThread(),
      },
      {
        id: "act-refresh",
        label: "Refresh Workspace",
        category: "Actions",
        icon: <RefreshCw className="h-3.5 w-3.5 text-[#9AA2B1]" />,
        run: () => onRefresh(),
      },
    ];

    for (const pv of deduplicateProjects(snapshot.hierarchy?.projects ?? [])) {
      const name = folderBasename(pv.project.workspace_root || pv.project.name);
      list.push({
        id: `proj-${pv.project.id}`,
        label: `Project: ${name}`,
        category: "Projects",
        icon: <Folder className="h-3.5 w-3.5 text-[#9AA2B1]" />,
        run: () => onNavigateView("chat"),
      });
      for (const sv of pv.sessions) {
        list.push({
          id: `sess-${sv.session.id}`,
          label: `Session: ${sv.session.title}`,
          category: "Sessions",
          icon: <Layers className="h-3.5 w-3.5 text-[#9AA2B1]" />,
          run: () => onSelectSession(pv.project.id, sv.session.id),
        });
      }
    }

    for (const th of snapshot.threads) {
      list.push({
        id: `thread-${th.summary.thread_id}`,
        label: `Thread: ${deriveThreadTitle(th)}`,
        category: "Threads",
        icon: <MessageSquare className="h-3.5 w-3.5 text-[#687080]" />,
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
      className="fixed inset-0 z-50 flex items-start justify-center bg-black/65 px-4 pt-24"
      onClick={onClose}
    >
      <div
        className="w-full max-w-xl overflow-hidden rounded-xl border border-[#2D313A] bg-[#202329]"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="flex items-center gap-2.5 border-b border-[#2D313A] px-3.5 py-2.5">
          <Search className="h-4 w-4 text-[#9AA2B1]" />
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
            placeholder="Jump to view, project, thread, or action..."
            className="w-full bg-transparent text-[14px] text-[#ECEEF2] outline-none placeholder:text-[#687080]"
          />
          <kbd className="rounded border border-[#2D313A] bg-[#141518] px-1.5 py-0.5 font-mono text-[11px] text-[#9AA2B1]">
            ESC
          </kbd>
        </div>

        <div className="max-h-80 overflow-y-auto p-2">
          {filtered.length === 0 ? (
            <div className="py-8 text-center text-[13px] text-[#687080]">No matches.</div>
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
                className="flex w-full items-center justify-between rounded-lg px-3 py-2 text-left text-[13px] text-[#ECEEF2] transition hover:bg-[#262A32]"
              >
                <span className="flex items-center gap-2.5">
                  {item.icon}
                  <span>{item.label}</span>
                </span>
                <span className="text-[12px] text-[#687080]">{item.category}</span>
              </button>
            ))
          )}
        </div>
      </div>
    </div>
  );
}
