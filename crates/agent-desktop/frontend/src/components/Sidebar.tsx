import { useState } from "react";
import {
  ChevronDown,
  ChevronRight,
  ChevronsUpDown,
  FileDiff,
  Folder,
  FolderOpen,
  FolderPlus,
  KeyRound,
  MessageSquare,
  Network,
  PanelLeftClose,
  Plus,
  ShieldAlert,
} from "lucide-react";
import { deduplicateProjects, folderBasename } from "./NewThreadModal";
import type {
  ConnectorStatus,
  StudioSnapshot,
  StudioViewId,
  ThreadView,
} from "../lib/types";

interface SidebarProps {
  snapshot: StudioSnapshot;
  collapsed: boolean;
  activeView: StudioViewId;
  selectedProjectId: string | null;
  selectedThreadId: string | null;
  onToggleCollapse: () => void;
  onSelectProject: (projectId: string) => void;
  onSelectSession: (projectId: string, sessionId: string) => void;
  onSelectThread: (threadId: string) => void;
  onOpenNewThread: () => void;
  onOpenNewProject: () => void;
  onNewThreadInProject: (projectId: string) => void;
  onNavigateView: (view: StudioViewId) => void;
}

export function deriveThreadTitle(thread: ThreadView): string {
  const explicit = thread.summary.title?.trim();
  if (
    explicit &&
    explicit !== "New Conversation" &&
    explicit !== "New Thread" &&
    explicit !== "New Studio Thread"
  ) {
    return explicit;
  }
  const firstUser = thread.items.find((item) => item.kind === "user_message");
  if (firstUser && firstUser.kind === "user_message" && firstUser.text.trim()) {
    const line = firstUser.text.trim().split("\n")[0];
    return line.length > 44 ? `${line.slice(0, 44)}…` : line;
  }
  return explicit ? "Untitled" : "Untitled";
}

function formatRelativeTime(iso: string): string {
  const diffMs = Math.max(0, Date.now() - new Date(iso).getTime());
  const mins = Math.floor(diffMs / 60_000);
  if (mins < 1) return "now";
  if (mins < 60) return `${mins}m`;
  const hrs = Math.floor(mins / 60);
  if (hrs < 24) return `${hrs}h`;
  return `${Math.floor(hrs / 24)}d`;
}

function primaryAuthSummary(
  connectors: ConnectorStatus[],
  harnessConnected: boolean,
): { badge: string; label: string; subtitle: string } {
  const active = connectors.find((c) => c.connected);
  if (active) {
    const badge =
      active.auth_mode === "o_auth"
        ? "OAuth"
        : active.auth_mode === "api_key"
          ? "API Key"
          : "CLI";
    const provider =
      active.provider.kind === "anthropic"
        ? "Anthropic"
        : active.provider.kind === "open_ai"
          ? "OpenAI"
          : active.provider.kind === "open_ai_compatible"
            ? "OpenAI-Compat"
            : active.provider.name || "Custom";
    return {
      badge,
      label: active.account_label || provider,
      subtitle: active.model ? `${provider} · ${active.model}` : `${provider} connected`,
    };
  }
  return {
    badge: harnessConnected ? "Setup" : "Offline",
    label: "DarkHorse",
    subtitle: harnessConnected ? "Connect a provider" : "Harness offline",
  };
}

export function Sidebar({
  snapshot,
  collapsed,
  activeView,
  selectedProjectId,
  selectedThreadId,
  onToggleCollapse,
  onSelectProject,
  onSelectSession,
  onSelectThread,
  onOpenNewThread,
  onOpenNewProject,
  onNewThreadInProject,
  onNavigateView,
}: SidebarProps) {
  const [expandedProjects, setExpandedProjects] = useState<Record<string, boolean>>({});

  if (collapsed) {
    return null;
  }

  const projects = deduplicateProjects(snapshot.hierarchy?.projects ?? []);
  const isProjectOpen = (id: string) => expandedProjects[id] ?? true;

  const threadById = new Map(snapshot.threads.map((t) => [t.summary.thread_id, t]));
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
  ];

  return (
    <aside className="flex h-full w-[260px] shrink-0 flex-col border-r border-[#2D313A] bg-[#191B1F]">
      <div className="flex h-[44px] items-center justify-between border-b border-[#2D313A] px-3">
        <div className="flex items-center gap-2">
          <img
            src="/darkhorse-logo.jpeg"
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
        <button
          type="button"
          onClick={onToggleCollapse}
          title="Collapse sidebar"
          className="rounded-md p-1.5 text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
        >
          <PanelLeftClose className="h-4 w-4" />
        </button>
      </div>

      <div className="p-3 pb-2">
        <button
          type="button"
          onClick={onOpenNewThread}
          className="flex w-full items-center justify-center gap-2 rounded-lg border border-[#2D313A] bg-[#202329] px-3 py-2 text-[14px] font-medium text-[#ECEEF2] transition hover:bg-[#262A32]"
        >
          <Plus className="h-4 w-4 text-[#9AA2B1]" />
          <span>New Thread</span>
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
        <div className="mb-1 flex items-center justify-between px-2">
          <span className="text-[12px] font-medium text-[#687080]">Projects</span>
          <button
            type="button"
            onClick={onOpenNewProject}
            title="Open / Create Project"
            className="rounded p-1 text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
          >
            <FolderPlus className="h-3.5 w-3.5" />
          </button>
        </div>

        {projects.length === 0 ? (
          <button
            type="button"
            onClick={onOpenNewProject}
            className="mb-4 flex w-full items-center gap-2 rounded-lg border border-dashed border-[#2D313A] px-2.5 py-2 text-[13px] text-[#9AA2B1] transition hover:bg-[#202329] hover:text-[#ECEEF2]"
          >
            <FolderPlus className="h-3.5 w-3.5 text-[#687080]" />
            <span>Open a project folder</span>
          </button>
        ) : (
          <div className="mb-4 space-y-0.5">
            {projects.map((pv) => {
              const open = isProjectOpen(pv.project.id);
              const displayName = folderBasename(pv.project.workspace_root || pv.project.name);
              const projThreads = pv.sessions.flatMap((sv) =>
                sv.threads.map((th) => ({ thread: th, sessionId: sv.session.id })),
              );
              const projSelected = selectedProjectId === pv.project.id;

              return (
                <div key={pv.project.id}>
                  <div
                    className={`group flex w-full items-center justify-between gap-1 rounded-lg px-2 py-1.5 text-[13px] transition ${
                      projSelected
                        ? "text-[#ECEEF2] hover:bg-[#202329]"
                        : "text-[#9AA2B1] hover:bg-[#202329] hover:text-[#ECEEF2]"
                    }`}
                  >
                    <button
                      type="button"
                      onClick={() => {
                        setExpandedProjects((prev) => ({
                          ...prev,
                          [pv.project.id]: !open,
                        }));
                        onSelectProject(pv.project.id);
                        if (pv.sessions[0]) {
                          onSelectSession(pv.project.id, pv.sessions[0].session.id);
                        }
                      }}
                      className="flex min-w-0 flex-1 items-center gap-2 text-left"
                    >
                      {open ? (
                        <ChevronDown className="h-3.5 w-3.5 shrink-0 text-[#687080]" />
                      ) : (
                        <ChevronRight className="h-3.5 w-3.5 shrink-0 text-[#687080]" />
                      )}
                      {open ? (
                        <FolderOpen className="h-3.5 w-3.5 shrink-0 text-[#9AA2B1]" />
                      ) : (
                        <Folder className="h-3.5 w-3.5 shrink-0 text-[#9AA2B1]" />
                      )}
                      <span className="truncate font-medium">{displayName}</span>
                    </button>
                    <button
                      type="button"
                      onClick={() => onNewThreadInProject(pv.project.id)}
                      title={`New thread in ${displayName}`}
                      className="rounded p-1 text-[#9AA2B1] opacity-0 transition hover:bg-[#262A32] hover:text-[#ECEEF2] group-hover:opacity-100"
                    >
                      <Plus className="h-3.5 w-3.5" />
                    </button>
                  </div>

                  {open && projThreads.length > 0 && (
                    <div className="mt-0.5 space-y-0.5 pl-6">
                      {projThreads.map(({ thread, sessionId }) => {
                        const active = selectedThreadId === thread.id;
                        const fullView = threadById.get(thread.id);
                        const label = fullView
                          ? deriveThreadTitle(fullView)
                          : thread.title || "Untitled";
                        return (
                          <button
                            key={thread.id}
                            type="button"
                            onClick={() => {
                              onSelectSession(pv.project.id, sessionId);
                              onSelectThread(thread.id);
                              onNavigateView("chat");
                            }}
                            className={`flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-1.5 text-left text-[13px] transition ${
                              active
                                ? "bg-[#262A32] font-medium text-[#ECEEF2]"
                                : "text-[#9AA2B1] hover:bg-[#202329] hover:text-[#ECEEF2]"
                            }`}
                          >
                            <span className="truncate">{label}</span>
                            <span className="shrink-0 font-mono text-[11px] text-[#687080]">
                              {formatRelativeTime(thread.updated_at)}
                            </span>
                          </button>
                        );
                      })}
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        )}

        <div className="mb-1 flex items-center justify-between px-2">
          <span className="text-[12px] font-medium text-[#687080]">Threads</span>
        </div>

        <div className="space-y-0.5">
          {standaloneThreads.length === 0 ? (
            <div className="px-2.5 py-1.5 text-[13px] text-[#687080]">No standalone threads</div>
          ) : (
            standaloneThreads.map((th) => {
              const id = th.summary.thread_id;
              const active = selectedThreadId === id;
              return (
                <button
                  key={id}
                  type="button"
                  onClick={() => {
                    onSelectThread(id);
                    onNavigateView("chat");
                  }}
                  className={`flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-1.5 text-left text-[13px] transition ${
                    active
                      ? "bg-[#262A32] font-medium text-[#ECEEF2]"
                      : "text-[#9AA2B1] hover:bg-[#202329] hover:text-[#ECEEF2]"
                  }`}
                >
                  <span className="truncate">{deriveThreadTitle(th)}</span>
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
