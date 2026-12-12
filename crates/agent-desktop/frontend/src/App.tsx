import { useCallback, useEffect, useMemo, useState } from "react";
import {
  FileDiff,
  KeyRound,
  MessageSquare,
  Network,
  PanelLeftOpen,
  PanelRightOpen,
  ShieldAlert,
  WifiOff,
} from "lucide-react";
import { ApprovalModal } from "./components/ApprovalModal";
import { CommandPalette } from "./components/CommandPalette";
import { InspectorDrawer } from "./components/InspectorDrawer";
import { Sidebar } from "./components/Sidebar";
import {
  createOfflineSnapshot,
  getSnapshot,
  listenHarnessEvents,
  sendRpc,
} from "./lib/tauri";
import type {
  ApprovalDecision,
  SessionView,
  StudioSnapshot,
  StudioViewId,
} from "./lib/types";
import { ApprovalsView } from "./views/ApprovalsView";
import { ChatView } from "./views/ChatView";
import { ConnectorsView } from "./views/ConnectorsView";
import { DiffsView } from "./views/DiffsView";
import { SwarmBoardView } from "./views/SwarmBoardView";

interface ToastState {
  message: string;
  isError: boolean;
}

export function App() {
  const [snapshot, setSnapshot] = useState<StudioSnapshot>(() => createOfflineSnapshot());
  const [activeView, setActiveView] = useState<StudioViewId>("swarm");
  const [sidebarCollapsed, setSidebarCollapsed] = useState(false);
  const [inspectorOpen, setInspectorOpen] = useState(true);
  const [paletteOpen, setPaletteOpen] = useState(false);

  const [selectedProjectId, setSelectedProjectId] = useState<string | null>(null);
  const [selectedSessionId, setSelectedSessionId] = useState<string | null>(null);
  const [selectedThreadId, setSelectedThreadId] = useState<string | null>(null);
  const [dismissedApprovalIds, setDismissedApprovalIds] = useState<Record<string, boolean>>({});
  const [toast, setToast] = useState<ToastState | null>(null);

  const showToast = useCallback((message: string, isError = false) => {
    setToast({ message, isError });
  }, []);

  useEffect(() => {
    if (!toast) return;
    const id = window.setTimeout(() => setToast(null), 4200);
    return () => window.clearTimeout(id);
  }, [toast]);

  const applySnapshot = useCallback((next: StudioSnapshot) => {
    setSnapshot(next);
    setSelectedThreadId((prev) => prev ?? next.threads[0]?.summary.thread_id ?? null);
    const firstProj = next.hierarchy?.projects[0];
    if (firstProj) {
      setSelectedProjectId((prev) => prev ?? firstProj.project.id);
      if (firstProj.sessions[0]) {
        setSelectedSessionId((prev) => prev ?? firstProj.sessions[0].session.id);
      }
    }
  }, []);

  const refreshSnapshot = useCallback(async () => {
    try {
      const next = await getSnapshot();
      applySnapshot(next);
    } catch (err) {
      showToast(err instanceof Error ? err.message : String(err), true);
    }
  }, [applySnapshot, showToast]);

  useEffect(() => {
    void refreshSnapshot();
    let unlisten: (() => void) | null = null;
    void listenHarnessEvents(applySnapshot).then((fn) => {
      unlisten = fn;
    });
    return () => {
      if (unlisten) unlisten();
    };
  }, [applySnapshot, refreshSnapshot]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setPaletteOpen((v) => !v);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  const activeSession = useMemo<SessionView | null>(() => {
    for (const pv of snapshot.hierarchy?.projects ?? []) {
      for (const sv of pv.sessions) {
        if (sv.session.id === selectedSessionId) return sv;
      }
    }
    return snapshot.hierarchy?.projects[0]?.sessions[0] ?? null;
  }, [snapshot.hierarchy, selectedSessionId]);

  const activeModalApproval = useMemo(() => {
    return (
      snapshot.pending_approvals.find((a) => !dismissedApprovalIds[a.request.id]) ?? null
    );
  }, [snapshot.pending_approvals, dismissedApprovalIds]);

  const runRpcAction = useCallback(
    async (
      method: string,
      params: Record<string, unknown> | null,
      successMsg?: string,
    ) => {
      try {
        const res = await sendRpc(method, params);
        if (successMsg) showToast(successMsg);
        await refreshSnapshot();
        return res;
      } catch (err) {
        showToast(err instanceof Error ? err.message : String(err), true);
        return null;
      }
    },
    [refreshSnapshot, showToast],
  );

  const handleCreateProject = useCallback(async () => {
    const workspaceRoot = snapshot.workspace || ".";
    await runRpcAction(
      "project/create",
      {
        name: "DarkHorse Project",
        workspace_root: workspaceRoot,
        rules_files: ["AGENTS.md"],
      },
      "Created project",
    );
  }, [runRpcAction, snapshot.workspace]);

  const handleCreateSession = useCallback(
    async (projectId: string) => {
      await runRpcAction(
        "session/create",
        { project_id: projectId, title: "Studio Session" },
        "Created session",
      );
    },
    [runRpcAction],
  );

  const handleCreateThread = useCallback(async () => {
    const res = await runRpcAction(
      "thread/create",
      { title: "New Studio Thread", workspace_dir: snapshot.workspace ?? undefined },
      "Created thread",
    );
    const createdId = (res?.result as { thread?: { thread_id?: string } } | undefined)?.thread
      ?.thread_id;
    if (createdId) {
      setSelectedThreadId(createdId);
      setActiveView("chat");
    }
  }, [runRpcAction, snapshot.workspace]);

  const handleSendPrompt = useCallback(
    async (threadId: string, prompt: string) => {
      await runRpcAction("turn/start", { thread_id: threadId, input: prompt });
    },
    [runRpcAction],
  );

  const handleCancelTurn = useCallback(
    async (threadId: string, turnId: string) => {
      await runRpcAction(
        "turn/cancel",
        { thread_id: threadId, turn_id: turnId },
        "Turn cancellation requested",
      );
    },
    [runRpcAction],
  );

  const handlePlanDag = useCallback(
    async (prompt: string) => {
      if (!activeSession) {
        showToast("Select or create a session first", true);
        return;
      }
      await runRpcAction(
        "control/plan",
        { session_id: activeSession.session.id, prompt },
        "Planned session Task DAG",
      );
    },
    [activeSession, runRpcAction, showToast],
  );

  const handleRunControl = useCallback(async () => {
    if (!activeSession) {
      showToast("Select or create a session first", true);
      return;
    }
    await runRpcAction(
      "control/run",
      { session_id: activeSession.session.id },
      "Dispatched MasterController run",
    );
  }, [activeSession, runRpcAction, showToast]);

  const handleRunSwarm = useCallback(
    async (objective: string) => {
      const threadId = selectedThreadId ?? snapshot.threads[0]?.summary.thread_id ?? "default";
      await runRpcAction(
        "swarm/run",
        { thread_id: threadId, objective },
        "Swarm run started",
      );
    },
    [runRpcAction, selectedThreadId, snapshot.threads],
  );

  const handleApprovalRespond = useCallback(
    async (approvalId: string, decision: ApprovalDecision) => {
      await runRpcAction(
        "approval/respond",
        { approval_id: approvalId, decision },
        `Approval decision sent: ${decision.decision}`,
      );
    },
    [runRpcAction],
  );

  const handleRefreshConnectors = useCallback(async () => {
    await runRpcAction("connector/status", {}, "Connector status refreshed");
  }, [runRpcAction]);

  const handleRefreshMcp = useCallback(async () => {
    await runRpcAction("mcp/list", { include_disabled: true }, "MCP server list refreshed");
  }, [runRpcAction]);

  const handleToggleMcp = useCallback(
    async (name: string, enabled: boolean) => {
      await runRpcAction(
        "mcp/toggle",
        { name, enabled },
        `MCP server ${name} ${enabled ? "enabled" : "disabled"}`,
      );
    },
    [runRpcAction],
  );

  const navTabs: {
    id: StudioViewId;
    label: string;
    icon: JSX.Element;
    badge?: number;
    alert?: boolean;
  }[] = [
    {
      id: "chat",
      label: "Chat",
      icon: <MessageSquare className="h-3.5 w-3.5" />,
      badge: snapshot.threads.length,
    },
    {
      id: "swarm",
      label: "Swarm Board",
      icon: <Network className="h-3.5 w-3.5" />,
      badge: snapshot.tasks.filter((t) => t.status === "running").length,
    },
    {
      id: "diffs",
      label: "Diffs",
      icon: <FileDiff className="h-3.5 w-3.5" />,
      badge: snapshot.diffs.length,
    },
    {
      id: "approvals",
      label: "Approvals",
      icon: <ShieldAlert className="h-3.5 w-3.5" />,
      badge: snapshot.pending_approvals.length,
      alert: snapshot.pending_approvals.length > 0,
    },
    {
      id: "connectors",
      label: "Connectors & MCP",
      icon: <KeyRound className="h-3.5 w-3.5" />,
    },
  ];

  return (
    <div className="flex h-screen w-screen overflow-hidden bg-[#0b0c10] text-[#e8eaf0]">
      <Sidebar
        snapshot={snapshot}
        collapsed={sidebarCollapsed}
        selectedProjectId={selectedProjectId}
        selectedSessionId={selectedSessionId}
        selectedThreadId={selectedThreadId}
        onToggleCollapse={() => setSidebarCollapsed(true)}
        onOpenPalette={() => setPaletteOpen(true)}
        onSelectProject={(pid) => setSelectedProjectId(pid)}
        onSelectSession={(pid, sid) => {
          setSelectedProjectId(pid);
          setSelectedSessionId(sid);
        }}
        onSelectThread={(tid) => setSelectedThreadId(tid)}
        onCreateProject={() => void handleCreateProject()}
        onCreateSession={(pid) => void handleCreateSession(pid)}
        onCreateThread={() => void handleCreateThread()}
        onNavigateView={setActiveView}
      />

      <div className="flex min-w-0 flex-1 flex-col">
        <header className="flex items-center justify-between gap-3 border-b border-white/[0.07] bg-[#0e1016] px-4 py-2">
          <div className="flex items-center gap-2">
            {sidebarCollapsed && (
              <button
                type="button"
                onClick={() => setSidebarCollapsed(false)}
                title="Expand sidebar"
                className="rounded-md p-1.5 text-slate-400 transition hover:bg-[#1b1f2b] hover:text-white"
              >
                <PanelLeftOpen className="h-4 w-4" />
              </button>
            )}
            <nav className="flex items-center gap-1" aria-label="Primary studio views">
              {navTabs.map((tab) => {
                const active = activeView === tab.id;
                return (
                  <button
                    key={tab.id}
                    type="button"
                    onClick={() => setActiveView(tab.id)}
                    className={`inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium transition ${
                      active
                        ? "border border-white/[0.1] bg-[#1b1f2b] text-white"
                        : "border border-transparent text-slate-400 hover:bg-[#141720] hover:text-slate-200"
                    }`}
                  >
                    {tab.icon}
                    <span>{tab.label}</span>
                    {typeof tab.badge === "number" && tab.badge > 0 && (
                      <span
                        className={`rounded-full px-1.5 py-0.5 font-mono text-[10px] ${
                          tab.alert
                            ? "bg-amber-500/20 text-amber-300"
                            : "bg-white/[0.07] text-slate-300"
                        }`}
                      >
                        {tab.badge}
                      </span>
                    )}
                  </button>
                );
              })}
            </nav>
          </div>

          <button
            type="button"
            onClick={() => setInspectorOpen((v) => !v)}
            title="Toggle Session Inspector"
            className={`inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1.5 text-xs font-medium transition ${
              inspectorOpen
                ? "border-indigo-500/35 bg-indigo-500/15 text-indigo-200"
                : "border-white/[0.08] bg-[#141720] text-slate-400 hover:text-white"
            }`}
          >
            <PanelRightOpen className="h-3.5 w-3.5" />
            <span>Inspector</span>
          </button>
        </header>

        {!snapshot.harness_connected && (
          <div className="flex items-center justify-between gap-3 border-b border-amber-500/25 bg-amber-500/10 px-4 py-2 text-xs text-amber-200">
            <div className="flex items-center gap-2">
              <WifiOff className="h-3.5 w-3.5 shrink-0 text-amber-300" />
              <span>
                <strong>Harness Offline / Disconnected</strong> (
                <span className="font-mono">{snapshot.harness_url}</span>)
                {snapshot.last_error ? ` — ${snapshot.last_error}` : ""}
              </span>
            </div>
            <span className="shrink-0 text-[11px] text-amber-300/80">
              Live RPCs require a running agent-harness
            </span>
          </div>
        )}

        <main className="min-h-0 flex-1 overflow-hidden">
          {activeView === "chat" && (
            <ChatView
              threads={snapshot.threads}
              selectedThreadId={selectedThreadId}
              activeSession={activeSession}
              onSelectThread={setSelectedThreadId}
              onCreateThread={handleCreateThread}
              onSendPrompt={handleSendPrompt}
              onCancelTurn={handleCancelTurn}
              onPlanDag={handlePlanDag}
              onRunControl={handleRunControl}
            />
          )}
          {activeView === "swarm" && (
            <SwarmBoardView
              snapshot={snapshot}
              activeSession={activeSession}
              onRunSwarm={handleRunSwarm}
            />
          )}
          {activeView === "diffs" && (
            <DiffsView
              diffs={snapshot.diffs}
              planMarkdown={snapshot.plan_markdown}
              activeSession={activeSession}
            />
          )}
          {activeView === "approvals" && (
            <ApprovalsView
              approvals={snapshot.pending_approvals}
              onRespond={handleApprovalRespond}
            />
          )}
          {activeView === "connectors" && (
            <ConnectorsView
              connectors={snapshot.connectors}
              mcpServers={snapshot.mcp_servers}
              onRefreshConnectors={handleRefreshConnectors}
              onRefreshMcp={handleRefreshMcp}
              onToggleMcp={handleToggleMcp}
            />
          )}
        </main>
      </div>

      <InspectorDrawer
        open={inspectorOpen}
        snapshot={snapshot}
        activeSession={activeSession}
        onClose={() => setInspectorOpen(false)}
      />

      <ApprovalModal
        approval={activeModalApproval}
        onRespond={handleApprovalRespond}
        onDismiss={() => {
          if (activeModalApproval) {
            setDismissedApprovalIds((prev) => ({
              ...prev,
              [activeModalApproval.request.id]: true,
            }));
          }
        }}
      />

      <CommandPalette
        open={paletteOpen}
        snapshot={snapshot}
        onClose={() => setPaletteOpen(false)}
        onNavigateView={setActiveView}
        onSelectThread={setSelectedThreadId}
        onSelectSession={(pid, sid) => {
          setSelectedProjectId(pid);
          setSelectedSessionId(sid);
        }}
        onCreateThread={() => void handleCreateThread()}
        onRefresh={() => void refreshSnapshot()}
      />

      {toast && (
        <div
          role="status"
          className={`fixed right-5 bottom-5 z-50 max-w-md rounded-lg border px-3.5 py-2.5 text-xs shadow-xl ${
            toast.isError
              ? "border-rose-500/40 bg-[#1f1318] text-rose-200"
              : "border-white/[0.12] bg-[#1b1f2b] text-slate-100"
          }`}
        >
          {toast.message}
        </div>
      )}
    </div>
  );
}
