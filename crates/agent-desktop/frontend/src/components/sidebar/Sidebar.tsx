import {
  Boxes,
  Brain,
  ChevronLeft,
  ChevronRight,
  ChevronsUpDown,
  CornerDownRight,
  FileDiff,
  FolderOpen,
  Globe,
  KeyRound,
  MessageSquare,
  Network,
  PanelLeftClose,
  Plus,
  Search,
  Settings,
  ShieldAlert,
} from "lucide-react";
import { deduplicateProjects } from "../NewThreadModal";
import type { StudioSnapshot, StudioViewId } from "../../lib/types";
import { deriveThreadTitle, flattenThreadTree, formatRelativeTime, primaryAuthSummary } from "./SidebarShared";
import { ProjectTree } from "./ProjectTree";

export interface SidebarProps {
  snapshot: StudioSnapshot;
  collapsed: boolean;
  activeView: StudioViewId;
  selectedProjectId: string | null;
  selectedThreadId: string | null;
  showForkTree: boolean;
  browserTabCount: number;
  canGoBack: boolean;
  canGoForward: boolean;
  onGoBack: () => void;
  onGoForward: () => void;
  onToggleCollapse: () => void;
  onSelectProject: (projectId: string) => void;
  onSelectSession: (projectId: string, sessionId: string) => void;
  onSelectThread: (threadId: string) => void;
  onOpenCreateThread: () => void;
  onOpenProjectFolder: () => void;
  onOpenNewProject: () => void;
  onNewThreadInProject: (projectId: string) => void;
  onNavigateView: (view: StudioViewId) => void;
  onSearchThreads?: () => void;
}

export function Sidebar(props: SidebarProps) {
  const {
    snapshot,
    collapsed,
    activeView,
    selectedProjectId,
    selectedThreadId,
    showForkTree,
    browserTabCount,
    canGoBack,
    canGoForward,
    onGoBack,
    onGoForward,
    onToggleCollapse,
    onSelectProject,
    onSelectSession,
    onSelectThread,
    onOpenCreateThread,
    onOpenProjectFolder,
    onOpenNewProject,
    onNewThreadInProject,
    onNavigateView,
    onSearchThreads,
  } = props;

  if (collapsed) {
    return null;
  }

  const projects = deduplicateProjects(snapshot.hierarchy?.projects ?? []);
  const projectThreadIds = new Set<string>();
  for (const pv of projects) {
    for (const sv of pv.sessions) {
      for (const th of sv.threads) {
        projectThreadIds.add(th.id);
      }
    }
  }
  const standaloneThreads = snapshot.threads.filter(
    (t) => !projectThreadIds.has(t.summary.thread_id),
  );

  const runningCount = snapshot.tasks.filter((t) => t.status === "running").length;
  const approvalCount = snapshot.pending_approvals.length;
  const diffCount = snapshot.diffs.length;
  const auth = primaryAuthSummary(snapshot.connectors, snapshot.harness_connected);

  const dotClass =
    snapshot.harness_status === "connected"
      ? "bg-emerald-400"
      : snapshot.harness_status === "connecting"
        ? "bg-amber-400"
        : "bg-rose-400";

  const navItems: {
    id: StudioViewId;
    label: string;
    icon: JSX.Element;
    badge?: number;
    amber?: boolean;
  }[] = [
    { id: "chat", label: "Chat", icon: <MessageSquare className="h-4 w-4" /> },
    {
      id: "swarm",
      label: "Swarm Board",
      icon: <Network className="h-4 w-4" />,
      badge: runningCount,
    },
    {
      id: "diffs",
      label: "Diffs",
      icon: <FileDiff className="h-4 w-4" />,
      badge: diffCount,
    },
    {
      id: "approvals",
      label: "Approvals",
      icon: <ShieldAlert className="h-4 w-4" />,
      badge: approvalCount,
      amber: approvalCount > 0,
    },
    {
      id: "connectors",
      label: "Connectors & MCP",
      icon: <KeyRound className="h-4 w-4" />,
    },
    {
      id: "settings",
      label: "Settings",
      icon: <Settings className="h-4 w-4" />,
    },
    {
      id: "memory",
      label: "Memory",
      icon: <Brain className="h-4 w-4" />,
    },
    {
      id: "browser",
      label: "Browser",
      icon: <Globe className="h-4 w-4" />,
      badge: browserTabCount,
    },
    {
      id: "plugins",
      label: "Plugins",
      icon: <Boxes className="h-4 w-4" />,
    },
  ];

  return (
    <aside className="flex h-full w-[260px] shrink-0 flex-col border-r border-[#2D313A] bg-[#191B1F]">
      <div className="flex h-[44px] shrink-0 items-center justify-between border-b border-[#2D313A] px-3">
        <div className="flex items-center gap-2">
          <img
            src="/darkhorse-logo.svg"
            alt="DarkHorse"
            className="h-6 w-6 rounded-md object-cover ring-1 ring-[#2D313A]"
          />
          <span className="text-[14px] font-semibold tracking-tight text-[#ECEEF2]">
            DarkHorse
          </span>
          <span
            className={`h-1.5 w-1.5 rounded-full ${dotClass}`}
            title={`Harness: ${snapshot.harness_status}`}
          />
        </div>
        <div className="flex items-center gap-0.5">
          <button
            type="button"
            onClick={onGoBack}
            disabled={!canGoBack}
            title="Back"
            className="rounded-md p-1.5 text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2] disabled:cursor-not-allowed disabled:opacity-35"
          >
            <ChevronLeft className="h-4 w-4" />
          </button>
          <button
            type="button"
            onClick={onGoForward}
            disabled={!canGoForward}
            title="Forward"
            className="rounded-md p-1.5 text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2] disabled:cursor-not-allowed disabled:opacity-35"
          >
            <ChevronRight className="h-4 w-4" />
          </button>
          {onSearchThreads ? (
            <button
              type="button"
              onClick={onSearchThreads}
              title="Search threads (Ctrl+K)"
              className="rounded-md p-1.5 text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
            >
              <Search className="h-4 w-4" />
            </button>
          ) : null}
          <button
            type="button"
            onClick={onToggleCollapse}
            title="Collapse sidebar"
            className="rounded-md p-1.5 text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
          >
            <PanelLeftClose className="h-4 w-4" />
          </button>
        </div>
      </div>

      <div className="p-3 pb-2">
        <button
          type="button"
          onClick={onOpenCreateThread}
          className="flex w-full items-center justify-center gap-2 rounded-lg border border-[#2D313A] bg-[#202329] px-3 py-2 text-[14px] font-medium text-[#ECEEF2] transition hover:bg-[#262A32]"
        >
          <Plus className="h-4 w-4 text-[#9AA2B1]" />
          <span>New Thread</span>
        </button>
        <button
          type="button"
          onClick={onOpenProjectFolder}
          className="mt-2 flex w-full items-center justify-center gap-2 rounded-lg border border-[#2D313A] bg-[#191B1F] px-3 py-2 text-[13px] text-[#9AA2B1] transition hover:bg-[#202329] hover:text-[#ECEEF2]"
        >
          <FolderOpen className="h-3.5 w-3.5" />
          <span>Open Project Folder</span>
        </button>
      </div>

      <nav className="space-y-0.5 px-2 pb-3" aria-label="Primary navigation">
        {navItems.map((item) => {
          const active = activeView === item.id;
          return (
            <button
              key={item.id}
              type="button"
              onClick={() => onNavigateView(item.id)}
              className={`flex w-full items-center justify-between rounded-lg px-2.5 py-1.5 text-[14px] transition ${
                active
                  ? "bg-[#262A32] font-medium text-[#ECEEF2]"
                  : "text-[#9AA2B1] hover:bg-[#202329] hover:text-[#ECEEF2]"
              }`}
            >
              <span className="flex items-center gap-2.5">
                {item.icon}
                <span>{item.label}</span>
              </span>
              {typeof item.badge === "number" && item.badge > 0 && (
                <span
                  className={`rounded-full px-1.5 py-0.5 font-mono text-[11px] font-medium ${
                    item.amber
                      ? "bg-amber-500/20 text-amber-300"
                      : "bg-[#202329] text-[#9AA2B1]"
                  }`}
                >
                  {item.badge}
                </span>
              )}
            </button>
          );
        })}
      </nav>

      <div className="flex-1 overflow-y-auto border-t border-[#2D313A] px-2 py-2.5">
        <ProjectTree
          snapshot={snapshot}
          projects={projects}
          selectedProjectId={selectedProjectId}
          selectedThreadId={selectedThreadId}
          showForkTree={showForkTree}
          onSelectProject={onSelectProject}
          onSelectSession={onSelectSession}
          onSelectThread={onSelectThread}
          onOpenNewProject={onOpenNewProject}
          onNewThreadInProject={onNewThreadInProject}
          onNavigateToChat={() => onNavigateView("chat")}
        />

        <div className="mb-1 flex items-center justify-between px-2">
          <span className="text-[12px] font-medium text-[#687080]">Threads</span>
        </div>

        <div className="space-y-0.5">
          {standaloneThreads.length === 0 ? (
            <div className="px-2.5 py-1.5 text-[13px] text-[#687080]">No standalone threads</div>
          ) : (
            flattenThreadTree(
              standaloneThreads,
              (t) => t.summary.thread_id,
              (t) => t.summary.parent_thread_id,
              showForkTree,
            ).map(({ item: th, depth }) => {
              const id = th.summary.thread_id;
              const active = selectedThreadId === id;
              return (
                <button
                  key={id}
                  type="button"
                  style={{ paddingLeft: `${10 + depth * 14}px` }}
                  onClick={() => {
                    onSelectThread(id);
                    onNavigateView("chat");
                  }}
                  className={`flex w-full items-center justify-between gap-2 rounded-lg py-1.5 pr-2.5 text-left text-[13px] transition ${
                    active
                      ? "bg-[#262A32] font-medium text-[#ECEEF2]"
                      : "text-[#9AA2B1] hover:bg-[#202329] hover:text-[#ECEEF2]"
                  }`}
                >
                  <span className="flex min-w-0 items-center gap-1.5">
                    {depth > 0 && (
                      <CornerDownRight className="h-3 w-3 shrink-0 text-indigo-400/75" />
                    )}
                    <span className="truncate">{deriveThreadTitle(th)}</span>
                  </span>
                  <span className="shrink-0 font-mono text-[11px] text-[#687080]">
                    {formatRelativeTime(th.summary.updated_at)}
                  </span>
                </button>
              );
            })
          )}
        </div>
      </div>

      <div className="border-t border-[#2D313A] p-2.5">
        <button
          type="button"
          onClick={() => onNavigateView("connectors")}
          className="flex w-full items-center justify-between gap-2 rounded-lg px-2 py-1.5 text-left transition hover:bg-[#202329]"
        >
          <div className="flex min-w-0 items-center gap-2.5">
            <div className="flex h-7 w-7 shrink-0 items-center justify-center rounded-full border border-[#2D313A] bg-[#202329] text-[12px] font-semibold text-[#ECEEF2]">
              {auth.label.slice(0, 1).toUpperCase()}
            </div>
            <div className="min-w-0">
              <div className="flex items-center gap-1.5">
                <span className="truncate text-[13px] font-medium text-[#ECEEF2]">
                  {auth.label}
                </span>
                <span className="shrink-0 rounded bg-[#262A32] px-1.5 py-0.5 text-[11px] font-medium text-[#9AA2B1]">
                  {auth.badge}
                </span>
              </div>
              <div className="truncate text-[12px] text-[#687080]">{auth.subtitle}</div>
            </div>
          </div>
          <ChevronsUpDown className="h-3.5 w-3.5 shrink-0 text-[#687080]" />
        </button>
      </div>
    </aside>
  );
}
