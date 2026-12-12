import { useCallback, useEffect, useMemo, useState } from "react";
import {
  FileDiff,
  FolderOpen,
  KeyRound,
  MessageSquare,
  Network,
  PanelLeftOpen,
  PanelRightOpen,
  ShieldAlert,
  WifiOff,
  X,
} from "lucide-react";
import { ApprovalModal } from "./components/ApprovalModal";
import { CommandPalette } from "./components/CommandPalette";
import { InspectorDrawer } from "./components/InspectorDrawer";
import { Sidebar } from "./components/Sidebar";
import {
  createOfflineSnapshot,
  getSnapshot,
  isTauriRuntime,
  listenHarnessEvents,
  openExternalUrl,
  pickFolder,
  sendRpc,
} from "./lib/tauri";
import type {
  ApprovalDecision,
  AuthMode,
  McpServerConfig,
  ProviderKind,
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

function folderBasename(path: string): string {
  const cleaned = path.replace(/[\\/]+$/, "");
  const parts = cleaned.split(/[\\/]/);
  return parts[parts.length - 1] || "DarkHorse Project";
}

export function App() {
  const [snapshot, setSnapshot] = useState<StudioSnapshot>(() => createOfflineSnapshot());
  const [viewHistory, setViewHistory] = useState<StudioViewId[]>(["swarm"]);
  const [historyIndex, setHistoryIndex] = useState(0);
  const activeView = viewHistory[historyIndex] ?? "swarm";

  const [sidebarCollapsed, setSidebarCollapsed] = useState(false);
  const [inspectorOpen, setInspectorOpen] = useState(true);
  const [paletteOpen, setPaletteOpen] = useState(false);

  const [selectedProjectId, setSelectedProjectId] = useState<string | null>(null);
  const [selectedSessionId, setSelectedSessionId] = useState<string | null>(null);
  const [selectedThreadId, setSelectedThreadId] = useState<string | null>(null);
  const [dismissedApprovalIds, setDismissedApprovalIds] = useState<Record<string, boolean>>({});
  const [toast, setToast] = useState<ToastState | null>(null);

  const [folderModalOpen, setFolderModalOpen] = useState(false);
  const [folderPathInput, setFolderPathInput] = useState("");

  const [splashFading, setSplashFading] = useState(false);
  const [splashMounted, setSplashMounted] = useState(true);

  const navigateView = useCallback((view: StudioViewId) => {
    setViewHistory((prev) => {
      const sliced = prev.slice(0, historyIndex + 1);
      if (sliced[sliced.length - 1] === view) return sliced;
      const next = [...sliced, view];
      setHistoryIndex(next.length - 1);
      return next;
    });
  }, [historyIndex]);

  const goBack = useCallback(() => {
    setHistoryIndex((idx) => Math.max(0, idx - 1));
  }, []);

  const goForward = useCallback(() => {
    setHistoryIndex((idx) => Math.min(viewHistory.length - 1, idx + 1));
  }, [viewHistory.length]);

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
    const minDelay = new Promise<void>((resolve) => {
      window.setTimeout(resolve, 650);
    });
    let fadeTimer: number | null = null;
    void Promise.all([refreshSnapshot(), minDelay]).then(() => {
      setSplashFading(true);
      fadeTimer = window.setTimeout(() => setSplashMounted(false), 320);
    });

    let unlisten: (() => void) | null = null;
    void listenHarnessEvents(applySnapshot).then((fn) => {
      unlisten = fn;
    });
    return () => {
      if (fadeTimer !== null) window.clearTimeout(fadeTimer);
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

  const createProjectFromPath = useCallback(
    async (folderPath: string) => {
      const trimmed = folderPath.trim();
      if (!trimmed) return;
      const name = folderBasename(trimmed);
      const projRes = await runRpcAction(
        "project/create",
        { name, workspace_root: trimmed },
        `Opened project "${name}"`,
      );
      const projectId = (projRes?.result as { project?: { id?: string } } | undefined)?.project
        ?.id;
      if (projectId) {
        setSelectedProjectId(projectId);
        const sessRes = await runRpcAction("session/create", {
          project_id: projectId,
          title: `${name} Session`,
        });
        const sessionId = (sessRes?.result as { session?: { id?: string } } | undefined)?.session
          ?.id;
        if (sessionId) {
          setSelectedSessionId(sessionId);
        }
        const thRes = await runRpcAction("thread/create", {
          title: `${name} Master`,
          workspace_dir: trimmed,
        });
        const threadId = (thRes?.result as { thread?: { thread_id?: string } } | undefined)
          ?.thread?.thread_id;
        if (threadId) {
          setSelectedThreadId(threadId);
        }
        navigateView("chat");
      }
    },
    [navigateView, runRpcAction],
  );

  const handleOpenProjectFolder = useCallback(async () => {
    if (!isTauriRuntime()) {
      setFolderPathInput(snapshot.workspace ?? "");
      setFolderModalOpen(true);
      return;
    }
    try {
      const picked = await pickFolder();
      if (picked) {
        await createProjectFromPath(picked);
      }
    } catch (err) {
      showToast(err instanceof Error ? err.message : String(err), true);
    }
  }, [createProjectFromPath, showToast, snapshot.workspace]);

  const handleCreateThread = useCallback(async () => {
    const res = await runRpcAction(
      "thread/create",
      { title: "New Conversation", workspace_dir: snapshot.workspace ?? undefined },
      "Started new conversation",
    );
    const createdId = (res?.result as { thread?: { thread_id?: string } } | undefined)?.thread
      ?.thread_id;
    if (createdId) {
      setSelectedThreadId(createdId);
      navigateView("chat");
    }
  }, [navigateView, runRpcAction, snapshot.workspace]);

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
        showToast("Open a project or select a session first", true);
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
      showToast("Open a project or select a session first", true);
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

  const handleConfigureConnector = useCallback(
    async (params: {
      provider: ProviderKind;
      auth_mode: AuthMode;
      api_key?: string;
      base_url?: string;
      cli_binary?: string;
    }) => {
      await runRpcAction("connector/configure", params, "Connector configuration saved");
    },
    [runRpcAction],
  );

  const handleLogoutConnector = useCallback(
    async (provider: ProviderKind) => {
      await runRpcAction("connector/logout", { provider }, "Signed out of connector");
    },
    [runRpcAction],
  );

  const handleStartOAuth = useCallback(
    async (params: {
      provider: ProviderKind;
      client_id?: string;
      auth_url?: string;
      token_url?: string;
      scopes: string[];
    }) => {
      const res = await runRpcAction("connector/oauth_start", params);
      const authUrl = (res?.result as { auth_url?: string } | undefined)?.auth_url;
      if (authUrl) {
        try {
          await openExternalUrl(authUrl);
          showToast("Opened OAuth sign-in in your browser");
        } catch (err) {
          showToast(err instanceof Error ? err.message : String(err), true);
        }
      }
    },
    [runRpcAction, showToast],
  );

  const handleAddMcp = useCallback(
    async (config: McpServerConfig) => {
      await runRpcAction("mcp/add", { config }, `Added MCP server "${config.name}"`);
    },
    [runRpcAction],
  );

  const handleRemoveMcp = useCallback(
    async (name: string) => {
      await runRpcAction("mcp/remove", { name }, `Removed MCP server "${name}"`);
    },
    [runRpcAction],
  );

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
        activeView={activeView}
        selectedProjectId={selectedProjectId}
        selectedThreadId={selectedThreadId}
        canGoBack={historyIndex > 0}
        canGoForward={historyIndex < viewHistory.length - 1}
        onGoBack={goBack}
        onGoForward={goForward}
        onToggleCollapse={() => setSidebarCollapsed(true)}
        onOpenPalette={() => setPaletteOpen(true)}
        onSelectProject={(pid) => setSelectedProjectId(pid)}
        onSelectSession={(pid, sid) => {
          setSelectedProjectId(pid);
          setSelectedSessionId(sid);
        }}
        onSelectThread={(tid) => setSelectedThreadId(tid)}
        onOpenProjectFolder={() => void handleOpenProjectFolder()}
        onCreateThread={() => void handleCreateThread()}
        onNavigateView={navigateView}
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
                    onClick={() => navigateView(tab.id)}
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
              onRefreshConnectors={() =>
                runRpcAction("connector/status", {}, "Connector status refreshed").then(() => {})
              }
              onRefreshMcp={() =>
                runRpcAction(
                  "mcp/list",
                  { include_disabled: true },
                  "MCP server list refreshed",
                ).then(() => {})
              }
              onConfigureConnector={handleConfigureConnector}
              onLogoutConnector={handleLogoutConnector}
              onStartOAuth={handleStartOAuth}
              onAddMcp={handleAddMcp}
              onRemoveMcp={handleRemoveMcp}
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
        onNavigateView={navigateView}
        onSelectThread={setSelectedThreadId}
        onSelectSession={(pid, sid) => {
          setSelectedProjectId(pid);
          setSelectedSessionId(sid);
        }}
        onCreateThread={() => void handleCreateThread()}
        onRefresh={() => void refreshSnapshot()}
      />

      {folderModalOpen && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-sm"
          onClick={() => setFolderModalOpen(false)}
        >
          <div
            className="w-full max-w-md overflow-hidden rounded-xl border border-white/[0.1] bg-[#141720] shadow-2xl"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="flex items-center justify-between border-b border-white/[0.07] px-4 py-3">
              <div className="flex items-center gap-2 text-sm font-semibold text-white">
                <FolderOpen className="h-4 w-4 text-indigo-400" />
                <span>Open Project Folder</span>
              </div>
              <button
                type="button"
                onClick={() => setFolderModalOpen(false)}
                className="rounded p-1 text-slate-400 hover:bg-white/[0.08] hover:text-white"
              >
                <X className="h-4 w-4" />
              </button>
            </div>
            <div className="space-y-3 p-4 text-xs">
              <p className="text-slate-400">
                Enter the workspace folder path to create a project and start a Master session.
              </p>
              <input
                autoFocus
                type="text"
                value={folderPathInput}
                onChange={(e) => setFolderPathInput(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter" && folderPathInput.trim()) {
                    setFolderModalOpen(false);
                    void createProjectFromPath(folderPathInput);
                  }
                }}
                placeholder="e.g. E:\\Projects\\MyApp"
                className="w-full rounded-lg border border-white/[0.08] bg-[#0b0c10] px-3 py-2 font-mono text-white outline-none focus:border-indigo-500"
              />
            </div>
            <div className="flex justify-end gap-2 border-t border-white/[0.07] bg-[#101218] px-4 py-3">
              <button
                type="button"
                onClick={() => setFolderModalOpen(false)}
                className="rounded-lg border border-white/[0.1] px-3 py-1.5 text-xs text-slate-300 hover:bg-[#1b1f2b]"
              >
                Cancel
              </button>
              <button
                type="button"
                disabled={!folderPathInput.trim()}
                onClick={() => {
                  setFolderModalOpen(false);
                  void createProjectFromPath(folderPathInput);
                }}
                className="rounded-lg bg-indigo-500 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-indigo-400 disabled:opacity-40"
              >
                Open Project
              </button>
            </div>
          </div>
        </div>
      )}

      {splashMounted && (
        <div
          aria-label="Launching DarkHorse Studio"
          className={`fixed inset-0 z-[100] flex flex-col items-center justify-center bg-[#0b0c10] transition-opacity duration-300 ${
            splashFading ? "pointer-events-none opacity-0" : "opacity-100"
          }`}
        >
          <div className="relative flex items-center justify-center">
            <div className="absolute h-28 w-28 rounded-full bg-indigo-500/20 blur-xl" />
            <div className="relative rounded-2xl p-1 ring-1 ring-indigo-400/35 shadow-[0_0_40px_rgba(99,102,241,0.28)]">
              <img
                src="/darkhorse-logo.jpeg"
                alt="DarkHorse Studio"
                className="h-20 w-20 rounded-xl object-cover"
              />
            </div>
          </div>
          <h1 className="mt-5 text-lg font-semibold tracking-tight text-white">
            DarkHorse Studio
          </h1>
          <p className="mt-1 text-xs text-slate-400">Initializing workspace...</p>
        </div>
      )}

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
