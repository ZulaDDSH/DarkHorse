import { useState } from "react";
import {
  ChevronDown,
  ChevronRight,
  Cpu,
  FolderGit2,
  GitBranch,
  KeyRound,
  Layers,
  MessageSquare,
  PanelLeftClose,
  Plus,
  Search,
  ShieldCheck,
  Sparkles,
} from "lucide-react";
import type {
  ConnectorStatus,
  ProjectView,
  StudioSnapshot,
  StudioViewId,
} from "../lib/types";

interface SidebarProps {
  snapshot: StudioSnapshot;
  collapsed: boolean;
  selectedProjectId: string | null;
  selectedSessionId: string | null;
  selectedThreadId: string | null;
  onToggleCollapse: () => void;
  onOpenPalette: () => void;
  onSelectProject: (projectId: string) => void;
  onSelectSession: (projectId: string, sessionId: string) => void;
  onSelectThread: (threadId: string) => void;
  onCreateProject: () => void;
  onCreateSession: (projectId: string) => void;
  onCreateThread: () => void;
  onNavigateView: (view: StudioViewId) => void;
}

function summarizeConnectors(connectors: ConnectorStatus[]): string {
  const active = connectors.filter((c) => c.connected);
  if (active.length === 0) return "No connectors active";
  return `${active.length}/${connectors.length} connectors live`;
}

export function Sidebar({
  snapshot,
  collapsed,
  selectedProjectId,
  selectedSessionId,
  selectedThreadId,
  onToggleCollapse,
  onOpenPalette,
  onSelectProject,
  onSelectSession,
  onSelectThread,
  onCreateProject,
  onCreateSession,
  onCreateThread,
  onNavigateView,
}: SidebarProps) {
  const [expandedProjects, setExpandedProjects] = useState<Record<string, boolean>>({});
  const [expandedSessions, setExpandedSessions] = useState<Record<string, boolean>>({});

  if (collapsed) {
    return null;
  }

  const projects: ProjectView[] = snapshot.hierarchy?.projects ?? [];

  const isProjectOpen = (id: string) => expandedProjects[id] ?? true;
  const isSessionOpen = (id: string) => expandedSessions[id] ?? true;

  const statusColor =
    snapshot.harness_status === "connected"
      ? "bg-emerald-400 shadow-[0_0_8px_rgba(52,211,153,0.75)]"
      : snapshot.harness_status === "connecting"
        ? "bg-amber-400 animate-pulse"
        : "bg-rose-400";

  const statusText =
    snapshot.harness_status === "connected"
      ? "Harness Connected"
      : snapshot.harness_status === "connecting"
        ? "Reconnecting..."
        : "Harness Offline";

  return (
    <aside className="flex h-full w-[260px] shrink-0 flex-col border-r border-white/[0.07] bg-[#101218]">
      <div className="flex items-center justify-between border-b border-white/[0.07] px-3.5 py-3">
        <div className="flex items-center gap-2.5">
          <div className="flex h-7 w-7 items-center justify-center rounded-lg bg-gradient-to-br from-indigo-500 to-sky-400 text-xs font-extrabold text-[#0b0c10] shadow-sm">
            DH
          </div>
          <div className="leading-tight">
            <div className="text-[13.5px] font-semibold tracking-tight text-white">
              DarkHorse
            </div>
            <div className="flex items-center gap-1.5 text-[11px] text-slate-400">
              <span className={`inline-block h-1.5 w-1.5 rounded-full ${statusColor}`} />
              <span>{statusText}</span>
            </div>
          </div>
        </div>
        <button
          type="button"
          onClick={onToggleCollapse}
          title="Collapse sidebar"
          className="rounded-md p-1.5 text-slate-400 transition hover:bg-[#1b1f2b] hover:text-white"
        >
          <PanelLeftClose className="h-4 w-4" />
        </button>
      </div>

      <div className="px-3 pt-3 pb-2">
        <button
          type="button"
          onClick={onOpenPalette}
          className="flex w-full items-center justify-between rounded-lg border border-white/[0.07] bg-[#141720] px-2.5 py-1.5 text-xs text-slate-400 transition hover:border-white/[0.14] hover:bg-[#1b1f2b] hover:text-slate-200"
        >
          <span className="flex items-center gap-2">
            <Search className="h-3.5 w-3.5" />
            <span>Quick jump...</span>
          </span>
          <kbd className="rounded border border-white/[0.1] bg-[#0b0c10] px-1.5 py-0.5 font-mono text-[10px] text-slate-400">
            Ctrl+K
          </kbd>
        </button>
      </div>

      <div className="flex-1 overflow-y-auto px-2.5 py-2">
        <div className="mb-1.5 flex items-center justify-between px-1.5">
          <span className="text-[10.5px] font-semibold uppercase tracking-wider text-slate-500">
            Projects &amp; Sessions
          </span>
          <div className="flex items-center gap-1">
            <button
              type="button"
              onClick={onCreateProject}
              title="New Project"
              className="rounded p-1 text-slate-400 transition hover:bg-[#1b1f2b] hover:text-white"
            >
              <Plus className="h-3.5 w-3.5" />
            </button>
          </div>
        </div>

        {projects.length === 0 ? (
          <div className="mb-4 rounded-lg border border-dashed border-white/[0.08] bg-[#141720]/50 p-3 text-xs text-slate-400">
            No projects loaded yet.
            <button
              type="button"
              onClick={onCreateProject}
              className="mt-2 flex w-full items-center justify-center gap-1.5 rounded-md border border-indigo-500/30 bg-indigo-500/15 px-2 py-1 text-[11.5px] font-medium text-indigo-300 transition hover:bg-indigo-500/25"
            >
              <Plus className="h-3 w-3" /> New Project
            </button>
          </div>
        ) : (
          <div className="mb-4 space-y-1">
            {projects.map((pv) => {
              const pOpen = isProjectOpen(pv.project.id);
              const pSelected = selectedProjectId === pv.project.id;
              return (
                <div key={pv.project.id} className="space-y-0.5">
                  <div
                    className={`group flex items-center justify-between rounded-md px-1.5 py-1.5 text-xs transition ${
                      pSelected
                        ? "bg-[#1b1f2b] text-white"
                        : "text-slate-300 hover:bg-[#141720]"
                    }`}
                  >
                    <button
                      type="button"
                      onClick={() => {
                        setExpandedProjects((prev) => ({
                          ...prev,
                          [pv.project.id]: !pOpen,
                        }));
                        onSelectProject(pv.project.id);
                      }}
                      className="flex min-w-0 flex-1 items-center gap-1.5 text-left"
                    >
                      {pOpen ? (
                        <ChevronDown className="h-3.5 w-3.5 shrink-0 text-slate-500" />
                      ) : (
                        <ChevronRight className="h-3.5 w-3.5 shrink-0 text-slate-500" />
                      )}
                      <FolderGit2 className="h-3.5 w-3.5 shrink-0 text-indigo-400" />
                      <span className="truncate font-medium">{pv.project.name}</span>
                    </button>
                    <button
                      type="button"
                      onClick={() => onCreateSession(pv.project.id)}
                      title="New Session"
                      className="rounded p-0.5 text-slate-500 opacity-0 transition hover:bg-white/[0.08] hover:text-white group-hover:opacity-100"
                    >
                      <Plus className="h-3 w-3" />
                    </button>
                  </div>

                  {pOpen && (
                    <div className="ml-3 space-y-1 border-l border-white/[0.06] pl-2">
                      {pv.sessions.map((sv) => {
                        const sOpen = isSessionOpen(sv.session.id);
                        const sSelected = selectedSessionId === sv.session.id;
                        const tokMax = sv.session.budget.max_total_tokens || 1;
                        const tokPct = Math.min(
                          100,
                          Math.round((sv.session.budget.tokens_used / tokMax) * 100),
                        );
                        return (
                          <div key={sv.session.id} className="space-y-0.5">
                            <button
                              type="button"
                              onClick={() => {
                                setExpandedSessions((prev) => ({
                                  ...prev,
                                  [sv.session.id]: !sOpen,
                                }));
                                onSelectSession(pv.project.id, sv.session.id);
                              }}
                              className={`flex w-full flex-col rounded-md px-2 py-1.5 text-left transition ${
                                sSelected
                                  ? "bg-indigo-500/15 text-indigo-200"
                                  : "text-slate-300 hover:bg-[#141720]"
                              }`}
                            >
                              <div className="flex items-center justify-between gap-1.5 text-xs">
                                <span className="flex min-w-0 items-center gap-1.5">
                                  <Layers className="h-3 w-3 shrink-0 text-sky-400" />
                                  <span className="truncate font-medium">
                                    {sv.session.title}
                                  </span>
                                </span>
                                <span className="shrink-0 rounded bg-white/[0.06] px-1.5 py-0.5 text-[10px] capitalize text-slate-400">
                                  {sv.session.status}
                                </span>
                              </div>
                              <div className="mt-1.5 h-1 w-full overflow-hidden rounded-full bg-[#0b0c10]">
                                <div
                                  className="h-full rounded-full bg-gradient-to-r from-indigo-500 to-emerald-400 transition-all"
                                  style={{ width: `${tokPct}%` }}
                                />
                              </div>
                            </button>

                            {sOpen && sv.threads.length > 0 && (
                              <div className="ml-2 space-y-0.5 border-l border-white/[0.06] pl-2">
                                {sv.threads.map((th) => {
                                  const active = selectedThreadId === th.id;
                                  return (
                                    <button
                                      key={th.id}
                                      type="button"
                                      onClick={() => {
                                        onSelectThread(th.id);
                                        onNavigateView("chat");
                                      }}
                                      className={`flex w-full items-center gap-1.5 rounded-md px-2 py-1 text-left text-[11.5px] transition ${
                                        active
                                          ? "bg-[#1b1f2b] text-white"
                                          : "text-slate-400 hover:bg-[#141720] hover:text-slate-200"
                                      }`}
                                    >
                                      {th.role === "master" ? (
                                        <Sparkles className="h-3 w-3 shrink-0 text-violet-400" />
                                      ) : (
                                        <Cpu className="h-3 w-3 shrink-0 text-emerald-400" />
                                      )}
                                      <span className="truncate">{th.title || th.id}</span>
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
                </div>
              );
            })}
          </div>
        )}

        <div className="mb-1.5 flex items-center justify-between px-1.5">
          <span className="text-[10.5px] font-semibold uppercase tracking-wider text-slate-500">
            Threads ({snapshot.threads.length})
          </span>
          <button
            type="button"
            onClick={onCreateThread}
            title="New Thread"
            className="rounded p-1 text-slate-400 transition hover:bg-[#1b1f2b] hover:text-white"
          >
            <Plus className="h-3.5 w-3.5" />
          </button>
        </div>
        <div className="space-y-0.5">
          {snapshot.threads.length === 0 ? (
            <div className="px-2 py-1.5 text-xs text-slate-500">No active threads</div>
          ) : (
            snapshot.threads.map((th) => {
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
                  className={`flex w-full items-center justify-between gap-2 rounded-md px-2 py-1.5 text-left text-xs transition ${
                    active
                      ? "bg-[#1b1f2b] text-white"
                      : "text-slate-400 hover:bg-[#141720] hover:text-slate-200"
                  }`}
                >
                  <span className="flex min-w-0 items-center gap-1.5">
                    <MessageSquare className="h-3.5 w-3.5 shrink-0 text-slate-500" />
                    <span className="truncate">{th.summary.title || id}</span>
                  </span>
                  <span className="shrink-0 font-mono text-[10px] text-slate-500">
                    {th.summary.turn_count}t
                  </span>
                </button>
              );
            })
          )}
        </div>
      </div>

      <div className="border-t border-white/[0.07] p-2.5">
        <button
          type="button"
          onClick={() => onNavigateView("connectors")}
          className="flex w-full items-center justify-between rounded-lg border border-white/[0.07] bg-[#141720] px-2.5 py-2 text-left text-xs transition hover:border-white/[0.15] hover:bg-[#1b1f2b]"
        >
          <span className="flex items-center gap-2 text-slate-300">
            <KeyRound className="h-3.5 w-3.5 text-indigo-400" />
            <span className="truncate font-medium">
              {summarizeConnectors(snapshot.connectors)}
            </span>
          </span>
          <span className="flex items-center gap-1 text-[10.5px] text-slate-500">
            <GitBranch className="h-3 w-3" />
            <ShieldCheck className="h-3 w-3 text-emerald-400" />
          </span>
        </button>
      </div>
    </aside>
  );
}
