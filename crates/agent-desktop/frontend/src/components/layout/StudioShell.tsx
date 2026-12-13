import { useCallback, useMemo, useState } from "react";
import type { ReactNode } from "react";
import type {
  AppSettingsState,
  ApprovalDecision,
  StudioSnapshot,
  StudioViewId,
} from "../../lib/types";
import type { ComposerMode } from "../ComposerCard";
import { ApprovalModal } from "../ApprovalModal";
import { CommandPalette } from "../CommandPalette";
import { InspectorDrawer, type InspectorTab } from "../InspectorDrawer";
import { Sidebar } from "../sidebar/Sidebar";
import { deriveThreadTitle } from "../sidebar/SidebarShared";
import { NewThreadModal, type NewThreadSelection } from "../NewThreadModal";
import { ApprovalsView } from "../../views/ApprovalsView";
import { BrowserView } from "../../views/browser/BrowserView";
import { ChatView } from "../../views/chat/ChatView";
import { ConnectorsView } from "../../views/connectors/ConnectorsView";
import { DiffsView } from "../../views/DiffsView";
import { MemoryView } from "../../views/memory/MemoryView";
import { PluginsView } from "../../views/plugins/PluginsView";
import { SettingsView } from "../../views/SettingsView";
import { SwarmBoardView } from "../../views/swarm/SwarmBoardView";
import { OpenFolderModal } from "./OpenFolderModal";
import { RewindConflictModal } from "./RewindConflictModal";
import { SplashScreen } from "./SplashScreen";
import { StatusBanners } from "./StatusBanners";
import { TopHeader } from "./TopHeader";

export interface StudioShellProps {
  snapshot: StudioSnapshot;
  activeView: StudioViewId;
  navigateView: (view: StudioViewId) => void;
  canGoBack: boolean;
  canGoForward: boolean;
  goBack: () => void;
  goForward: () => void;
  selectedProjectId: string | null;
  selectedSessionId: string | null;
  selectedThreadId: string | null;
  setSelectedProjectId: (id: string | null) => void;
  setSelectedSessionId: (id: string | null) => void;
  setSelectedThreadId: (id: string | null) => void;
  uniqueProjects: StudioSnapshot["hierarchy"]["projects"];
  activeSession: import("../../lib/types").SessionView | null;
  activeThread: import("../../lib/types").ThreadView | null;
  availableModels: string[];
  activeWorkspacePath: string | null;
  inspectorActivityCount: number;
  appSettings: AppSettingsState;
  onUpdateSetting: <K extends keyof AppSettingsState>(key: K, value: AppSettingsState[K]) => void;
  onResetSettings: () => void;
  draftsByThread: Record<string, string>;
  handleDraftChange: (threadKey: string, text: string) => void;
  browserTabs: import("../../lib/types").BrowserTab[];
  activeBrowserTabId: string | null;
  handleChangeBrowserTabs: (tabs: import("../../lib/types").BrowserTab[], activeId: string | null) => void;
  paletteOpen: boolean;
  setPaletteOpen: (open: boolean) => void;
  refreshSnapshot: () => Promise<void>;
  showToast: (message: string, isError?: boolean) => void;
  toast: { message: string; isError: boolean } | null;
  inTauri: boolean;
  isMaximized: boolean;
  handleMinimize: () => void;
  handleToggleMaximize: () => void;
  handleCloseWindow: () => void;
  splashMounted: boolean;
  splashFading: boolean;
  actions: {
    handleNewThreadInProject: (projectId: string, customTitle?: string) => Promise<void>;
    createProjectFromPath: (folderPath: string) => Promise<void>;
    handleModalSubmit: (selection: NewThreadSelection) => Promise<void>;
    handleSendPrompt: (threadId: string, prompt: string) => Promise<void>;
    handleSendMessage: (prompt: string, mode: ComposerMode) => Promise<void>;
    handleCancelTurn: (threadId: string, turnId: string) => Promise<void>;
    handleForkThread: (threadId: string, frameId: string) => Promise<void>;
    handleSetThreadModel: (threadId: string, model: string) => Promise<void>;
    handleRewindThread: (threadId: string, frameId: number, force?: boolean) => Promise<void>;
    handlePlanDag: (prompt: string) => Promise<void>;
    handleRunControl: () => Promise<void>;
    handleRunSwarm: (objective: string) => Promise<void>;
    handleApprovalRespond: (approvalId: string, decision: ApprovalDecision) => Promise<void>;
    handleConfigureConnector: (params: {
      provider: import("../../lib/types").ProviderKind;
      auth_mode: import("../../lib/types").AuthMode;
      api_key?: string;
      base_url?: string;
      cli_binary?: string;
    }) => Promise<void>;
    handleLogoutConnector: (provider: import("../../lib/types").ProviderKind) => Promise<void>;
    handleStartOAuth: (params: {
      provider: import("../../lib/types").ProviderKind;
      client_id?: string;
      auth_url?: string;
      token_url?: string;
      scopes: string[];
    }) => Promise<void>;
    handleAddMcp: (config: import("../../lib/types").McpServerConfig) => Promise<void>;
    handleRemoveMcp: (name: string) => Promise<void>;
    handleToggleMcp: (name: string, enabled: boolean) => Promise<void>;
    handleListMemory: (scope: import("../../lib/types").MemoryScope) => Promise<import("../../lib/types").MemoryEntry[]>;
    handleSearchMemory: (scope: import("../../lib/types").MemoryScope, query: string) => Promise<import("../../lib/types").MemorySearchHit[]>;
    handleSaveMemory: (entry: {
      id?: string;
      scope: import("../../lib/types").MemoryScope;
      title: string;
      content: string;
      tags: string[];
      pinned: boolean;
    }) => Promise<import("../../lib/types").MemoryEntry | null>;
    handleDeleteMemory: (scope: import("../../lib/types").MemoryScope, id: string) => Promise<void>;
    handlePinMemory: (scope: import("../../lib/types").MemoryScope, id: string, pinned: boolean) => Promise<void>;
    handleSyncPluginRegistry: (registryUrl?: string | null) => Promise<import("../../lib/types").PluginRegistrySyncResult | null>;
    handleListAvailablePlugins: (kind?: import("../../lib/types").PluginKind | null, query?: string | null) => Promise<import("../../lib/types").RegistryPluginEntry[] | null>;
    handleListInstalledPlugins: () => Promise<import("../../lib/types").InstalledPluginInfo[] | null>;
    handleInstallPlugin: (pluginId: string) => Promise<import("../../lib/types").InstalledPluginInfo | null>;
    handleUninstallPlugin: (pluginId: string) => Promise<boolean>;
    handleSetPluginEnabled: (pluginId: string, enabled: boolean) => Promise<import("../../lib/types").InstalledPluginInfo | null>;
    rewindConflict: { threadId: string; frameId: number; message: string; conflictingFiles: string[] } | null;
    setRewindConflict: (conflict: { threadId: string; frameId: number; message: string; conflictingFiles: string[] } | null) => void;
    runRpcAction: (method: string, params: Record<string, unknown> | null, successMsg?: string) => Promise<unknown>;
  };
  pendingModelProps: {
    selectedModel: string;
    pendingModel: string | null;
    handleModelChange: (model: string) => void;
  };
  persistWorkspace: (settings: AppSettingsState) => void;
}

const VIEW_LABELS: Record<StudioViewId, string> = {
  chat: "Chat",
  swarm: "Swarm Board",
  diffs: "Diffs",
  approvals: "Approvals",
  connectors: "Connectors & MCP",
  settings: "Settings",
  memory: "Memory",
  browser: "Browser",
  plugins: "Marketplace",
};

export function StudioShell(props: StudioShellProps) {
  const [sidebarCollapsed, setSidebarCollapsed] = useState(false);
  const [inspectorOpen, setInspectorOpen] = useState(true);
  const [inspectorTab, setInspectorTab] = useState<InspectorTab>("session");
  const [liveDiffCount, setLiveDiffCount] = useState(0);
  const [modalOpen, setModalOpen] = useState(false);
  const [modalIntent, setModalIntent] = useState<"thread" | "project">("thread");
  const [folderModalOpen, setFolderModalOpen] = useState(false);
  const [folderPathInput, setFolderPathInput] = useState("");
  const [dismissedApprovalIds, setDismissedApprovalIds] = useState<Record<string, boolean>>({});

  const activeModalApproval = useMemo(
    () =>
      props.snapshot.pending_approvals.find((a) => !dismissedApprovalIds[a.request.id]) ?? null,
    [props.snapshot.pending_approvals, dismissedApprovalIds],
  );

  const headerTitle =
    props.activeView === "chat"
      ? props.activeThread
        ? deriveThreadTitle(props.activeThread)
        : "New Thread"
      : VIEW_LABELS[props.activeView];

  const toggleInspectorTab = useCallback(
    (tab: InspectorTab) => {
      if (inspectorOpen && inspectorTab === tab) {
        setInspectorOpen(false);
      } else {
        setInspectorTab(tab);
        setInspectorOpen(true);
      }
    },
    [inspectorOpen, inspectorTab],
  );

  const openThreadModal = useCallback(() => {
    setModalIntent("thread");
    setModalOpen(true);
  }, []);

  const openProjectModal = useCallback(() => {
    setModalIntent("project");
    setModalOpen(true);
  }, []);

  const activeDraftKey =
    props.snapshot.threads.find((t) => t.summary.thread_id === props.selectedThreadId)?.summary
      .thread_id ??
    props.snapshot.threads[0]?.summary.thread_id ??
    props.selectedThreadId ??
    "__default__";

  const mainContent: ReactNode = (
    <>
      {props.activeView === "chat" && (
        <ChatView
          thread={props.activeThread}
          activeSession={props.activeSession}
          defaultWorkspace={props.snapshot.workspace}
          defaultModel={props.appSettings.default_model}
          availableModels={props.availableModels}
          allowMidTurnModelSwitch={props.appSettings.allow_mid_turn_model_switch}
          virtualizeThreshold={props.appSettings.chat_virtualize_threshold}
          showJumpPills={props.appSettings.chat_show_jump_pills}
          draftText={props.draftsByThread[activeDraftKey] ?? ""}
          onDraftChange={props.handleDraftChange}
          onSelectThread={props.setSelectedThreadId}
          onCreateThread={openThreadModal}
          onModelChange={props.pendingModelProps.handleModelChange}
          onSendPrompt={props.actions.handleSendPrompt}
          onSendMessage={props.actions.handleSendMessage}
          onCancelTurn={props.actions.handleCancelTurn}
          onForkThread={props.actions.handleForkThread}
          onRewindThread={(tid, fid) => props.actions.handleRewindThread(tid, fid, false)}
          onSetThreadModel={props.actions.handleSetThreadModel}
          onPlanDag={props.actions.handlePlanDag}
          onRunControl={props.actions.handleRunControl}
        />
      )}
      {props.activeView === "swarm" && (
        <SwarmBoardView
          snapshot={props.snapshot}
          activeSession={props.activeSession}
          onRunSwarm={props.actions.handleRunSwarm}
        />
      )}
      {props.activeView === "diffs" && (
        <DiffsView
          diffs={props.snapshot.diffs}
          planMarkdown={props.snapshot.plan_markdown}
          activeSession={props.activeSession}
        />
      )}
      {props.activeView === "approvals" && (
        <ApprovalsView
          approvals={props.snapshot.pending_approvals}
          onRespond={props.actions.handleApprovalRespond}
        />
      )}
      {props.activeView === "connectors" && (
        <ConnectorsView
          connectors={props.snapshot.connectors}
          mcpServers={props.snapshot.mcp_servers}
          onRefreshConnectors={() =>
            props.actions.runRpcAction("connector/status", {}, "Connectors refreshed").then(() => {})
          }
          onRefreshMcp={() =>
            props.actions
              .runRpcAction("mcp/list", { include_disabled: true }, "MCP servers refreshed")
              .then(() => {})
          }
          onConfigureConnector={props.actions.handleConfigureConnector}
          onLogoutConnector={props.actions.handleLogoutConnector}
          onStartOAuth={props.actions.handleStartOAuth}
          onAddMcp={props.actions.handleAddMcp}
          onRemoveMcp={props.actions.handleRemoveMcp}
          onToggleMcp={props.actions.handleToggleMcp}
        />
      )}
      {props.activeView === "settings" && (
        <SettingsView
          settings={props.appSettings}
          onUpdateSetting={props.onUpdateSetting}
          onResetSettings={props.onResetSettings}
        />
      )}
      {props.activeView === "memory" && (
        <MemoryView
          workspacePath={props.snapshot.workspace}
          projectId={props.selectedProjectId}
          onListMemory={props.actions.handleListMemory}
          onSearchMemory={props.actions.handleSearchMemory}
          onSaveMemory={props.actions.handleSaveMemory}
          onDeleteMemory={props.actions.handleDeleteMemory}
          onPinMemory={props.actions.handlePinMemory}
          onNotify={props.showToast}
        />
      )}
      {props.activeView === "browser" && (
        <BrowserView
          tabs={props.browserTabs}
          activeTabId={props.activeBrowserTabId}
          muteNewTabsByDefault={false}
          muteShortcutEnabled={props.activeView === "browser"}
          onChangeTabs={props.handleChangeBrowserTabs}
          onNotify={props.showToast}
        />
      )}
      {props.activeView === "plugins" && (
        <PluginsView
          harnessConnected={props.snapshot.harness_connected}
          onSyncRegistry={props.actions.handleSyncPluginRegistry}
          onListAvailable={props.actions.handleListAvailablePlugins}
          onListInstalled={props.actions.handleListInstalledPlugins}
          onInstallPlugin={props.actions.handleInstallPlugin}
          onUninstallPlugin={props.actions.handleUninstallPlugin}
          onSetPluginEnabled={props.actions.handleSetPluginEnabled}
        />
      )}
    </>
  );

  return (
    <div className="flex h-screen w-screen overflow-hidden bg-[#141518] text-[#ECEEF2]">
      <Sidebar
        snapshot={props.snapshot}
        collapsed={sidebarCollapsed}
        activeView={props.activeView}
        selectedProjectId={props.selectedProjectId}
        selectedThreadId={props.selectedThreadId}
        showForkTree={props.appSettings.fork_show_tree_in_sidebar}
        browserTabCount={props.browserTabs.length}
        canGoBack={props.canGoBack}
        canGoForward={props.canGoForward}
        onGoBack={props.goBack}
        onGoForward={props.goForward}
        onToggleCollapse={() => setSidebarCollapsed(true)}
        onSelectProject={props.setSelectedProjectId}
        onSelectSession={(pid, sid) => {
          props.setSelectedProjectId(pid);
          props.setSelectedSessionId(sid);
        }}
        onSelectThread={(tid) => props.setSelectedThreadId(tid)}
        onOpenCreateThread={openThreadModal}
        onOpenProjectFolder={() => setFolderModalOpen(true)}
        onOpenNewProject={openProjectModal}
        onNewThreadInProject={(pid) => void props.actions.handleNewThreadInProject(pid)}
        onNavigateView={props.navigateView}
        onSearchThreads={() => props.setPaletteOpen(true)}
      />

      <div className="flex min-w-0 flex-1 flex-col">
        <TopHeader
          headerTitle={headerTitle}
          sidebarCollapsed={sidebarCollapsed}
          onExpandSidebar={() => setSidebarCollapsed(false)}
          onOpenProjectPicker={openProjectModal}
          activeWorkspacePath={props.activeWorkspacePath}
          inspectorOpen={inspectorOpen}
          inspectorTab={inspectorTab}
          onToggleInspectorTab={toggleInspectorTab}
          liveDiffCount={liveDiffCount}
          inspectorActivityCount={props.inspectorActivityCount}
          inTauri={props.inTauri}
          isMaximized={props.isMaximized}
          onMinimize={props.handleMinimize}
          onToggleMaximize={props.handleToggleMaximize}
          onCloseWindow={props.handleCloseWindow}
        />
        <StatusBanners snapshot={props.snapshot} />
        <main className="min-h-0 flex-1 overflow-hidden">{mainContent}</main>
      </div>

      <InspectorDrawer
        open={inspectorOpen}
        activeTab={inspectorTab}
        snapshot={props.snapshot}
        activeSession={props.activeSession}
        workspacePath={props.activeWorkspacePath}
        diffCount={liveDiffCount}
        onChangeTab={setInspectorTab}
        onDiffCountChange={setLiveDiffCount}
        onNotify={props.showToast}
        onClose={() => setInspectorOpen(false)}
      />

      {props.actions.rewindConflict && (
        <RewindConflictModal
          conflict={props.actions.rewindConflict}
          onClose={() => props.actions.setRewindConflict(null)}
          onForceRewind={(threadId, frameId, force) =>
            void props.actions.handleRewindThread(threadId, frameId, force)
          }
        />
      )}

      <ApprovalModal
        approval={activeModalApproval}
        onRespond={props.actions.handleApprovalRespond}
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
        open={props.paletteOpen}
        snapshot={props.snapshot}
        onClose={() => props.setPaletteOpen(false)}
        onNavigateView={props.navigateView}
        onSelectThread={props.setSelectedThreadId}
        onSelectSession={(pid, sid) => {
          props.setSelectedProjectId(pid);
          props.setSelectedSessionId(sid);
        }}
        onCreateThread={openThreadModal}
        onRefresh={() => void props.refreshSnapshot()}
      />

      <NewThreadModal
        open={modalOpen}
        intent={modalIntent}
        projects={props.uniqueProjects}
        defaultProjectId={props.selectedProjectId}
        defaultWorkspace={props.snapshot.workspace}
        onClose={() => setModalOpen(false)}
        onSubmit={props.actions.handleModalSubmit}
      />

      {folderModalOpen && (
        <OpenFolderModal
          folderPathInput={folderPathInput}
          onFolderPathInputChange={setFolderPathInput}
          onClose={() => setFolderModalOpen(false)}
          onOpenProject={(path) => void props.actions.createProjectFromPath(path)}
        />
      )}

      {props.splashMounted && <SplashScreen fading={props.splashFading} />}

      {props.toast && (
        <div
          role="status"
          className={`fixed right-5 bottom-5 z-50 max-w-md rounded-lg border px-3.5 py-2.5 text-[13px] ${
            props.toast.isError
              ? "border-rose-500/40 bg-[#24191c] text-rose-200"
              : "border-[#2D313A] bg-[#202329] text-[#ECEEF2]"
          }`}
        >
          {props.toast.message}
        </div>
      )}
    </div>
  );
}
