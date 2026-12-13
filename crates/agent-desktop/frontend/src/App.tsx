import { useCallback, useEffect, useMemo, useState } from "react";
import { useCommandPaletteShortcut } from "./hooks/useCommandPaletteShortcut";
import { usePendingModel } from "./hooks/usePendingModel";
import { useStudioActions } from "./hooks/useStudioActions";
import { useStudioSnapshot } from "./hooks/useStudioSnapshot";
import { useToast } from "./hooks/useToast";
import { useViewHistory } from "./hooks/useViewHistory";
import { useWindowControls } from "./hooks/useWindowControls";
import { useWorkspacePersistence } from "./hooks/useWorkspaceState";
import { StudioShell } from "./components/layout/StudioShell";
import { DEFAULT_APP_SETTINGS, loadWorkspaceState } from "./lib/workspaceState";
import type { AppSettingsState } from "./lib/types";

export function App() {
  const initialWorkspace = useMemo(() => loadWorkspaceState(), []);
  const { activeView, canGoBack, canGoForward, navigateView, goBack, goForward } =
    useViewHistory(initialWorkspace.activeView);
  const { toast, showToast } = useToast();
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [appSettings, setAppSettings] = useState<AppSettingsState>(initialWorkspace.settings);
  const windowControls = useWindowControls();

  const handleConnectedModel = useCallback((model: string) => {
    setSelectedModel((prev) => prev || model);
  }, []);
  const pendingModelState = usePendingModel("claude-sonnet-4-5", false);
  const setSelectedModel = pendingModelState.setSelectedModel;

  const studio = useStudioSnapshot(
    {
      selectedProjectId: initialWorkspace.selectedProjectId,
      selectedSessionId: initialWorkspace.selectedSessionId,
      selectedThreadId: initialWorkspace.selectedThreadId,
    },
    showToast,
    handleConnectedModel,
  );

  const isStreaming = Boolean(studio.activeThread?.active_turn_id);
  const pending = usePendingModel(pendingModelState.selectedModel, isStreaming);

  useEffect(() => {
    if (pendingModelState.selectedModel !== pending.selectedModel) {
      pendingModelState.setSelectedModel(pending.selectedModel);
    }
  }, [pending.selectedModel, pendingModelState]);

  const workspace = useWorkspacePersistence(initialWorkspace, activeView, {
    selectedProjectId: studio.selectedProjectId,
    selectedSessionId: studio.selectedSessionId,
    selectedThreadId: studio.selectedThreadId,
  });

  useEffect(() => {
    workspace.persist(appSettings);
  }, [appSettings, workspace]);

  useCommandPaletteShortcut(useCallback(() => setPaletteOpen((v) => !v), []));

  const actions = useStudioActions({
    snapshot: studio.snapshot,
    uniqueProjects: studio.uniqueProjects,
    activeSession: studio.activeSession,
    activeThread: studio.activeThread,
    activeWorkspacePath: studio.activeWorkspacePath,
    selectedModel: pending.selectedModel,
    pendingModel: pending.pendingModel,
    selectedProjectId: studio.selectedProjectId,
    setSelectedProjectId: studio.setSelectedProjectId,
    setSelectedSessionId: studio.setSelectedSessionId,
    setSelectedThreadId: studio.setSelectedThreadId,
    refreshSnapshot: studio.refreshSnapshot,
    showToast,
    navigateView,
    setDraftsByThread: workspace.setDraftsByThread,
  });

  const handleUpdateSetting = useCallback(
    <K extends keyof AppSettingsState>(key: K, value: AppSettingsState[K]) => {
      setAppSettings((prev) => ({ ...prev, [key]: value }));
    },
    [],
  );

  const handleResetSettings = useCallback(() => {
    setAppSettings({ ...DEFAULT_APP_SETTINGS });
    showToast("Settings reset to defaults");
  }, [showToast]);

  const handleChangeBrowserTabs = useCallback(
    (
      nextTabs: import("./lib/types").BrowserTab[],
      nextActiveId: string | null,
    ) => {
      studio.setBrowserTabs(nextTabs);
      studio.setActiveBrowserTabId(nextActiveId);
    },
    [studio],
  );

  return (
    <StudioShell
      snapshot={studio.snapshot}
      activeView={activeView}
      navigateView={navigateView}
      canGoBack={canGoBack}
      canGoForward={canGoForward}
      goBack={goBack}
      goForward={goForward}
      selectedProjectId={studio.selectedProjectId}
      selectedSessionId={studio.selectedSessionId}
      selectedThreadId={studio.selectedThreadId}
      setSelectedProjectId={studio.setSelectedProjectId}
      setSelectedSessionId={studio.setSelectedSessionId}
      setSelectedThreadId={studio.setSelectedThreadId}
      uniqueProjects={studio.uniqueProjects}
      activeSession={studio.activeSession}
      activeThread={studio.activeThread}
      availableModels={studio.availableModels}
      activeWorkspacePath={studio.activeWorkspacePath}
      inspectorActivityCount={studio.inspectorActivityCount}
      appSettings={appSettings}
      onUpdateSetting={handleUpdateSetting}
      onResetSettings={handleResetSettings}
      draftsByThread={workspace.draftsByThread}
      handleDraftChange={actions.handleDraftChange}
      browserTabs={studio.browserTabs}
      activeBrowserTabId={studio.activeBrowserTabId}
      handleChangeBrowserTabs={handleChangeBrowserTabs}
      paletteOpen={paletteOpen}
      setPaletteOpen={setPaletteOpen}
      refreshSnapshot={studio.refreshSnapshot}
      showToast={showToast}
      toast={toast}
      inTauri={windowControls.inTauri}
      isMaximized={windowControls.isMaximized}
      handleMinimize={windowControls.handleMinimize}
      handleToggleMaximize={windowControls.handleToggleMaximize}
      handleCloseWindow={windowControls.handleCloseWindow}
      splashMounted={studio.splashMounted}
      splashFading={studio.splashFading}
      actions={actions}
      pendingModelProps={{
        selectedModel: pending.selectedModel,
        pendingModel: pending.pendingModel,
        handleModelChange: pending.handleModelChange,
      }}
      persistWorkspace={workspace.persist}
    />
  );
}
