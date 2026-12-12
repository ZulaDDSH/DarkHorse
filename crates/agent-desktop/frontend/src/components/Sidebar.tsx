import { useState } from "react";
import {
  ArrowLeft,
  ArrowRight,
  ChevronDown,
  ChevronRight,
  ChevronsUpDown,
  Folder,
  FolderOpen,
  FolderPlus,
  KeyRound,
  Network,
  PanelLeftClose,
  Plus,
  Search,
  ShieldAlert,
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
  activeView: StudioViewId;
  selectedProjectId: string | null;
  selectedThreadId: string | null;
  canGoBack: boolean;
  canGoForward: boolean;
  onGoBack: () => void;
  onGoForward: () => void;
  onToggleCollapse: () => void;
  onOpenPalette: () => void;
  onSelectProject: (projectId: string) => void;
  onSelectSession: (projectId: string, sessionId: string) => void;
  onSelectThread: (threadId: string) => void;
  onOpenProjectFolder: () => void;
  onCreateThread: () => void;
  onNavigateView: (view: StudioViewId) => void;
}

function formatRelativeTime(iso: string): string {
  const diffMs = Math.max(0, Date.now() - new Date(iso).getTime());
  const mins = Math.floor(diffMs / 60_000);
  if (mins < 1) return "now";
  if (mins < 60) return `${mins}m`;
  const hrs = Math.floor(mins / 60);
  if (hrs < 24) return `${hrs}h`;
  const days = Math.floor(hrs / 24);
  return `${days}d`;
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
    label: "DarkHorse Operator",
    subtitle: harnessConnected ? "Configure a provider" : "Harness disconnected",
  };
}

export function Sidebar({
  snapshot,
  collapsed,
  activeView,
  selectedProjectId,
  selectedThreadId,
  canGoBack,
  canGoForward,
  onGoBack,
  onGoForward,
  onToggleCollapse,
  onOpenPalette,
  onSelectProject,
  onSelectSession,
  onSelectThread,
  onOpenProjectFolder,
  onCreateThread,
  onNavigateView,
}: SidebarProps) {
  const [expandedProjects, setExpandedProjects] = useState<Record<string, boolean>>({});

  if (collapsed) {
    return null;
  }

  const projects: ProjectView[] = snapshot.hierarchy?.projects ?? [];
  const isProjectOpen = (id: string) => expandedProjects[id] ?? true;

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
  const auth = primaryAuthSummary(snapshot.connectors, snapshot.harness_connected);

  const dotClass =
    snapshot.harness_status === "connected"
      ? "bg-emerald-400"
      : snapshot.harness_status === "connecting"
        ? "bg-amber-400 animate-pulse"
        : "bg-rose-400";

  return (
    <aside className="flex h-full w-[260px] shrink-0 flex-col border-r border-white/[0.06] bg-[#111215]">
      <div className="flex items-center justify-between px-3 py-2.5">
        <div className="flex items-center gap-2">
          <img
            src="/darkhorse-logo.jpeg"
            alt="DarkHorse"
            className="h-6 w-6 rounded-md object-cover ring-1 ring-white/15"
          />
          <ChevronDown className="h-3.5 w-3.5 text-slate-500" />
          <span
            className={`ml-0.5 inline-block h-1.5 w-1.5 rounded-full ${dotClass}`}
            title={`Harness: ${snapshot.harness_status}`}
          />
        </div>

        <div className="flex items-center gap-0.5">
          <button
            type="button"
            onClick={onToggleCollapse}
            title="Collapse sidebar"
            className="rounded-md p-1.5 text-slate-400 transition hover:bg-[#1a1c22] hover:text-white"
          >
            <PanelLeftClose className="h-3.5 w-3.5" />
          </button>
          <button
            type="button"
            disabled={!canGoBack}
            onClick={onGoBack}
            title="Back"
            className="rounded-md p-1.5 text-slate-400 transition hover:bg-[#1a1c22] hover:text-white disabled:opacity-30"
          >
            <ArrowLeft className="h-3.5 w-3.5" />
          </button>
          <button
            type="button"
            disabled={!canGoForward}
            onClick={onGoForward}
            title="Forward"
            className="rounded-md p-1.5 text-slate-400 transition hover:bg-[#1a1c22] hover:text-white disabled:opacity-30"
          >
            <ArrowRight className="h-3.5 w-3.5" />
          </button>
          <button
            type="button"
            onClick={onOpenPalette}
            title="Search (Ctrl+K)"
            className="rounded-md p-1.5 text-slate-400 transition hover:bg-[#1a1c22] hover:text-white"
          >
            <Search className="h-3.5 w-3.5" />
          </button>
        </div>
      </div>

      <div className="px-3 pb-2.5">
        <button
          type="button"
          onClick={onCreateThread}
          className="flex w-full items-center justify-center gap-2 rounded-lg border border-white/10 bg-[#1a1c22] px-3 py-2 text-sm font-medium text-slate-100 transition hover:bg-[#22252d]"
        >
          <Plus className="h-4 w-4 text-slate-300" />
          <span>New Conversation</span>
        </button>
      </div>

      <div className="space-y-0.5 px-2 pb-3">
        <button
          type="button"
          onClick={() => onNavigateView("swarm")}
          className={`flex w-full items-center justify-between rounded-lg px-2.5 py-1.5 text-[13px] transition ${
            activeView === "swarm"
              ? "bg-[#22252d] font-medium text-white"
              : "text-slate-300 hover:bg-[#1a1c22]"
          }`}
        >
          <span className="flex items-center gap-2.5">
            <Network className="h-4 w-4 text-slate-400" />
            <span>Swarm Board</span>
          </span>
          {runningCount > 0 && (
            <span className="rounded-full bg-indigo-500/20 px-1.5 py-0.5 font-mono text-[10.5px] font-semibold text-indigo-300">
              {runningCount}
            </span>
          )}
        </button>

        <button
          type="button"
          onClick={() => onNavigateView("connectors")}
          className={`flex w-full items-center justify-between rounded-lg px-2.5 py-1.5 text-[13px] transition ${
            activeView === "connectors"
              ? "bg-[#22252d] font-medium text-white"
              : "text-slate-300 hover:bg-[#1a1c22]"
          }`}
        >
          <span className="flex items-center gap-2.5">
            <KeyRound className="h-4 w-4 text-slate-400" />
            <span>Connectors &amp; MCP</span>
          </span>
        </button>

        <button
          type="button"
          onClick={() => onNavigateView(approvalCount > 0 ? "approvals" : "diffs")}
          className={`flex w-full items-center justify-between rounded-lg px-2.5 py-1.5 text-[13px] transition ${
            activeView === "diffs" || activeView === "approvals"
              ? "bg-[#22252d] font-medium text-white"
              : "text-slate-300 hover:bg-[#1a1c22]"
          }`}
        >
          <span className="flex items-center gap-2.5">
            <ShieldAlert className="h-4 w-4 text-slate-400" />
            <span>Diffs &amp; Approvals</span>
          </span>
          {approvalCount > 0 && (
            <span className="rounded-full bg-amber-500/20 px-1.5 py-0.5 font-mono text-[10.5px] font-semibold text-amber-300">
              {approvalCount}
            </span>
          )}
        </button>
      </div>

      <div className="flex-1 overflow-y-auto px-2 py-1">
        <div className="mb-1 flex items-center justify-between px-2">
          <span className="text-[11px] font-medium text-slate-500">Projects</span>
          <button
            type="button"
            onClick={onOpenProjectFolder}
            title="Open Project Folder"
            className="rounded p-1 text-slate-400 transition hover:bg-[#1a1c22] hover:text-white"
          >
            <FolderPlus className="h-3.5 w-3.5" />
          </button>
        </div>

        {projects.length === 0 ? (
          <button
            type="button"
            onClick={onOpenProjectFolder}
            className="mb-4 flex w-full items-center gap-2 rounded-lg border border-dashed border-white/[0.08] px-2.5 py-2 text-xs text-slate-400 transition hover:border-white/[0.16] hover:bg-[#1a1c22] hover:text-slate-200"
          >
            <FolderPlus className="h-3.5 w-3.5 text-slate-500" />
            <span>Open a project folder...</span>
          </button>
        ) : (
          <div className="mb-4 space-y-0.5">
            {projects.map((pv) => {
              const open = isProjectOpen(pv.project.id);
              const projThreads = pv.sessions.flatMap((sv) =>
                sv.threads.map((th) => ({ thread: th, sessionId: sv.session.id })),
              );
              const projSelected = selectedProjectId === pv.project.id;

              return (
                <div key={pv.project.id}>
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
                    className={`flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-left text-[13px] transition ${
                      projSelected
                        ? "text-white hover:bg-[#1a1c22]"
                        : "text-slate-300 hover:bg-[#1a1c22]"
                    }`}
                  >
                    {open ? (
                      <ChevronDown className="h-3.5 w-3.5 shrink-0 text-slate-500" />
                    ) : (
                      <ChevronRight className="h-3.5 w-3.5 shrink-0 text-slate-500" />
                    )}
                    {open ? (
                      <FolderOpen className="h-3.5 w-3.5 shrink-0 text-slate-400" />
                    ) : (
                      <Folder className="h-3.5 w-3.5 shrink-0 text-slate-400" />
                    )}
                    <span className="truncate font-medium">{pv.project.name}</span>
                  </button>

                  {open && projThreads.length > 0 && (
                    <div className="mt-0.5 space-y-0.5 pl-6">
                      {projThreads.map(({ thread, sessionId }) => {
                        const active = selectedThreadId === thread.id;
                        return (
                          <button
                            key={thread.id}
                            type="button"
                            onClick={() => {
                              onSelectSession(pv.project.id, sessionId);
                              onSelectThread(thread.id);
                              onNavigateView("chat");
                            }}
                            className={`flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-1.5 text-left text-[12.5px] transition ${
                              active
                                ? "bg-[#22252d] font-medium text-white"
                                : "text-slate-400 hover:bg-[#1a1c22] hover:text-slate-200"
                            }`}
                          >
                            <span className="truncate">{thread.title || thread.id}</span>
                            <span className="shrink-0 font-mono text-[10.5px] text-slate-500">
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
          <span className="text-[11px] font-medium text-slate-500">Conversations</span>
          <button
            type="button"
            onClick={onCreateThread}
            title="New Conversation"
            className="rounded p-1 text-slate-400 transition hover:bg-[#1a1c22] hover:text-white"
          >
            <Plus className="h-3.5 w-3.5" />
          </button>
        </div>

        <div className="space-y-0.5">
          {standaloneThreads.length === 0 ? (
            <div className="px-2.5 py-1.5 text-xs text-slate-500">
              No standalone conversations
            </div>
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
                  className={`flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-1.5 text-left text-[12.5px] transition ${
                    active
                      ? "bg-[#22252d] font-medium text-white"
                      : "text-slate-400 hover:bg-[#1a1c22] hover:text-slate-200"
                  }`}
                >
                  <span className="truncate">{th.summary.title || id}</span>
                  <span className="shrink-0 font-mono text-[10.5px] text-slate-500">
                    {formatRelativeTime(th.summary.updated_at)}
                  </span>
                </button>
              );
            })
          )}
        </div>
      </div>

      <div className="border-t border-white/[0.06] p-2.5">
        <button
          type="button"
          onClick={() => onNavigateView("connectors")}
          className="flex w-full items-center justify-between gap-2 rounded-lg px-2 py-1.5 text-left transition hover:bg-[#1a1c22]"
        >
          <div className="flex min-w-0 items-center gap-2.5">
            <div className="flex h-7 w-7 shrink-0 items-center justify-center rounded-full bg-indigo-500/20 text-xs font-semibold text-indigo-300 ring-1 ring-indigo-500/30">
              {auth.label.slice(0, 1).toUpperCase()}
            </div>
            <div className="min-w-0">
              <div className="flex items-center gap-1.5">
                <span className="truncate text-xs font-medium text-slate-100">
                  {auth.label}
                </span>
                <span className="shrink-0 rounded bg-white/[0.08] px-1.5 py-0.5 text-[10px] font-medium text-slate-300">
                  {auth.badge}
                </span>
              </div>
              <div className="truncate text-[11px] text-slate-500">{auth.subtitle}</div>
            </div>
          </div>
          <ChevronsUpDown className="h-3.5 w-3.5 shrink-0 text-slate-500" />
        </button>
      </div>
    </aside>
  );
}
