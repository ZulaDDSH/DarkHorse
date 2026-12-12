import { useCallback, useEffect, useMemo, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  Copy,
  Folder,
  Minus,
  PanelLeftOpen,
  PanelRightOpen,
  Square,
  WifiOff,
  X,
} from "lucide-react";
import { ApprovalModal } from "./components/ApprovalModal";
import { CommandPalette } from "./components/CommandPalette";
import type { ComposerMode } from "./components/ComposerCard";
import { InspectorDrawer } from "./components/InspectorDrawer";
import {
  deduplicateProjects,
  folderBasename,
  NewThreadModal,
  type NewThreadSelection,
} from "./components/NewThreadModal";
import { deriveThreadTitle, Sidebar } from "./components/Sidebar";
import {
  createOfflineSnapshot,
  getSnapshot,
  isTauriRuntime,
  listenHarnessEvents,
  openExternalUrl,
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

const VIEW_LABELS: Record<StudioViewId, string> = {
  chat: "Chat",
  swarm: "Swarm Board",
  diffs: "Diffs",
  approvals: "Approvals",
  connectors: "Connectors & MCP",
};

export function App() {
  const [snapshot, setSnapshot] = useState<StudioSnapshot>(() => createOfflineSnapshot());
  const [activeView, setActiveView] = useState<StudioViewId>("chat");
  const [sidebarCollapsed, setSidebarCollapsed] = useState(false);
  const [inspectorOpen, setInspectorOpen] = useState(false);
  const [paletteOpen, setPaletteOpen] = useState(false);

  const [selectedProjectId, setSelectedProjectId] = useState<string | null>(null);
  const [selectedSessionId, setSelectedSessionId] = useState<string | null>(null);
  const [selectedThreadId, setSelectedThreadId] = useState<string | null>(null);
  const [selectedModel, setSelectedModel] = useState("claude-sonnet-4-5");
  const [pendingModel, setPendingModel] = useState<string | null>(null);

  const [modalOpen, setModalOpen] = useState(false);
  const [modalIntent, setModalIntent] = useState<"thread" | "project">("thread");
  const [dismissedApprovalIds, setDismissedApprovalIds] = useState<Record<string, boolean>>({});
  const [toast, setToast] = useState<ToastState | null>(null);
  const [isMaximized, setIsMaximized] = useState(false);
  const [splashFading, setSplashFading] = useState(false);
  const [splashMounted, setSplashMounted] = useState(true);

  const inTauri = isTauriRuntime();

  const showToast = useCallback((message: string, isError = false) => {
    setToast({ message, isError });
  }, []);

  useEffect(() => {
    if (!toast) return;
    const id = window.setTimeout(() => setToast(null), 4000);
    return () => window.clearTimeout(id);
  }, [toast]);

  const applySnapshot = useCallback((next: StudioSnapshot) => {
    setSnapshot(next);
    setSelectedThreadId((prev) => prev ?? next.threads[0]?.summary.thread_id ?? null);
    const uniqueProjects = deduplicateProjects(next.hierarchy?.projects ?? []);
    const firstProj = uniqueProjects[0];
    if (firstProj) {
      setSelectedProjectId((prev) => prev ?? firstProj.project.id);
      if (firstProj.sessions[0]) {
        setSelectedSessionId((prev) => prev ?? firstProj.sessions[0].session.id);
      }
    }
    const connectedModel = next.connectors.find((c) => c.connected && c.model)?.model;
    if (connectedModel) {
      setSelectedModel((prev) => prev || connectedModel);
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
      fadeTimer = window.setTimeout(() => setSplashMounted(false), 300);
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
    if (!inTauri) return;
    const win = getCurrentWindow();
    void win.isMaximized().then(setIsMaximized).catch(() => {});
  }, [inTauri]);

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

  const uniqueProjects = useMemo(
    () => deduplicateProjects(snapshot.hierarchy?.projects ?? []),
    [snapshot.hierarchy],
  );

  const activeProject = useMemo(
    () => uniqueProjects.find((p) => p.project.id === selectedProjectId) ?? uniqueProjects[0] ?? null,
    [uniqueProjects, selectedProjectId],
  );

  const activeSession = useMemo<SessionView | null>(() => {
    for (const pv of uniqueProjects) {
      for (const sv of pv.sessions) {
        if (sv.session.id === selectedSessionId) return sv;
      }
    }
    return activeProject?.sessions[0] ?? null;
  }, [uniqueProjects, selectedSessionId, activeProject]);

  const activeThread = useMemo(
    () =>
      snapshot.threads.find((t) => t.summary.thread_id === selectedThreadId) ??
      snapshot.threads[0] ??
      null,
    [snapshot.threads, selectedThreadId],
  );

  useEffect(() => {
    if (!activeThread?.active_turn_id && pendingModel) {
      setSelectedModel(pendingModel);
      setPendingModel(null);
    }
  }, [activeThread?.active_turn_id, pendingModel]);

  const availableModels = useMemo(() => {
    return snapshot.connectors
      .map((c) => c.model)
      .filter((m): m is string => Boolean(m));
  }, [snapshot.connectors]);

  const activeModalApproval = useMemo(() => {
    return (
      snapshot.pending_approvals.find((a) => !dismissedApprovalIds[a.request.id]) ?? null
    );
  }, [snapshot.pending_approvals, dismissedApprovalIds]);

  const inspectorActivityCount =
    (activeSession?.session.task_dag.nodes.length ?? 0) +
    snapshot.diffs.length +
    snapshot.pending_approvals.length;

  const activeWorkspacePath =
    activeThread?.summary.workspace_dir ||
    activeProject?.project.workspace_root ||
    snapshot.workspace ||
    null;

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

  const handleModelChange = useCallback(
    (nextModel: string) => {
      if (activeThread?.active_turn_id) {
        setPendingModel(nextModel);
      } else {
        setSelectedModel(nextModel);
        setPendingModel(null);
      }
    },
    [activeThread?.active_turn_id],
  );

  const handleNewThreadInProject = useCallback(
    async (projectId: string, customTitle?: string) => {
      const pv = uniqueProjects.find((p) => p.project.id === projectId);
      if (!pv) {
        showToast("Project not found", true);
        return;
      }
      const displayName = folderBasename(pv.project.workspace_root || pv.project.name);
      setSelectedProjectId(projectId);
      let sessionId: string | undefined = pv.sessions[0]?.session.id;
      if (!sessionId) {
        const sessRes = await runRpcAction("session/create", {
          project_id: projectId,
          title: `${displayName} Session`,
        });
        sessionId = (sessRes?.result as { session?: { id?: string } } | undefined)?.session?.id;
      }
      if (sessionId) {
        setSelectedSessionId(sessionId);
      }
      const title = customTitle?.trim() || "Untitled";
      const thRes = await runRpcAction("thread/create", {
        title,
        workspace_dir: pv.project.workspace_root,
        model: selectedModel,
      });
      const threadId = (thRes?.result as { thread?: { thread_id?: string } } | undefined)?.thread
        ?.thread_id;
      if (threadId) {
        setSelectedThreadId(threadId);
        setActiveView("chat");
      }
    },
    [runRpcAction, selectedModel, showToast, uniqueProjects],
  );

  const handleModalSubmit = useCallback(
    async (selection: NewThreadSelection) => {
      if (selection.mode === "project") {
        await handleNewThreadInProject(selection.projectId, selection.title);
        return;
      }
      if (selection.mode === "folder") {
        const trimmed = selection.folderPath.trim();
        const name = folderBasename(trimmed);
        const projRes = await runRpcAction(
          "project/create",
          { name, workspace_root: trimmed },
          `Opened project ${name}`,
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
        }
        const thRes = await runRpcAction("thread/create", {
          title: selection.title,
          workspace_dir: trimmed,
          model: selectedModel,
        });
        const threadId = (thRes?.result as { thread?: { thread_id?: string } } | undefined)?.thread
          ?.thread_id;
        if (threadId) {
          setSelectedThreadId(threadId);
          setActiveView("chat");
        }
        return;
      }

      const res = await runRpcAction("thread/create", {
        title: selection.title,
        workspace_dir: snapshot.workspace ?? undefined,
        model: selectedModel,
      });
      const createdId = (res?.result as { thread?: { thread_id?: string } } | undefined)?.thread
        ?.thread_id;
      if (createdId) {
        setSelectedThreadId(createdId);
        setActiveView("chat");
      }
    },
    [handleNewThreadInProject, runRpcAction, selectedModel, snapshot.workspace],
  );

  const handleSendMessage = useCallback(
    async (prompt: string, mode: ComposerMode) => {
      const effectiveModel = pendingModel ?? selectedModel;
      if (mode === "plan" || mode === "auto") {
        if (!activeSession) {
          showToast("Open or select a project workspace first", true);
          return;
        }
        await runRpcAction(
          "control/plan",
          { session_id: activeSession.session.id, prompt },
          mode === "plan" ? "Plan created" : undefined,
        );
        if (mode === "auto") {
          await runRpcAction(
            "control/run",
            { session_id: activeSession.session.id },
            "Execution started",
          );
        }
        return;
      }

      let threadId: string | undefined = activeThread?.summary.thread_id;
      if (!threadId) {
        const autoTitle = prompt.split("\n")[0].slice(0, 44);
        const created = await runRpcAction("thread/create", {
          title: autoTitle,
          workspace_dir: activeWorkspacePath ?? undefined,
          model: effectiveModel,
        });
        threadId = (created?.result as { thread?: { thread_id?: string } } | undefined)?.thread
          ?.thread_id;
        if (!threadId) return;
        setSelectedThreadId(threadId);
      }

      await runRpcAction("turn/start", {
        thread_id: threadId,
        input: prompt,
        model: effectiveModel,
      });
    },
    [
      activeSession,
      activeThread?.summary.thread_id,
      activeWorkspacePath,
      pendingModel,
      runRpcAction,
      selectedModel,
      showToast,
    ],
  );

  const handleCancelTurn = useCallback(
    async (threadId: string, turnId: string) => {
      await runRpcAction("turn/cancel", { thread_id: threadId, turn_id: turnId }, "Turn stopped");
    },
    [runRpcAction],
  );

  const handleRunSwarm = useCallback(
    async (objective: string) => {
      const threadId = selectedThreadId ?? snapshot.threads[0]?.summary.thread_id ?? "default";
      await runRpcAction("swarm/run", { thread_id: threadId, objective }, "Swarm run started");
    },
    [runRpcAction, selectedThreadId, snapshot.threads],
  );

  const handleApprovalRespond = useCallback(
    async (approvalId: string, decision: ApprovalDecision) => {
      await runRpcAction(
        "approval/respond",
        { approval_id: approvalId, decision },
        `Approval sent: ${decision.decision}`,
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
      await runRpcAction("connector/configure", params, "Connector saved");
    },
    [runRpcAction],
  );

  const handleLogoutConnector = useCallback(
    async (provider: ProviderKind) => {
      await runRpcAction("connector/logout", { provider }, "Signed out");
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
          showToast("Opened sign-in in browser");
        } catch (err) {
          showToast(err instanceof Error ? err.message : String(err), true);
        }
      }
    },
    [runRpcAction, showToast],
  );

  const handleAddMcp = useCallback(
    async (config: McpServerConfig) => {
      await runRpcAction("mcp/add", { config }, `Added ${config.name}`);
    },
    [runRpcAction],
  );

  const handleRemoveMcp = useCallback(
    async (name: string) => {
      await runRpcAction("mcp/remove", { name }, `Removed ${name}`);
    },
    [runRpcAction],
  );

  const handleToggleMcp = useCallback(
    async (name: string, enabled: boolean) => {
      await runRpcAction(
        "mcp/toggle",
        { name, enabled },
        `${name} ${enabled ? "enabled" : "disabled"}`,
      );
    },
    [runRpcAction],
  );

  const handleMinimize = () => {
    if (inTauri) void getCurrentWindow().minimize();
  };

  const handleToggleMaximize = async () => {
    if (!inTauri) return;
    const win = getCurrentWindow();
    await win.toggleMaximize();
    setIsMaximized(await win.isMaximized());
  };

  const handleCloseWindow = () => {
    if (inTauri) void getCurrentWindow().close();
  };

  const headerTitle =
    activeView === "chat"
      ? activeThread
        ? deriveThreadTitle(activeThread)
        : "New Thread"
      : VIEW_LABELS[activeView];

  return (
    <div className="flex h-screen w-screen overflow-hidden bg-[#141518] text-[#ECEEF2]">
      <Sidebar
        snapshot={snapshot}
        collapsed={sidebarCollapsed}
        activeView={activeView}
        selectedProjectId={selectedProjectId}
        selectedThreadId={selectedThreadId}
        onToggleCollapse={() => setSidebarCollapsed(true)}
        onSelectProject={setSelectedProjectId}
        onSelectSession={(pid, sid) => {
          setSelectedProjectId(pid);
          setSelectedSessionId(sid);
        }}
        onSelectThread={setSelectedThreadId}
        onOpenNewThread={() => {
          setModalIntent("thread");
          setModalOpen(true);
        }}
        onOpenNewProject={() => {
          setModalIntent("project");
          setModalOpen(true);
        }}
        onNewThreadInProject={(pid) => void handleNewThreadInProject(pid)}
        onNavigateView={setActiveView}
      />

      <div className="flex min-w-0 flex-1 flex-col">
        <header
          data-tauri-drag-region
          className="flex h-[44px] shrink-0 items-center justify-between gap-3 border-b border-[#2D313A] bg-[#141518] px-3 select-none"
        >
          <div data-tauri-drag-region className="flex min-w-0 flex-1 items-center gap-2.5">
            {sidebarCollapsed && (
              <button
                type="button"
                onClick={() => setSidebarCollapsed(false)}
                title="Expand sidebar"
                className="rounded-md p-1.5 text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
              >
                <PanelLeftOpen className="h-4 w-4" />
              </button>
            )}
            <span className="truncate text-[14px] font-medium text-[#ECEEF2]">{headerTitle}</span>
            <button
              type="button"
              onClick={() => {
                setModalIntent("project");
                setModalOpen(true);
              }}
              title={activeWorkspacePath || "Open or switch project"}
              className="inline-flex max-w-[220px] items-center gap-1.5 rounded-md border border-[#2D313A] bg-[#191B1F] px-2 py-0.5 text-[12px] text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
            >
              <Folder className="h-3 w-3 shrink-0" />
              <span className="truncate">
                {activeWorkspacePath ? folderBasename(activeWorkspacePath) : "No project"}
              </span>
            </button>
          </div>

          <div className="flex shrink-0 items-center gap-1">
            <button
              type="button"
              onClick={() => setInspectorOpen((v) => !v)}
              title="Toggle Inspector"
              className={`inline-flex items-center gap-1.5 rounded-md border px-2.5 py-1 text-[13px] font-medium transition ${
                inspectorOpen
                  ? "border-[#4B5565] bg-[#262A32] text-[#ECEEF2]"
                  : "border-[#2D313A] bg-[#191B1F] text-[#9AA2B1] hover:bg-[#262A32] hover:text-[#ECEEF2]"
              }`}
            >
              <PanelRightOpen className="h-3.5 w-3.5" />
              <span>Inspector</span>
              {inspectorActivityCount > 0 && (
                <span className="rounded-full bg-[#2D313A] px-1.5 py-0.2 font-mono text-[11px] text-[#ECEEF2]">
                  {inspectorActivityCount}
                </span>
              )}
            </button>

            {inTauri && (
              <div className="ml-2 flex items-center gap-0.5 border-l border-[#2D313A] pl-2">
                <button
                  type="button"
                  onClick={handleMinimize}
                  aria-label="Minimize"
                  className="flex h-7 w-7 items-center justify-center rounded-md text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
                >
                  <Minus className="h-3.5 w-3.5" />
                </button>
                <button
                  type="button"
                  onClick={() => void handleToggleMaximize()}
                  aria-label={isMaximized ? "Restore" : "Maximize"}
                  className="flex h-7 w-7 items-center justify-center rounded-md text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
                >
                  {isMaximized ? (
                    <Copy className="h-3 w-3" />
                  ) : (
                    <Square className="h-3 w-3" />
                  )}
                </button>
                <button
                  type="button"
                  onClick={handleCloseWindow}
                  aria-label="Close"
                  className="flex h-7 w-7 items-center justify-center rounded-md text-[#9AA2B1] transition hover:bg-rose-500/20 hover:text-rose-200"
                >
                  <X className="h-3.5 w-3.5" />
                </button>
              </div>
            )}
          </div>
        </header>

        {!snapshot.harness_connected && (
          <div className="flex items-center justify-between gap-3 border-b border-[#2D313A] bg-[#191B1F] px-4 py-1.5 text-[13px] text-amber-300">
            <div className="flex items-center gap-2">
              <WifiOff className="h-3.5 w-3.5 shrink-0" />
              <span>
                Harness offline (<span className="font-mono">{snapshot.harness_url}</span>)
              </span>
            </div>
            <span className="text-[12px] text-[#687080]">Start agent-harness to run tasks</span>
          </div>
        )}

        <main className="min-h-0 flex-1 overflow-hidden">
          {activeView === "chat" && (
            <ChatView
              thread={activeThread}
              activeSession={activeSession}
              workspaceLabel={activeWorkspacePath}
              availableModels={availableModels}
              selectedModel={selectedModel}
              pendingModel={pendingModel}
              onModelChange={handleModelChange}
              onOpenProjectPicker={() => {
                setModalIntent("project");
                setModalOpen(true);
              }}
              onSendMessage={handleSendMessage}
              onCancelTurn={handleCancelTurn}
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
                runRpcAction("connector/status", {}, "Connectors refreshed").then(() => {})
              }
              onRefreshMcp={() =>
                runRpcAction("mcp/list", { include_disabled: true }, "MCP servers refreshed").then(
                  () => {},
                )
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
        onNavigateView={setActiveView}
        onSelectThread={setSelectedThreadId}
        onSelectSession={(pid, sid) => {
          setSelectedProjectId(pid);
          setSelectedSessionId(sid);
        }}
        onCreateThread={() => {
          setModalIntent("thread");
          setModalOpen(true);
        }}
        onRefresh={() => void refreshSnapshot()}
      />

      <NewThreadModal
        open={modalOpen}
        intent={modalIntent}
        projects={uniqueProjects}
        defaultProjectId={selectedProjectId}
        defaultWorkspace={snapshot.workspace}
        onClose={() => setModalOpen(false)}
        onSubmit={handleModalSubmit}
      />

      {splashMounted && (
        <div
          aria-label="Launching DarkHorse Studio"
          className={`fixed inset-0 z-[100] flex flex-col items-center justify-center bg-[#141518] transition-opacity duration-300 ${
            splashFading ? "pointer-events-none opacity-0" : "opacity-100"
          }`}
        >
          <div className="rounded-2xl border border-[#2D313A] bg-[#202329] p-1.5">
            <img
              src="/darkhorse-logo.jpeg"
              alt="DarkHorse Studio"
              className="h-20 w-20 rounded-xl object-cover"
            />
          </div>
          <h1 className="mt-5 text-lg font-semibold tracking-tight text-[#ECEEF2]">
            DarkHorse Studio
          </h1>
          <p className="mt-1 text-[13px] text-[#9AA2B1]">Initializing workspace...</p>
        </div>
      )}

      {toast && (
        <div
          role="status"
          className={`fixed right-5 bottom-5 z-50 max-w-md rounded-lg border px-3.5 py-2.5 text-[13px] ${
            toast.isError
              ? "border-rose-500/40 bg-[#24191c] text-rose-200"
              : "border-[#2D313A] bg-[#202329] text-[#ECEEF2]"
          }`}
        >
          {toast.message}
        </div>
      )}
    </div>
  );
}
