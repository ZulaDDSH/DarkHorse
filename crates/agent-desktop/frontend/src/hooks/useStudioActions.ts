import { useCallback, useState } from "react";
import { folderBasename } from "../components/NewThreadModal";
import type { NewThreadSelection } from "../components/NewThreadModal";
import type { ComposerMode } from "../components/ComposerCard";
import {
  memoryDelete,
  memoryList,
  memoryPin,
  memorySave,
  memorySearch,
  openExternalUrl,
  pluginInstall,
  pluginListAvailable,
  pluginListInstalled,
  pluginRegistrySync,
  pluginSetEnabled,
  pluginUninstall,
  sendRpc,
  threadFork,
  threadRewind,
  ThreadRewindConflictError,
  threadSetModel,
} from "../lib/tauri";
import type {
  ApprovalDecision,
  AuthMode,
  BrowserTab,
  McpServerConfig,
  MemoryScope,
  PluginKind,
  ProviderKind,
  SessionView,
  StudioSnapshot,
  StudioViewId,
  ThreadView,
} from "../lib/types";

interface StudioActionsInput {
  snapshot: StudioSnapshot;
  uniqueProjects: StudioSnapshot["hierarchy"]["projects"];
  activeSession: SessionView | null;
  activeThread: ThreadView | null;
  activeWorkspacePath: string | null;
  selectedModel: string;
  pendingModel: string | null;
  selectedProjectId: string | null;
  setSelectedProjectId: (id: string | null) => void;
  setSelectedSessionId: (id: string | null) => void;
  setSelectedThreadId: (id: string | null) => void;
  refreshSnapshot: () => Promise<void>;
  showToast: (message: string, isError?: boolean) => void;
  navigateView: (view: StudioViewId) => void;
  setDraftsByThread: React.Dispatch<React.SetStateAction<Record<string, string>>>;
}

export interface RewindConflictState {
  threadId: string;
  frameId: number;
  message: string;
  conflictingFiles: string[];
}

export function useStudioActions(input: StudioActionsInput) {
  const {
    snapshot,
    uniqueProjects,
    activeSession,
    activeThread,
    activeWorkspacePath,
    selectedModel,
    pendingModel,
    selectedProjectId,
    setSelectedProjectId,
    setSelectedSessionId,
    setSelectedThreadId,
    refreshSnapshot,
    showToast,
    navigateView,
    setDraftsByThread,
  } = input;

  const [rewindConflict, setRewindConflict] = useState<RewindConflictState | null>(null);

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
        navigateView("chat");
      }
    },
    [navigateView, runRpcAction, selectedModel, setSelectedProjectId, setSelectedSessionId, setSelectedThreadId, showToast, uniqueProjects],
  );

  const createProjectFromPath = useCallback(
    async (folderPath: string) => {
      const trimmed = folderPath.trim();
      if (!trimmed) return;
      try {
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
        }
        const thRes = await runRpcAction(
          "thread/create",
          { title: `${name} Thread`, workspace_dir: trimmed, model: selectedModel },
          `Started "${name} Thread"`,
        );
        const createdThreadId = (thRes?.result as { thread?: { thread_id?: string } } | undefined)
          ?.thread?.thread_id;
        if (createdThreadId) {
          setSelectedThreadId(createdThreadId);
          navigateView("chat");
        }
      } catch (err) {
        showToast(err instanceof Error ? err.message : String(err), true);
      }
    },
    [navigateView, runRpcAction, selectedModel, setSelectedProjectId, setSelectedSessionId, setSelectedThreadId, showToast],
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
          navigateView("chat");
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
        navigateView("chat");
      }
    },
    [handleNewThreadInProject, navigateView, runRpcAction, selectedModel, setSelectedProjectId, setSelectedSessionId, setSelectedThreadId, snapshot.workspace],
  );

  const handleSendPrompt = useCallback(
    async (threadId: string, prompt: string) => {
      await runRpcAction("turn/start", { thread_id: threadId, input: prompt });
    },
    [runRpcAction],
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
    [activeSession, activeThread, activeWorkspacePath, navigateView, pendingModel, runRpcAction, selectedModel, setSelectedThreadId, showToast],
  );

  const handleCancelTurn = useCallback(
    async (threadId: string, turnId: string) => {
      await runRpcAction("turn/cancel", { thread_id: threadId, turn_id: turnId }, "Turn stopped");
    },
    [runRpcAction],
  );

  const handleDraftChange = useCallback(
    (threadKey: string, text: string) => {
      setDraftsByThread((prev) => {
        if (!text) {
          if (!(threadKey in prev)) return prev;
          const next = { ...prev };
          delete next[threadKey];
          return next;
        }
        return { ...prev, [threadKey]: text };
      });
    },
    [setDraftsByThread],
  );

  const handleForkThread = useCallback(
    async (threadId: string, frameId: string) => {
      try {
        const res = await threadFork({
          thread_id: threadId,
          fork_from_frame_id: frameId,
        });
        const newId = res?.thread?.id ?? res?.thread?.thread_id ?? null;
        if (newId) {
          setSelectedThreadId(newId);
        }
        showToast("Forked thread branch");
        await refreshSnapshot();
      } catch (err) {
        showToast(err instanceof Error ? err.message : String(err), true);
      }
    },
    [refreshSnapshot, setSelectedThreadId, showToast],
  );

  const handleSetThreadModel = useCallback(
    async (threadId: string, model: string) => {
      try {
        const res = await threadSetModel({ thread_id: threadId, model });
        if (res?.applied_immediately === false) {
          showToast(`Queued ${model} for next turn`);
        } else {
          showToast(`Switched thread model to ${model}`);
        }
        await refreshSnapshot();
      } catch (err) {
        showToast(err instanceof Error ? err.message : String(err), true);
      }
    },
    [refreshSnapshot, showToast],
  );

  const handleRewindThread = useCallback(
    async (threadId: string, frameId: number, force = false) => {
      try {
        const res = await threadRewind({ thread_id: threadId, frame_id: frameId, force });
        setRewindConflict(null);
        const files = res?.restored_files ?? 0;
        const frames = res?.truncated_frames ?? 0;
        showToast(
          `Rewound to frame #${frameId} (${files} file${files === 1 ? "" : "s"} restored, ${frames} frame${frames === 1 ? "" : "s"} truncated)`,
        );
        await refreshSnapshot();
      } catch (err) {
        if (err instanceof ThreadRewindConflictError && !force) {
          setRewindConflict({
            threadId,
            frameId,
            message: err.message,
            conflictingFiles: err.conflictingFiles,
          });
          return;
        }
        showToast(err instanceof Error ? err.message : String(err), true);
      }
    },
    [refreshSnapshot, showToast],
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
      const threadId = activeThread?.summary.thread_id ?? snapshot.threads[0]?.summary.thread_id ?? "default";
      await runRpcAction("swarm/run", { thread_id: threadId, objective }, "Swarm run started");
    },
    [activeThread, runRpcAction, snapshot.threads],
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

  const handleListMemory = useCallback(
    (scope: MemoryScope) => memoryList(scope, selectedProjectId),
    [selectedProjectId],
  );

  const handleSearchMemory = useCallback(
    (scope: MemoryScope, query: string) => memorySearch(scope, query, selectedProjectId),
    [selectedProjectId],
  );

  const handleSaveMemory = useCallback(
    (entry: {
      id?: string;
      scope: MemoryScope;
      title: string;
      content: string;
      tags: string[];
      pinned: boolean;
    }) =>
      memorySave({
        ...entry,
        project_id: entry.scope === "project" ? selectedProjectId : null,
      }),
    [selectedProjectId],
  );

  const handleDeleteMemory = useCallback(
    (scope: MemoryScope, id: string) => memoryDelete(scope, id, selectedProjectId),
    [selectedProjectId],
  );

  const handlePinMemory = useCallback(
    (scope: MemoryScope, id: string, pinned: boolean) =>
      memoryPin(scope, id, pinned, selectedProjectId),
    [selectedProjectId],
  );

  const handleSyncPluginRegistry = useCallback(
    async (registryUrl?: string | null) => {
      try {
        const res = await pluginRegistrySync(registryUrl);
        showToast(
          `Synced ${res.plugin_count} plugin${res.plugin_count === 1 ? "" : "s"} from registry`,
        );
        return res;
      } catch (err) {
        showToast(err instanceof Error ? err.message : String(err), true);
        return null;
      }
    },
    [showToast],
  );

  const handleListAvailablePlugins = useCallback(
    async (kind?: PluginKind | null, query?: string | null) => {
      try {
        const res = await pluginListAvailable(kind, query);
        return res.plugins;
      } catch (err) {
        showToast(err instanceof Error ? err.message : String(err), true);
        return null;
      }
    },
    [showToast],
  );

  const handleListInstalledPlugins = useCallback(async () => {
    try {
      const res = await pluginListInstalled(true);
      return res.plugins;
    } catch (err) {
      showToast(err instanceof Error ? err.message : String(err), true);
      return null;
    }
  }, [showToast]);

  const handleInstallPlugin = useCallback(
    async (pluginId: string) => {
      try {
        const res = await pluginInstall(pluginId);
        showToast(`Installed plugin "${res.plugin.manifest.name}"`);
        await refreshSnapshot();
        return res.plugin;
      } catch (err) {
        showToast(err instanceof Error ? err.message : String(err), true);
        return null;
      }
    },
    [refreshSnapshot, showToast],
  );

  const handleUninstallPlugin = useCallback(
    async (pluginId: string) => {
      try {
        const res = await pluginUninstall(pluginId);
        if (res.removed) {
          showToast(`Uninstalled plugin "${pluginId}"`);
          await refreshSnapshot();
        }
        return res.removed;
      } catch (err) {
        showToast(err instanceof Error ? err.message : String(err), true);
        return false;
      }
    },
    [refreshSnapshot, showToast],
  );

  const handleSetPluginEnabled = useCallback(
    async (pluginId: string, enabled: boolean) => {
      try {
        const res = await pluginSetEnabled(pluginId, enabled);
        showToast(
          `Plugin "${res.plugin.manifest.name}" ${enabled ? "enabled" : "disabled"}`,
        );
        await refreshSnapshot();
        return res.plugin;
      } catch (err) {
        showToast(err instanceof Error ? err.message : String(err), true);
        return null;
      }
    },
    [refreshSnapshot, showToast],
  );

  return {
    runRpcAction,
    rewindConflict,
    setRewindConflict,
    handleNewThreadInProject,
    createProjectFromPath,
    handleModalSubmit,
    handleSendPrompt,
    handleSendMessage,
    handleCancelTurn,
    handleDraftChange,
    handleForkThread,
    handleSetThreadModel,
    handleRewindThread,
    handlePlanDag,
    handleRunControl,
    handleRunSwarm,
    handleApprovalRespond,
    handleConfigureConnector,
    handleLogoutConnector,
    handleStartOAuth,
    handleAddMcp,
    handleRemoveMcp,
    handleToggleMcp,
    handleListMemory,
    handleSearchMemory,
    handleSaveMemory,
    handleDeleteMemory,
    handlePinMemory,
    handleSyncPluginRegistry,
    handleListAvailablePlugins,
    handleListInstalledPlugins,
    handleInstallPlugin,
    handleUninstallPlugin,
    handleSetPluginEnabled,
  };
}

export type StudioActions = ReturnType<typeof useStudioActions>;
export type { BrowserTab };
