import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  ArrowUpCircle,
  Boxes,
  Brain,
  Copy,
  FileDiff,
  Folder,
  FolderOpen,
  Globe,
  KeyRound,
  LayoutGrid,
  MessageSquare,
  Minus,
  Network,
  PanelLeftOpen,
  PanelRightOpen,
  RotateCcw,
  Settings,
  ShieldAlert,
  Square,
  WifiOff,
  X,
} from "lucide-react";
import { ApprovalModal } from "./components/ApprovalModal";
import { ArchiveSettingsPanel } from "./components/ArchiveSettingsPanel";
import { UpdatesSettingsPanel } from "./components/UpdatesSettingsPanel";
import { FirstRunOnboardingModal } from "./components/FirstRunOnboardingModal";
import { RepoTrustBanner } from "./components/RepoTrustBanner";
import { resolveLocalSlashPrompt } from "./lib/slashCommands";
import { HooksSettingsPanel } from "./components/HooksSettingsPanel";
import {
  BtwSideChatDrawer,
  buildMainChatContextSnapshot,
} from "./components/BtwSideChatDrawer";
import { SparkyAvatar } from "./components/SparkyAvatar";
import {
  SparkyCompanion,
  type SparkySpeechBubble,
} from "./components/SparkyCompanion";
import { SparkyDrawer } from "./components/SparkyDrawer";
import { SparkySettingsPanel } from "./components/SparkySettingsPanel";
import { SparkyVoiceOrb } from "./components/SparkyVoiceOrb";
import { analyzeSparkySelfLearning, appendLearnedBullet } from "./lib/sparkyLearning";
import {
  deriveProjectNameFromPath,
  formatProjectsForSparkyContext,
  loadSparkyProjects,
  saveSparkyProjects,
  type SparkyProjectLocation,
} from "./lib/sparkyProjects";
import {
  SPARKY_THREAD_PREFIX,
  buildAllChatsContextSnapshot,
  buildFinishedThreadBriefing,
  buildSimpleSparkyContext,
  computeSparkyRadar,
  isInternalHelperThread,
  resolveRequestedModel,
  shouldAttachAllChatsContext,
  type FinishedThreadBriefing,
} from "./lib/sparkyMonitor";
import { clampCompactTokens } from "./lib/modelLimits";
import { savedContextWindow } from "./lib/contextWindow";
import {
  buildLiveModelsByProvider,
  mergeProviderModelsCache,
  resolveAvailableModels,
} from "./lib/modelCatalog";
import {
  isModelHidden,
  loadModelPrefs,
  saveModelPrefs,
  showAllModels,
  toggleFavoriteModel,
  toggleHiddenModel,
  type ModelPrefs,
} from "./lib/modelPrefs";
import {
  loadModelReasoningPrefs,
  resolveReasoningLevelForModel,
  saveModelReasoningPrefs,
  type ReasoningPrefsMap,
} from "./lib/modelReasoning";
import type { ExternalChatMessage } from "./lib/tauri";
import { CommandPalette } from "./components/CommandPalette";
import type { ComposerMode } from "./components/ComposerCard";
import { InspectorDrawer, type InspectorTab } from "./components/InspectorDrawer";
import {
  NewConversationModal,
  type NewConversationSelection,
} from "./components/NewConversationModal";
import {
  deduplicateProjects,
  folderBasename,
  NewThreadModal,
  type NewThreadSelection,
} from "./components/NewThreadModal";
import { deriveThreadTitle, Sidebar } from "./components/Sidebar";
import type { SparkyConnectPresetInput } from "./components/SparkyBrainSetupWizard";
import { installGlobalLogCapture, logAppEvent } from "./lib/appLogger";
import {
  SPARKY_SETUP_SCRIPTS,
  detectSparkyBrainCommand,
  formatFriendlyModelName,
  type SparkyBrainSetupPath,
} from "./lib/sparkyBrainSetup";
import {
  SparkyLiveClient,
  type LiveCallState,
} from "./lib/sparkyLiveClient";
import {
  sparkyHistoryAppend,
  sparkyHistoryClear,
  sparkyHistoryLoad,
  sparkyLearningGetPrefs,
  sparkyLearningReflectNow,
  sparkyProjectsScan,
} from "./lib/sparkyMemory";
import {
  listenMobileSparkyAsk,
  mobileRelaySendSparkyReply,
} from "./lib/mobileRelay";
import {
  DEFAULT_SPARKY_VOICE_PREFS,
  FALLBACK_NEURAL_VOICES,
  SparkyVoicePlayer,
  isMicCaptureSupported,
  matchesHotkey,
  startAudioVoiceCapture,
  type AntigravitySessionSummary,
  type LocalVoicePackProgress,
  type SparkyInboxEntry,
  type SparkyPersonaFile,
  type SparkyVoicePreferences,
  type SparkyVoiceStatus,
  type SpeechSessionHandle,
  type VoiceDescriptor,
} from "./lib/sparkyVoice";
import {
  DEFAULT_UPDATE_PREFERENCES,
  normalizeVersionTag,
  shouldShowUpdatePill,
  type UpdateCheckResult,
  type UpdatePreferences,
  type UpdateProgressEvent,
} from "./lib/updater";
import {
  antigravityListSessions,
  browserListTabs,
  createOfflineSnapshot,
  getSnapshot,
  gitWorktreeList,
  hooksDelete,
  hooksImport,
  hooksList,
  hooksSave,
  hooksToggle,
  isTauriRuntime,
  listenAntigravityAlerts,
  listenAntigravitySessions,
  listenHarnessEvents,
  listenHarnessPatches,
  listenSparkyInbox,
  listenSparkyVoicePackProgress,
  listenUpdaterProgress,
  memoryAsk,
  memoryCommitmentsList,
  memoryCommitmentsUpdate,
  memoryDelete,
  memoryGraph,
  memoryList,
  memoryOrganize,
  memoryPin,
  memorySave,
  memorySearch,
  memoryVoiceIngest,
  openExternalUrl,
  pickFolder,
  pluginInstall,
  pluginListAvailable,
  pluginListInstalled,
  pluginRegistrySync,
  pluginSetEnabled,
  pluginUninstall,
  sendRpc,
  sparkyPersonaContext,
  sparkyPersonaList,
  sparkyPersonaReset,
  sparkyPersonaSave,
  sparkyVoiceGetPrefs,
  sparkyVoiceInstallPack,
  boardCardCreate,
  sparkyLiveSendToolResponse,
  sparkyVoiceInstallPiper,
  sparkyVoiceListVoices,
  sparkyVoiceSetPrefs,
  sparkyVoiceStatus,
  sparkyVoiceSynthesize,
  sparkyVoiceTranscribe,
  threadFork,
  threadRewind,
  ThreadRewindConflictError,
  threadSetModel,
  updaterCheck,
  updaterDownloadAndInstall,
  updaterGetState,
  updaterSetPreferences,
} from "./lib/tauri";
import type {
  AppSettingsState,
  ApprovalDecision,
  AuthMode,
  BrowserTab,
  Commitment,
  McpServerConfig,
  MemoryEntry,
  MemoryKind,
  MemoryScope,
  PluginKind,
  AccessMode,
  HookConfig,
  ProviderKind,
  SessionView,
  StudioSnapshot,
  StudioViewId,
} from "./lib/types";
import {
  applyThemeToDocument,
  getWallpaperStyle,
  loadAppearancePrefs,
  saveAppearancePrefs,
  type AppearancePrefs,
} from "./lib/themes";
import {
  DEFAULT_APP_SETTINGS,
  loadWorkspaceState,
  saveWorkspaceState,
} from "./lib/workspaceState";
import {
  loadOnboardingState,
  markOnboardingCompleted,
  resetOnboardingState,
} from "./lib/onboarding";
import {
  applyAdhdDocumentAttributes,
  applyAdhdPromptPrefix,
  loadAdhdPrefs,
  saveAdhdPrefs,
  type AdhdPrefs,
} from "./lib/adhdMode";
import {
  loadBrowserPrefs,
  saveBrowserPrefs,
  type BrowserPrefs,
} from "./components/BrowserSettingsPanel";
import {
  displayNameFor,
  getEntityColorDef,
  getEntityIconDef,
  loadEntityMetaStore as loadEntityMeta,
  saveEntityMetaStore as saveEntityMeta,
  type EntityMetaStore,
} from "./lib/entityMeta";
import { ApprovalsView } from "./views/ApprovalsView";
import { BrowserView } from "./views/BrowserView";
import { ChatView } from "./views/ChatView";
import { ConnectorsView } from "./views/ConnectorsView";
import { DiffsView } from "./views/DiffsView";
import { MemoryView } from "./views/MemoryView";
import { PluginsView } from "./views/PluginsView";
import { SettingsView, type SettingsCategory } from "./views/SettingsView";
import { SparkyControlCenterView } from "./views/SparkyControlCenterView";
import { SwarmBoardView } from "./views/SwarmBoardView";

interface ToastState {
  message: string;
  isError: boolean;
}

const VIEW_LABELS: Record<StudioViewId, string> = {
  chat: "Chat",
  sparky: "Sparky Master Control",
  swarm: "Swarm Board",
  diffs: "Diffs",
  approvals: "Approvals",
  connectors: "Connectors & MCP",
  settings: "Settings",
  memory: "Memory",
  browser: "Browser",
  plugins: "Marketplace",
};

export function App() {
  const initialWorkspace = useMemo(() => loadWorkspaceState(), []);

  const [snapshot, setSnapshot] = useState<StudioSnapshot>(() => createOfflineSnapshot());
  const [viewHistory, setViewHistory] = useState<StudioViewId[]>([initialWorkspace.activeView]);
  const [historyIndex, setHistoryIndex] = useState(0);
  const activeView = viewHistory[historyIndex] ?? "swarm";
  const [sidebarCollapsed, setSidebarCollapsed] = useState(false);
  const [inspectorOpen, setInspectorOpen] = useState(false);
  const [inspectorTab, setInspectorTab] = useState<InspectorTab>("session");
  const [liveDiffCount, setLiveDiffCount] = useState(0);
  const [selectedDiffFile, setSelectedDiffFile] = useState<string | null>(null);
  const [selectedDiffFileSeq, setSelectedDiffFileSeq] = useState(0);
  const [btwOpen, setBtwOpen] = useState(false);
  const [btwThreadByMain, setBtwThreadByMain] = useState<Record<string, string>>({});
  const [hooks, setHooks] = useState<HookConfig[]>([]);
  const [settingsCategory, setSettingsCategory] = useState<SettingsCategory | undefined>(undefined);
  const [settingsCategorySeq, setSettingsCategorySeq] = useState(0);
  const [accessMode, setAccessMode] = useState<AccessMode>(() => {
    try {
      const saved = localStorage.getItem("darkhorse.accessMode");
      if (saved === "read_only" || saved === "workspace_write" || saved === "full_access") {
        return saved;
      }
    } catch {
      return "workspace_write";
    }
    return "workspace_write";
  });
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [newConvOpen, setNewConvOpen] = useState(false);
  const [rewindConflict, setRewindConflict] = useState<{
    threadId: string;
    frameId: number;
    message: string;
    conflictingFiles: string[];
  } | null>(null);

  const [selectedProjectId, setSelectedProjectId] = useState<string | null>(
    initialWorkspace.selectedProjectId,
  );
  const [selectedSessionId, setSelectedSessionId] = useState<string | null>(
    initialWorkspace.selectedSessionId,
  );
  const [selectedThreadId, setSelectedThreadId] = useState<string | null>(
    initialWorkspace.selectedThreadId,
  );
  const [browserTabs, setBrowserTabs] = useState<BrowserTab[]>([]);
  const [activeBrowserTabId, setActiveBrowserTabId] = useState<string | null>(null);
  const [draftsByThread, setDraftsByThread] = useState<Record<string, string>>(
    initialWorkspace.draftsByThread,
  );
  const [openTabs, setOpenTabs] = useState<string[]>(initialWorkspace.openTabs);
  const [entityMetaStore, setEntityMetaStore] = useState<EntityMetaStore>(() => loadEntityMeta());
  const [appSettings, setAppSettings] = useState<AppSettingsState>(initialWorkspace.settings);
  const [appearancePrefs, setAppearancePrefs] = useState<AppearancePrefs>(() => loadAppearancePrefs());
  const [selectedModel, setSelectedModel] = useState("");
  const [pendingModel, setPendingModel] = useState<string | null>(null);
  const [compactAtTokensByThread, setCompactAtTokensByThread] = useState<
    Record<string, number | null>
  >({});
  const [modalOpen, setModalOpen] = useState(false);
  const [modalIntent, setModalIntent] = useState<"thread" | "project">("thread");
  const [folderModalOpen, setFolderModalOpen] = useState(false);
  const [folderPathInput, setFolderPathInput] = useState("");
  const [dismissedApprovalIds, setDismissedApprovalIds] = useState<Record<string, boolean>>({});
  const [toast, setToast] = useState<ToastState | null>(null);
  const [isMaximized, setIsMaximized] = useState(false);
  const [splashFading, setSplashFading] = useState(false);
  const [splashMounted, setSplashMounted] = useState(true);
  const [onboardingOpen, setOnboardingOpen] = useState<boolean>(
    () => !loadOnboardingState().completed,
  );
  const [adhdPrefs, setAdhdPrefs] = useState<AdhdPrefs>(() => loadAdhdPrefs());
  const [browserPrefs, setBrowserPrefs] = useState<BrowserPrefs>(() => loadBrowserPrefs());
  const [modelReasoningPrefs, setModelReasoningPrefs] = useState<ReasoningPrefsMap>(() =>
    loadModelReasoningPrefs(),
  );
  const [sparkyDrawerOpen, setSparkyDrawerOpen] = useState(false);
  const [worktreeSummary, setWorktreeSummary] = useState<{
    total: number;
    mergedClean: number;
    dirty: number;
    prunable: number;
  }>({ total: 0, mergedClean: 0, dirty: 0, prunable: 0 });
  const [sparkyFloatingVisible, setSparkyFloatingVisible] = useState<boolean>(() => {
    if (typeof window === "undefined" || !window.localStorage) return true;
    try {
      const saved = window.localStorage.getItem("darkhorse.sparky.visible.v1");
      return saved === null ? true : saved === "true";
    } catch {
      return true;
    }
  });
  const [sparkyResetSignal, setSparkyResetSignal] = useState(0);
  const [sparkyThreadId, setSparkyThreadId] = useState<string | null>(null);
  const [sparkyModelPref, setSparkyModelPref] = useState<string>(() => {
    if (typeof window === "undefined" || !window.localStorage) return "";
    try {
      return window.localStorage.getItem("darkhorse.sparky.model.v1") ?? "";
    } catch {
      return "";
    }
  });
  const [sparkyRecentlyFinishedIds, setSparkyRecentlyFinishedIds] = useState<string[]>([]);
  const [sparkySpeechBubble, setSparkySpeechBubble] = useState<SparkySpeechBubble | null>(null);
  const prevRunningThreadsRef = useRef<Set<string>>(new Set());
  const prevApprovalIdsRef = useRef<Set<string>>(new Set());

  const inTauri = isTauriRuntime();
  useEffect(() => {
    applyThemeToDocument(appearancePrefs);
    saveAppearancePrefs(appearancePrefs);
  }, [appearancePrefs]);
  const handleAppearanceChange = (next: AppearancePrefs) => {
    setAppearancePrefs(next);
    saveAppearancePrefs(next);
    applyThemeToDocument(next);
  };
  useEffect(() => {
    saveEntityMeta(entityMetaStore);
  }, [entityMetaStore]);
  useEffect(() => {
    if (!inTauri) return;
    void import("@tauri-apps/api/core")
      .then(({ invoke }) =>
        invoke("set_git_commit_user_only", {
          userOnly: appSettings.git_commit_user_only,
        }),
      )
      .catch(() => undefined);
  }, [appSettings.git_commit_user_only, inTauri]);
  useEffect(() => {
    saveWorkspaceState({
      version: 1,
      activeView,
      selectedProjectId,
      selectedSessionId,
      selectedThreadId,
      openTabs,
      draftsByThread,
      settings: appSettings,
    });
  }, [
    activeView,
    selectedProjectId,
    selectedSessionId,
    selectedThreadId,
    openTabs,
    draftsByThread,
    appSettings,
  ]);

  useEffect(() => {
    if (selectedThreadId) {
      setOpenTabs((prev) =>
        prev.includes(selectedThreadId) ? prev : [...prev, selectedThreadId],
      );
    }
  }, [selectedThreadId]);

  const navigateView = useCallback((view: StudioViewId) => {
    setToast((prev) => (prev && !prev.isError ? null : prev));
    setViewHistory((prev) => {
      const sliced = prev.slice(0, historyIndex + 1);
      if (sliced[sliced.length - 1] === view) return sliced;
      const next = [...sliced, view];
      setHistoryIndex(next.length - 1);
      return next;
    });
  }, [historyIndex]);

  const goBack = useCallback(() => {
    setToast((prev) => (prev && !prev.isError ? null : prev));
    setHistoryIndex((idx) => Math.max(0, idx - 1));
  }, []);

  const goForward = useCallback(() => {
    setToast((prev) => (prev && !prev.isError ? null : prev));
    setHistoryIndex((idx) => Math.min(viewHistory.length - 1, idx + 1));
  }, [viewHistory.length]);
  const showToast = useCallback((message: string, isError = false) => {
    logAppEvent(isError ? "error" : "info", "studio.toast", message);
    setToast({ message, isError });
  }, []);

  useEffect(() => {
    installGlobalLogCapture();
  }, []);

  useEffect(() => {
    if (!toast) return;
    const ms = toast.isError ? 4500 : 2400;
    const id = window.setTimeout(() => setToast(null), ms);
    return () => window.clearTimeout(id);
  }, [toast]);

  const applySnapshot = useCallback((next: StudioSnapshot) => {
    setSnapshot(next);
    setSelectedThreadId((prev) => prev ?? next.threads[0]?.summary.thread_id ?? null);
    const uniqueProjects = deduplicateProjects(next.hierarchy?.projects ?? []);
    const firstProj = uniqueProjects[0];
    setSelectedProjectId((prev) => {
      if (prev && uniqueProjects.some((p) => p.project.id === prev)) {
        return prev;
      }
      return firstProj?.project.id ?? null;
    });
    if (firstProj?.sessions[0]) {
      setSelectedSessionId((prev) => {
        if (prev && uniqueProjects.some((p) => p.sessions.some((s) => s.session.id === prev))) {
          return prev;
        }
        return firstProj.sessions[0].session.id;
      });
    } else if (uniqueProjects.length === 0) {
      setSelectedSessionId(null);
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
    let unlistenPatch: (() => void) | null = null;
    void listenHarnessEvents(applySnapshot).then((fn) => {
      unlisten = fn;
    });
    void listenHarnessPatches((patch) => {
      if (patch.kind !== "append_delta") return;
      setSnapshot((prev) => {
        const idx = prev.threads.findIndex((t) => t.summary.thread_id === patch.thread_id);
        if (idx === -1) return prev;
        const target = prev.threads[idx];
        const items = [...target.items];
        const existingIdx = items.findIndex(
          (it) => it.kind === "assistant_text" && it.item_id === patch.item_id,
        );
        if (existingIdx !== -1) {
          const cur = items[existingIdx];
          if (cur.kind === "assistant_text") {
            items[existingIdx] = { ...cur, text: cur.text + patch.delta };
          }
        } else {
          items.push({
            kind: "assistant_text",
            item_id: patch.item_id,
            turn_id: patch.turn_id,
            text: patch.delta,
            timestamp: new Date().toISOString(),
          });
        }
        const nextThreads = [...prev.threads];
        nextThreads[idx] = { ...target, items };
        return { ...prev, threads: nextThreads };
      });
    }).then((fn) => {
      unlistenPatch = fn;
    });
    const onVisChange = () => {
      document.documentElement.dataset.docHidden = document.hidden ? "true" : "false";
    };
    onVisChange();
    document.addEventListener("visibilitychange", onVisChange);
    if (isTauriRuntime()) {
      void browserListTabs()
        .then(({ tabs: restoredTabs, active_tab_id: restoredActiveId }) => {
          if (restoredTabs.length > 0) {
            setBrowserTabs(restoredTabs);
            setActiveBrowserTabId((prev) =>
              prev ??
              (restoredActiveId && restoredTabs.some((t) => t.id === restoredActiveId)
                ? restoredActiveId
                : (restoredTabs[0]?.id ?? null)),
            );
          }
        })
        .catch(() => {});
    }
    return () => {
      if (fadeTimer !== null) window.clearTimeout(fadeTimer);
      if (unlisten) unlisten();
      if (unlistenPatch) unlistenPatch();
      document.removeEventListener("visibilitychange", onVisChange);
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

  const [providerModelsCache, setProviderModelsCache] = useState<Record<string, string[]>>(() => {
    try {
      const raw = localStorage.getItem("darkhorse.providerModelsCache.v1");
      if (!raw) return {};
      const parsed = JSON.parse(raw) as Record<string, unknown>;
      if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) return {};
      const out: Record<string, string[]> = {};
      for (const [k, v] of Object.entries(parsed)) {
        if (Array.isArray(v)) {
          const clean = v.filter(
            (m): m is string => typeof m === "string" && m.trim().length > 0,
          );
          if (clean.length > 0) out[k] = clean;
        }
      }
      return out;
    } catch {
      return {};
    }
  });

  const liveModelsByProvider = useMemo(
    () => buildLiveModelsByProvider(snapshot.connectors),
    [snapshot.connectors],
  );

  const connectorsLoading = useMemo(() => {
    if (!snapshot.harness_connected) return true;
    if (snapshot.connectors.length === 0) return true;
    return snapshot.connectors.some((c) =>
      (c.error ?? "").toLowerCase().includes("waiting for agent-harness"),
    );
  }, [snapshot.connectors, snapshot.harness_connected]);

  useEffect(() => {
    if (connectorsLoading) return;
    setProviderModelsCache((prev) => {
      const { next, changed } = mergeProviderModelsCache(prev, liveModelsByProvider);
      if (!changed) return prev;
      try {
        localStorage.setItem("darkhorse.providerModelsCache.v1", JSON.stringify(next));
      } catch {
        void 0;
      }
      return next;
    });
  }, [connectorsLoading, liveModelsByProvider]);

  const availableModels = useMemo(
    () =>
      resolveAvailableModels(
        snapshot.connectors,
        liveModelsByProvider,
        providerModelsCache,
      ),
    [liveModelsByProvider, providerModelsCache, snapshot.connectors],
  );

  const [cachedModels, setCachedModels] = useState<string[]>(() => {
    try {
      const raw = localStorage.getItem("darkhorse.cachedModels");
      const parsed = raw ? JSON.parse(raw) : [];
      return Array.isArray(parsed) ? parsed.filter((m): m is string => typeof m === "string" && m.trim().length > 0) : [];
    } catch {
      return [];
    }
  });

  const [modelPrefs, setModelPrefs] = useState<ModelPrefs>(() => loadModelPrefs());

  const handleToggleFavoriteModel = useCallback((model: string) => {
    setModelPrefs((prev) => {
      const next = toggleFavoriteModel(prev, model);
      saveModelPrefs(next);
      return next;
    });
  }, []);

  const handleToggleHiddenModel = useCallback((model: string) => {
    setModelPrefs((prev) => {
      const next = toggleHiddenModel(prev, model);
      saveModelPrefs(next);
      return next;
    });
  }, []);

  const handleShowAllModels = useCallback(() => {
    setModelPrefs((prev) => {
      const next = showAllModels(prev, effectiveModelsRef.current);
      saveModelPrefs(next);
      return next;
    });
  }, []);

  useEffect(() => {
    if (!connectorsLoading) {
      setCachedModels(availableModels);
      try {
        localStorage.setItem("darkhorse.cachedModels", JSON.stringify(availableModels));
      } catch {
        void 0;
      }
    }
  }, [availableModels, connectorsLoading]);

  const effectiveAvailableModels =
    availableModels.length > 0 ? availableModels : connectorsLoading ? cachedModels : [];

  useEffect(() => {
    if (effectiveAvailableModels.length === 0) return;
    if (selectedModel && effectiveAvailableModels.includes(selectedModel)) return;
    const preferred =
      (appSettings.default_model.trim() &&
      effectiveAvailableModels.includes(appSettings.default_model.trim())
        ? appSettings.default_model.trim()
        : "") ||
      modelPrefs.favorites.find((m) => effectiveAvailableModels.includes(m)) ||
      effectiveAvailableModels.find((m) => !modelPrefs.hidden.includes(m)) ||
      effectiveAvailableModels[0];
    if (preferred) {
      setSelectedModel(preferred);
    }
  }, [
    appSettings.default_model,
    effectiveAvailableModels,
    modelPrefs.favorites,
    modelPrefs.hidden,
    selectedModel,
  ]);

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
    activeThread?.summary.workspace_dir?.trim() ||
    activeProject?.project.workspace_root?.trim() ||
    snapshot.workspace?.trim() ||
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

  const runRpcActionOrThrow = useCallback(
    async (
      method: string,
      params: Record<string, unknown> | null,
      successMsg?: string,
    ) => {
      const res = await sendRpc(method, params);
      if (successMsg) showToast(successMsg);
      await refreshSnapshot();
      return res;
    },
    [refreshSnapshot, showToast],
  );

  const [updaterCurrentVersion, setUpdaterCurrentVersion] = useState("0.1.1");
  const [updaterPrefs, setUpdaterPrefs] = useState<UpdatePreferences>(DEFAULT_UPDATE_PREFERENCES);
  const [updaterLastCheck, setUpdaterLastCheck] = useState<UpdateCheckResult | null>(null);
  const [updaterProgress, setUpdaterProgress] = useState<UpdateProgressEvent | null>(null);
  const [updaterChecking, setUpdaterChecking] = useState(false);
  const [updaterInstalling, setUpdaterInstalling] = useState(false);

  const hasAnyActiveTurn = useMemo(
    () => snapshot.threads.some((t) => Boolean(t.active_turn_id)),
    [snapshot.threads],
  );

  const updatePillVisible = useMemo(
    () => shouldShowUpdatePill(updaterLastCheck, updaterPrefs),
    [updaterLastCheck, updaterPrefs],
  );

  const handleCheckUpdates = useCallback(
    async (manual = true) => {
      if (updaterChecking) return;
      setUpdaterChecking(true);
      try {
        const res = await updaterCheck(manual);
        setUpdaterCurrentVersion(res.current_version);
        setUpdaterLastCheck(res);
        setUpdaterPrefs((prev) => ({ ...prev, last_checked_at: res.checked_at }));
        if (manual) {
          if (res.error) {
            showToast(`Update check failed: ${res.error}`, true);
          } else if (res.available && res.latest_version) {
            showToast(`DarkHorse v${normalizeVersionTag(res.latest_version)} is available`);
          } else {
            showToast(`DarkHorse v${normalizeVersionTag(res.current_version)} is up to date`);
          }
        }
      } catch (err) {
        if (manual) {
          showToast(
            `Update check failed: ${err instanceof Error ? err.message : String(err)}`,
            true,
          );
        }
      } finally {
        setUpdaterChecking(false);
      }
    },
    [showToast, updaterChecking],
  );

  const handleInstallUpdate = useCallback(
    async (force = false) => {
      if (updaterInstalling) return;
      setUpdaterInstalling(true);
      try {
        await updaterDownloadAndInstall(force);
      } catch (err) {
        showToast(err instanceof Error ? err.message : String(err), true);
        setUpdaterInstalling(false);
      }
    },
    [showToast, updaterInstalling],
  );

  const handleUpdateUpdaterPrefs = useCallback(
    async (next: UpdatePreferences) => {
      setUpdaterPrefs(next);
      try {
        const saved = await updaterSetPreferences(next);
        setUpdaterPrefs(saved);
      } catch (err) {
        showToast(
          `Failed to save update settings: ${err instanceof Error ? err.message : String(err)}`,
          true,
        );
      }
    },
    [showToast],
  );

  const [updaterLoaded, setUpdaterLoaded] = useState(false);
  const notifiedUpdateVersionRef = useRef<string | null>(null);

  useEffect(() => {
    let active = true;
    let unlisten: (() => void) | null = null;

    void listenUpdaterProgress((ev) => {
      if (!active) return;
      setUpdaterProgress(ev);
      if (ev.stage === "error") {
        setUpdaterInstalling(false);
      }
    }).then((fn) => {
      if (!active) {
        fn();
      } else {
        unlisten = fn;
      }
    });

    void updaterGetState()
      .then((state) => {
        if (!active) return;
        setUpdaterCurrentVersion(state.current_version);
        setUpdaterPrefs(state.preferences);
        if (state.last_check) setUpdaterLastCheck(state.last_check);
        setUpdaterLoaded(true);
      })
      .catch(() => {
        if (active) setUpdaterLoaded(true);
      });

    return () => {
      active = false;
      if (unlisten) unlisten();
    };
  }, []);

  useEffect(() => {
    if (!updaterLoaded || !updaterPrefs.auto_check) return;
    let active = true;

    const runBackgroundCheck = () => {
      void updaterCheck(false)
        .then((res) => {
          if (!active) return;
          setUpdaterCurrentVersion(res.current_version);
          setUpdaterLastCheck(res);
          setUpdaterPrefs((prev) => ({ ...prev, last_checked_at: res.checked_at }));
          if (shouldShowUpdatePill(res, updaterPrefs) && res.latest_version) {
            const ver = normalizeVersionTag(res.latest_version);
            if (notifiedUpdateVersionRef.current !== ver) {
              notifiedUpdateVersionRef.current = ver;
              const notice = `DarkHorse v${ver} is available — open Settings -> Updates to install.`;
              showToast(notice);
              setSparkySpeechBubble({
                id: `update-${ver}`,
                text: notice,
                threadId: null,
              });
              if (
                typeof Notification !== "undefined" &&
                Notification.permission === "granted"
              ) {
                try {
                  new Notification(`DarkHorse v${ver} Available`, { body: notice });
                } catch {
                  void 0;
                }
              }
              const vPrefs = voicePrefsRef.current;
              if (!vPrefs.muted && vPrefs.speak_proactive_alerts) {
                void voicePlayerRef.current?.speak(
                  `DarkHorse version ${ver} is ready to install in Settings.`,
                  vPrefs,
                );
              }
            }
          }
          if (updaterPrefs.auto_download && res.available && res.can_auto_install) {
            setUpdaterInstalling(true);
            void updaterDownloadAndInstall(false, true).catch(() => {
              if (active) setUpdaterInstalling(false);
            });
          }
        })
        .catch(() => {});
    };

    const startupTimer = window.setTimeout(runBackgroundCheck, 5000);
    const intervalTimer = window.setInterval(runBackgroundCheck, 6 * 60 * 60 * 1000);

    return () => {
      active = false;
      window.clearTimeout(startupTimer);
      window.clearInterval(intervalTimer);
    };
  }, [
    updaterLoaded,
    updaterPrefs.auto_check,
    updaterPrefs.auto_download,
    updaterPrefs.channel,
    updaterPrefs.skipped_version,
  ]);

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
        throw new Error("Project not found");
      }
      const displayName = folderBasename(pv.project.workspace_root || pv.project.name);
      setSelectedProjectId(projectId);
      let sessionId: string | undefined = pv.sessions[0]?.session.id;
      if (!sessionId) {
        const sessRes = await runRpcActionOrThrow("session/create", {
          project_id: projectId,
          title: `${displayName} Session`,
        });
        sessionId = (sessRes?.result as { session?: { id?: string } } | undefined)?.session?.id;
        if (!sessionId) throw new Error("Session creation failed");
      }
      if (sessionId) {
        setSelectedSessionId(sessionId);
      }
      const title = customTitle?.trim() || "Untitled";
      const thRes = await runRpcActionOrThrow("thread/create", {
        title,
        workspace_dir: pv.project.workspace_root,
        model: selectedModel,
        session_id: sessionId,
      });
      const threadId = (thRes?.result as { thread?: { thread_id?: string } } | undefined)?.thread
        ?.thread_id;
      if (!threadId) throw new Error("Thread creation failed");
      void sendRpc("hierarchy/snapshot", {}).catch(() => {});
      setSelectedThreadId(threadId);
      navigateView("chat");
    },
    [navigateView, runRpcActionOrThrow, selectedModel, uniqueProjects],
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
        let createdSessionId: string | undefined;
        if (projectId) {
          setSelectedProjectId(projectId);
          const sessRes = await runRpcAction("session/create", {
            project_id: projectId,
            title: `${name} Session`,
          });
          createdSessionId = (sessRes?.result as { session?: { id?: string } } | undefined)?.session
            ?.id;
          if (createdSessionId) {
            setSelectedSessionId(createdSessionId);
          }
        }
        const thRes = await runRpcAction(
          "thread/create",
          {
            title: `${name} Chat`,
            workspace_dir: trimmed,
            model: selectedModel,
            ...(createdSessionId ? { session_id: createdSessionId } : {}),
          },
          `Started "${name} Chat"`,
        );
        void sendRpc("hierarchy/snapshot", {}).catch(() => {});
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
    [navigateView, runRpcAction, selectedModel, showToast],
  );

  const handleOpenProjectFolder = useCallback(() => {
    setFolderModalOpen(true);
  }, []);

  const handleOpenNewConversationModal = useCallback(() => {
    setNewConvOpen(true);
  }, []);

  const handleNewConversationInProject = useCallback(
    async (projectId: string, customTitle?: string) => {
      const pv = (snapshot.hierarchy?.projects ?? []).find((p) => p.project.id === projectId);
      if (!pv) {
        throw new Error("Selected project was not found");
      }
      setSelectedProjectId(projectId);
      let sessionId: string | undefined = pv.sessions[0]?.session.id;
      if (!sessionId) {
        const sessRes = await runRpcActionOrThrow("session/create", {
          project_id: projectId,
          title: `${pv.project.name} Session`,
        });
        sessionId = (sessRes?.result as { session?: { id?: string } } | undefined)?.session?.id;
        if (!sessionId) throw new Error("Session creation failed");
      }
      if (sessionId) {
        setSelectedSessionId(sessionId);
      }
      const title = customTitle?.trim() || `${pv.project.name} Chat`;
      const thRes = await runRpcActionOrThrow(
        "thread/create",
        {
          title,
          workspace_dir: pv.project.workspace_root,
          model: selectedModel,
          session_id: sessionId,
        },
        `Started "${title}" in ${pv.project.name}`,
      );
      void sendRpc("hierarchy/snapshot", {}).catch(() => {});
      const threadId = (thRes?.result as { thread?: { thread_id?: string } } | undefined)?.thread
        ?.thread_id;
      if (!threadId) throw new Error("Thread creation failed");
      setSelectedThreadId(threadId);
      navigateView("chat");
    },
    [navigateView, runRpcActionOrThrow, snapshot.hierarchy],
  );

  const handleConfirmNewConversation = useCallback(
    async (selection: NewConversationSelection) => {
      if (selection.mode === "project") {
        await handleNewConversationInProject(selection.projectId, selection.title);
        return;
      }
      if (selection.mode === "folder") {
        const trimmed = selection.folderPath.trim();
        const name = folderBasename(trimmed);
        const projRes = await runRpcActionOrThrow(
          "project/create",
          { name, workspace_root: trimmed },
          `Opened project "${name}"`,
        );
        const projectId = (projRes?.result as { project?: { id?: string } } | undefined)?.project
          ?.id;
        if (!projectId) throw new Error("Project creation failed");
        setSelectedProjectId(projectId);
        const sessRes = await runRpcActionOrThrow("session/create", {
          project_id: projectId,
          title: `${name} Session`,
        });
        const sessionId = (sessRes?.result as { session?: { id?: string } } | undefined)?.session
          ?.id;
        if (!sessionId) throw new Error("Session creation failed");
        setSelectedSessionId(sessionId);
        const thRes = await runRpcActionOrThrow(
          "thread/create",
          {
            title: selection.title,
            workspace_dir: trimmed,
            model: selectedModel,
            session_id: sessionId,
          },
          `Started "${selection.title}"`,
        );
        void sendRpc("hierarchy/snapshot", {}).catch(() => {});
        const threadId = (thRes?.result as { thread?: { thread_id?: string } } | undefined)?.thread
          ?.thread_id;
        if (!threadId) throw new Error("Thread creation failed");
        setSelectedThreadId(threadId);
        navigateView("chat");
        return;
      }

      const res = await runRpcActionOrThrow(
        "thread/create",
        { title: selection.title, workspace_dir: snapshot.workspace ?? undefined },
        `Started "${selection.title}"`,
      );
      const createdId = (res?.result as { thread?: { thread_id?: string } } | undefined)?.thread
        ?.thread_id;
      if (!createdId) throw new Error("Thread creation failed");
      setSelectedThreadId(createdId);
      navigateView("chat");
    },
    [handleNewConversationInProject, navigateView, runRpcActionOrThrow, snapshot.workspace],
  );

  const handleRefreshHooks = useCallback(async () => {
    try {
      const list = await hooksList();
      setHooks(list);
    } catch (err) {
      showToast(err instanceof Error ? err.message : String(err), true);
    }
  }, [showToast]);

  useEffect(() => {
    void hooksList()
      .then((list) => setHooks(list))
      .catch(() => {});
  }, []);

  const handleSaveHook = useCallback(
    async (hook: HookConfig) => {
      try {
        const next = await hooksSave(hook);
        setHooks(next);
        showToast(`Saved hook "${hook.name}"`);
      } catch (err) {
        showToast(err instanceof Error ? err.message : String(err), true);
      }
    },
    [showToast],
  );

  const handleImportHooks = useCallback(
    async (incoming: HookConfig[]) => {
      try {
        const next = await hooksImport(incoming);
        setHooks(next);
        showToast(
          `Imported ${incoming.length} hook${incoming.length === 1 ? "" : "s"}`,
        );
      } catch (err) {
        showToast(err instanceof Error ? err.message : String(err), true);
      }
    },
    [showToast],
  );

  const handleToggleHook = useCallback(
    async (id: string, enabled: boolean) => {
      try {
        const next = await hooksToggle(id, enabled);
        setHooks(next);
        const target = next.find((h) => h.id === id);
        showToast(`${enabled ? "Enabled" : "Disabled"} hook "${target?.name ?? id}"`);
      } catch (err) {
        showToast(err instanceof Error ? err.message : String(err), true);
      }
    },
    [showToast],
  );

  const handleDeleteHook = useCallback(
    async (id: string) => {
      try {
        const next = await hooksDelete(id);
        setHooks(next);
        showToast("Deleted hook");
      } catch (err) {
        showToast(err instanceof Error ? err.message : String(err), true);
      }
    },
    [showToast],
  );

  const handleOpenSettingsCategory = useCallback(
    (cat: SettingsCategory) => {
      setSettingsCategory(cat);
      setSettingsCategorySeq((n) => n + 1);
      navigateView("settings");
    },
    [navigateView],
  );

  useEffect(() => {
    applyAdhdDocumentAttributes(adhdPrefs);
  }, [adhdPrefs]);

  const handleAdhdPrefsChange = useCallback((next: AdhdPrefs) => {
    setAdhdPrefs(next);
    saveAdhdPrefs(next);
  }, []);

  const handleBrowserPrefsChange = useCallback((next: BrowserPrefs) => {
    setBrowserPrefs(next);
    saveBrowserPrefs(next);
  }, []);

  const handleReasoningLevelChange = useCallback((modelId: string, level: string) => {
    const key = modelId.trim();
    if (!key) return;
    setModelReasoningPrefs((prev) => {
      const next = { ...prev, [key]: level };
      saveModelReasoningPrefs(next);
      return next;
    });
  }, []);

  useEffect(() => {
    if (!isTauriRuntime() || !snapshot.workspace) return;
    let cancelled = false;
    void gitWorktreeList(snapshot.workspace)
      .then((list) => {
        if (cancelled) return;
        setWorktreeSummary({
          total: list.length,
          mergedClean: list.filter((w) => w.category === "merged_clean").length,
          dirty: list.filter((w) => w.category === "dirty").length,
          prunable: list.filter((w) => w.category === "prunable").length,
        });
      })
      .catch(() => {
        void 0;
      });
    return () => {
      cancelled = true;
    };
  }, [snapshot.workspace]);

  const handleOpenWorktreeLogger = useCallback(() => {
    setSparkyDrawerOpen(false);
    setSettingsCategory("worktrees");
    setSettingsCategorySeq((n) => n + 1);
    navigateView("settings");
  }, [navigateView]);

  const handleRefreshConnectors = useCallback(async () => {
    await runRpcAction("connector/status", {});
  }, [runRpcAction]);

  const handleRefreshConnectorsWithToast = useCallback(async () => {
    await runRpcAction("connector/status", {}, "Connectors refreshed");
  }, [runRpcAction]);

  const handleRefreshSettingsCategory = useCallback(
    async (cat: SettingsCategory) => {
      if (cat === "hooks") {
        await handleRefreshHooks();
        showToast("Hooks refreshed");
        return;
      }
      if (cat === "models") {
        await runRpcAction("connector/status", {}, "Models refreshed");
        return;
      }
      if (cat === "connectors") {
        await Promise.all([
          runRpcAction("connector/status", {}),
          runRpcAction("mcp/list", { include_disabled: true }),
        ]);
        showToast("Connectors & MCP refreshed");
        return;
      }
      if (cat === "plugins") {
        await runRpcAction("plugin/registry_sync", {});
        await refreshSnapshot();
        showToast("Plugins refreshed");
        return;
      }
      await refreshSnapshot();
      showToast("Settings refreshed");
    },
    [handleRefreshHooks, refreshSnapshot, runRpcAction, showToast],
  );

  const handleAccessModeChange = useCallback(
    async (mode: AccessMode) => {
      setAccessMode(mode);
      try {
        localStorage.setItem("darkhorse.accessMode", mode);
      } catch {
        return;
      }
      const label =
        mode === "full_access"
          ? "Full access"
          : mode === "read_only"
            ? "Read-only"
            : "Ask before edits";
      await runRpcAction("policy/set_access_mode", { mode }, `Access control: ${label}`);
    },
    [runRpcAction],
  );

  useEffect(() => {
    if (!snapshot.harness_connected) return;
    if (snapshot.access_mode && snapshot.access_mode !== accessMode) {
      void sendRpc("policy/set_access_mode", { mode: accessMode }).catch(() => {});
    }
  }, [accessMode, snapshot.access_mode, snapshot.harness_connected]);

  const handleOpenFileDiff = useCallback((filePath: string) => {
    setSelectedDiffFile(filePath);
    setSelectedDiffFileSeq((n) => n + 1);
    setBtwOpen(false);
    setInspectorTab("diffs");
    setInspectorOpen(true);
  }, []);

  const handleSendPrompt = useCallback(
    async (threadId: string, prompt: string, model?: string) => {
      const slashResolved = resolveLocalSlashPrompt(prompt);
      if (slashResolved?.error) {
        showToast(slashResolved.error, true);
        return;
      }
      const targetThread = snapshot.threads.find((t) => t.summary.thread_id === threadId);
      const threadActiveModel =
        targetThread?.active_model?.trim() || targetThread?.summary.active_model?.trim() || "";
      const resolvedModel =
        model?.trim() ||
        threadActiveModel ||
        selectedModel.trim() ||
        availableModels[0]?.trim() ||
        undefined;
      const customCompact =
        compactAtTokensByThread[threadId] ?? compactAtTokensByThread.__default__ ?? null;
      const resolvedReasoning = resolveReasoningLevelForModel(resolvedModel, modelReasoningPrefs);
      await runRpcAction(
        "turn/start",
        {
          thread_id: threadId,
          input: applyAdhdPromptPrefix(slashResolved ? slashResolved.prompt : prompt, adhdPrefs),
          ...(slashResolved?.accessModeOverride
            ? { access_mode: slashResolved.accessModeOverride }
            : {}),
          ...(resolvedModel ? { model: resolvedModel } : {}),
          ...(resolvedReasoning ? { reasoning_effort: resolvedReasoning } : {}),
          ...(appSettings.swarm_default_team_mode && targetThread?.summary.turn_count === 0 && targetThread.team_mode === undefined
            ? { team_mode: true }
            : {}),
          ...(availableModels.length > 0 ? { available_models: availableModels.slice(0, 32) } : {}),
          ...(customCompact != null
            ? {
                compact_at_tokens: clampCompactTokens(
                  resolvedModel,
                  customCompact,
                  savedContextWindow(resolvedModel),
                ),
              }
            : {}),
        },
        slashResolved?.toastMessage,
      );
    },
    [
      accessMode,
      adhdPrefs,
      availableModels,
      compactAtTokensByThread,
      modelReasoningPrefs,
      runRpcAction,
      selectedModel,
      showToast,
      snapshot.threads,
    ],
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
        const projRes = await runRpcActionOrThrow(
          "project/create",
          { name, workspace_root: trimmed },
          `Opened project ${name}`,
        );
        const projectId = (projRes?.result as { project?: { id?: string } } | undefined)?.project
          ?.id;
        if (!projectId) throw new Error("Project creation failed");
        setSelectedProjectId(projectId);
        const sessRes = await runRpcActionOrThrow("session/create", {
          project_id: projectId,
          title: `${name} Session`,
        });
        const sessionId = (sessRes?.result as { session?: { id?: string } } | undefined)?.session
          ?.id;
        if (!sessionId) throw new Error("Session creation failed");
        setSelectedSessionId(sessionId);
        const thRes = await runRpcActionOrThrow("thread/create", {
          title: selection.title,
          workspace_dir: trimmed,
          model: selectedModel,
          session_id: sessionId,
        });
        void sendRpc("hierarchy/snapshot", {}).catch(() => {});
        const threadId = (thRes?.result as { thread?: { thread_id?: string } } | undefined)?.thread
          ?.thread_id;
        if (!threadId) throw new Error("Thread creation failed");
        setSelectedThreadId(threadId);
        navigateView("chat");
        return;
      }

      const res = await runRpcActionOrThrow("thread/create", {
        title: selection.title,
        workspace_dir: snapshot.workspace ?? undefined,
        model: selectedModel,
      });
      const createdId = (res?.result as { thread?: { thread_id?: string } } | undefined)?.thread
        ?.thread_id;
      if (!createdId) throw new Error("Thread creation failed");
      setSelectedThreadId(createdId);
      navigateView("chat");
    },
    [handleNewThreadInProject, navigateView, runRpcActionOrThrow, selectedModel, snapshot.workspace],
  );

  const handleSendMessage = useCallback(
    async (prompt: string, mode: ComposerMode) => {
      const slashResolved = resolveLocalSlashPrompt(prompt);
      if (slashResolved?.error) {
        showToast(slashResolved.error, true);
        return;
      }
      const effectiveModel = (
        pendingModel ||
        activeThread?.active_model ||
        activeThread?.summary.active_model ||
        selectedModel ||
        availableModels[0] ||
        ""
      ).trim();
      if (mode === "plan" || mode === "auto") {
        if (activeSession) {
          await runRpcAction(
            "control/plan",
            { session_id: activeSession.session.id, prompt },
            mode === "plan" ? "Task DAG planned" : undefined,
          );
          if (mode === "auto") {
            await runRpcAction(
              "control/run",
              { session_id: activeSession.session.id },
              "Execution started",
            );
          }
          void sendRpc("hierarchy/snapshot", {}).catch(() => {});
        }
      }

      let threadId: string | undefined = activeThread?.summary.thread_id;
      if (!threadId) {
        const autoTitle = prompt.split("\n")[0].slice(0, 44);
        const created = await runRpcAction("thread/create", {
          title: autoTitle,
          workspace_dir: activeWorkspacePath ?? undefined,
          model: effectiveModel,
          ...(activeSession?.session.id ? { session_id: activeSession.session.id } : {}),
        });
        void sendRpc("hierarchy/snapshot", {}).catch(() => {});
        threadId = (created?.result as { thread?: { thread_id?: string } } | undefined)?.thread
          ?.thread_id;
        if (!threadId) return;
        setSelectedThreadId(threadId);
      }

      const customCompact =
        compactAtTokensByThread[threadId] ?? compactAtTokensByThread.__default__ ?? null;
      const finalInput = slashResolved
        ? slashResolved.prompt
        : mode === "plan"
          ? `[PLAN MODE — READ-ONLY]\nAnalyze the request below and produce a clear, numbered step-by-step implementation plan listing exact files to inspect or change, key risks, and verification steps. Do not modify files or run destructive commands yet.\n\nRequest:\n${prompt}`
          : prompt;
      await runRpcAction(
        "turn/start",
        {
          thread_id: threadId,
          input: finalInput,
          model: effectiveModel,
          ...(slashResolved?.accessModeOverride
            ? { access_mode: slashResolved.accessModeOverride }
            : mode === "plan"
              ? { access_mode: "read_only" }
              : {}),
          ...(customCompact != null
            ? {
                compact_at_tokens: clampCompactTokens(
                  effectiveModel,
                  customCompact,
                  savedContextWindow(effectiveModel),
                ),
              }
            : {}),
        },
        slashResolved?.toastMessage,
      );
    },
    [
      accessMode,
      activeSession,
      activeThread?.active_model,
      activeThread?.summary.thread_id,
      activeWorkspacePath,
      availableModels,
      compactAtTokensByThread,
      pendingModel,
      runRpcAction,
      selectedModel,
      showToast,
    ],
  );

  const handleImportExternalChat = useCallback(
    async (params: {
      title: string;
      workspaceDir: string | null;
      source: string;
      messages: ExternalChatMessage[];
    }) => {
      const norm = (p?: string | null) =>
        (p ?? "").trim().replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
      let targetProjectId: string | null = null;
      let targetSessionId: string | null = null;
      const cleanDir = params.workspaceDir?.trim() || null;

      if (cleanDir) {
        const wanted = norm(cleanDir);
        const existing = uniqueProjects.find((pv) => norm(pv.project.workspace_root) === wanted);
        if (existing) {
          targetProjectId = existing.project.id;
          targetSessionId = existing.sessions[0]?.session.id ?? null;
        } else {
          const projName = folderBasename(cleanDir) || "Imported Project";
          const projRes = await runRpcActionOrThrow("project/create", {
            name: projName,
            workspace_root: cleanDir,
          });
          targetProjectId =
            (projRes?.result as { project?: { id?: string } } | undefined)?.project?.id ?? null;
        }
        if (targetProjectId && !targetSessionId) {
          const sessRes = await runRpcActionOrThrow("session/create", {
            project_id: targetProjectId,
            title: "Imported",
          });
          targetSessionId =
            (sessRes?.result as { session?: { id?: string } } | undefined)?.session?.id ?? null;
        }
      }

      const effectiveModel = (selectedModel || availableModels[0] || "").trim() || undefined;
      const created = await runRpcActionOrThrow("thread/create", {
        title: params.title || `Imported (${params.source})`,
        workspace_dir: cleanDir ?? snapshot.workspace ?? undefined,
        ...(effectiveModel ? { model: effectiveModel } : {}),
        ...(targetSessionId ? { session_id: targetSessionId } : {}),
      });
      const threadId = (created?.result as { thread?: { thread_id?: string } } | undefined)?.thread
        ?.thread_id;
      if (!threadId) throw new Error("Failed to create thread for imported chat");

      await runRpcActionOrThrow("thread/import_messages", {
        thread_id: threadId,
        messages: params.messages,
      });
      void sendRpc("hierarchy/snapshot", {}).catch(() => {});
      if (targetProjectId) setSelectedProjectId(targetProjectId);
      if (targetSessionId) setSelectedSessionId(targetSessionId);
      setSelectedThreadId(threadId);
      showToast(`Imported "${params.title}" (${params.messages.length} messages)`);
    },
    [availableModels, runRpcActionOrThrow, selectedModel, showToast, snapshot.workspace, uniqueProjects],
  );

  const handleCancelTurn = useCallback(
    async (threadId: string, turnId: string) => {
      await runRpcAction("turn/cancel", { thread_id: threadId, turn_id: turnId }, "Turn stopped");
    },
    [runRpcAction],
  );

  const handleStartGoal = useCallback(
    async (goal: string) => {
      const trimmed = goal.trim();
      if (!trimmed) return;
      const effectiveModel = (
        pendingModel ||
        activeThread?.active_model ||
        activeThread?.summary.active_model ||
        selectedModel ||
        availableModels[0] ||
        ""
      ).trim();

      let threadId: string | undefined = activeThread?.summary.thread_id;
      if (!threadId) {
        const autoTitle = `Goal: ${trimmed.split("\n")[0].slice(0, 38)}`;
        const created = await runRpcAction("thread/create", {
          title: autoTitle,
          workspace_dir: activeWorkspacePath ?? undefined,
          ...(effectiveModel ? { model: effectiveModel } : {}),
          ...(activeSession?.session.id ? { session_id: activeSession.session.id } : {}),
        });
        void sendRpc("hierarchy/snapshot", {}).catch(() => {});
        threadId = (created?.result as { thread?: { thread_id?: string } } | undefined)?.thread
          ?.thread_id;
        if (!threadId) return;
        setSelectedThreadId(threadId);
      }

      const customCompact =
        compactAtTokensByThread[threadId] ?? compactAtTokensByThread.__default__ ?? null;
      await runRpcAction(
        "goal/start",
        {
          thread_id: threadId,
          goal: trimmed,
          ...(activeWorkspacePath ? { workspace_dir: activeWorkspacePath } : {}),
          ...(effectiveModel ? { model: effectiveModel } : {}),
          ...(customCompact != null
            ? {
                compact_at_tokens: clampCompactTokens(
                  effectiveModel,
                  customCompact,
                  savedContextWindow(effectiveModel),
                ),
              }
            : {}),
        },
        "Autonomous goal loop started",
      );
    },
    [
      accessMode,
      activeSession?.session.id,
      activeThread?.active_model,
      activeThread?.summary.thread_id,
      activeWorkspacePath,
      availableModels,
      compactAtTokensByThread,
      pendingModel,
      runRpcAction,
      selectedModel,
    ],
  );

  const handleSetTeamMode = useCallback(
    async (threadId: string, enabled: boolean) => {
      await runRpcAction(
        "thread/set_team_mode",
        { thread_id: threadId, enabled },
        enabled ? "Team Mode enabled" : "Team Mode disabled",
      );
    },
    [runRpcAction],
  );

  useEffect(() => {
    if (!snapshot.harness_connected) return;
    void sendRpc("swarm/set_config", {
      max_concurrency: appSettings.swarm_max_concurrency,
      max_steps_per_agent: appSettings.swarm_max_steps_per_agent,
      max_total_tokens: appSettings.swarm_max_total_tokens,
      timeout_ms: appSettings.swarm_timeout_seconds * 1000,
      auto_submodels: appSettings.swarm_auto_submodels,
    }).catch(() => {});
  }, [
    snapshot.harness_connected,
    appSettings.swarm_max_concurrency,
    appSettings.swarm_max_steps_per_agent,
    appSettings.swarm_max_total_tokens,
    appSettings.swarm_timeout_seconds,
    appSettings.swarm_auto_submodels,
  ]);

  const handleStopGoal = useCallback(
    async (threadId: string) => {
      const targetThread = snapshot.threads.find((t) => t.summary.thread_id === threadId);
      const activeTurnId = targetThread?.active_turn_id ?? null;
      await runRpcAction("goal/stop", { thread_id: threadId }, "Goal loop stopped");
      if (activeTurnId) {
        await runRpcAction("turn/cancel", { thread_id: threadId, turn_id: activeTurnId });
      }
    },
    [runRpcAction, snapshot.threads],
  );

  const handleEnhancePrompt = useCallback(
    async (draft: string, model?: string): Promise<string | null> => {
      const effectiveModel = (
        model ||
        pendingModel ||
        activeThread?.active_model ||
        activeThread?.summary.active_model ||
        selectedModel ||
        availableModels[0] ||
        ""
      ).trim();
      const res = await runRpcAction(
        "prompt/enhance",
        {
          prompt: draft,
          ...(effectiveModel ? { model: effectiveModel } : {}),
        },
        "Prompt enhanced",
      );
      const enhanced = (res?.result as { enhanced_prompt?: string } | undefined)?.enhanced_prompt;
      return enhanced?.trim() || null;
    },
    [activeThread?.active_model, availableModels, pendingModel, runRpcAction, selectedModel],
  );

  const mainBtwKey = activeThread?.summary.thread_id ?? "__default__";
  const activeBtwThreadId = btwThreadByMain[mainBtwKey] ?? null;
  const activeBtwThread = useMemo(
    () =>
      activeBtwThreadId
        ? (snapshot.threads.find((t) => t.summary.thread_id === activeBtwThreadId) ?? null)
        : null,
    [activeBtwThreadId, snapshot.threads],
  );

  const btwEffectiveModel = useMemo(
    () =>
      (
        pendingModel ||
        activeThread?.active_model ||
        activeThread?.summary.active_model ||
        selectedModel ||
        availableModels[0] ||
        ""
      ).trim(),
    [
      activeThread?.active_model,
      activeThread?.summary.active_model,
      availableModels,
      pendingModel,
      selectedModel,
    ],
  );

  const handleSendBtwPrompt = useCallback(
    async (prompt: string) => {
      const effectiveModel = btwEffectiveModel;
      let btwTid = btwThreadByMain[mainBtwKey];
      if (!btwTid || !snapshot.threads.some((t) => t.summary.thread_id === btwTid)) {
        const mainTitle = activeThread?.summary.title || "Main Chat";
        const created = await runRpcAction("thread/create", {
          title: `[btw] ${mainTitle}`,
          workspace_dir: activeWorkspacePath ?? undefined,
          ...(effectiveModel ? { model: effectiveModel } : {}),
          ...(activeSession?.session.id ? { session_id: activeSession.session.id } : {}),
        });
        btwTid =
          (created?.result as { thread?: { thread_id?: string } } | undefined)?.thread?.thread_id ??
          "";
        if (!btwTid) return;
        setBtwThreadByMain((prev) => ({ ...prev, [mainBtwKey]: btwTid }));
      }
      const contextPrefix = buildMainChatContextSnapshot(activeThread);
      const wrappedInput = applyAdhdPromptPrefix(`${contextPrefix}\n\n${prompt}`, adhdPrefs);
      sparkyAwaitingSpeechRef.current = true;
      await runRpcAction("turn/start", {
        thread_id: btwTid,
        input: wrappedInput,
        access_mode: "read_only",
        ...(effectiveModel ? { model: effectiveModel } : {}),
      });
    },
    [
      activeSession?.session.id,
      activeThread,
      activeWorkspacePath,
      btwEffectiveModel,
      btwThreadByMain,
      mainBtwKey,
      runRpcAction,
      snapshot.threads,
    ],
  );

  const handleOpenBtw = useCallback(
    async (initialPrompt?: string) => {
      setInspectorOpen(false);
      setSparkyDrawerOpen(false);
      setBtwOpen(true);
      if (initialPrompt && initialPrompt.trim()) {
        await handleSendBtwPrompt(initialPrompt.trim());
      }
    },
    [handleSendBtwPrompt],
  );

  const handleSendBtwToMain = useCallback(
    async (message: string) => {
      if (!activeThread) {
        showToast("No active main thread to send to", true);
        return;
      }
      await handleSendPrompt(activeThread.summary.thread_id, message);
      showToast("Sent note to main chat");
    },
    [activeThread, handleSendPrompt, showToast],
  );

  const sparkySelectableModels = useMemo(() => {
    const freebuffOnly = new Set<string>();
    const nonFreebuff = new Set<string>();
    for (const connector of snapshot.connectors) {
      if (!connector.connected) continue;
      const isFreebuff =
        connector.provider.kind === "custom" &&
        connector.provider.name.toLowerCase().includes("freebuff");
      const models = [connector.model, ...(connector.available_models ?? [])]
        .map((m) => m?.trim())
        .filter((m): m is string => Boolean(m));
      for (const m of models) {
        if (isFreebuff) {
          freebuffOnly.add(m.toLowerCase());
        } else {
          nonFreebuff.add(m.toLowerCase());
        }
      }
    }
    return effectiveAvailableModels.filter((m) => {
      const lower = m.trim().toLowerCase();
      if (!lower || /freebuff|fbc\//i.test(lower)) return false;
      if (freebuffOnly.has(lower) && !nonFreebuff.has(lower)) return false;
      return true;
    });
  }, [effectiveAvailableModels, snapshot.connectors]);

  const archivedThreadIds = useMemo(() => {
    const set = new Set<string>();
    for (const [tid, meta] of Object.entries(entityMetaStore.threads)) {
      if (meta?.archived) set.add(tid);
    }
    const archivedWorkspaces = new Set<string>();
    for (const projView of snapshot.hierarchy.projects) {
      const pid = projView.project.id;
      if (entityMetaStore.projects[pid]?.archived) {
        if (projView.project.workspace_root) {
          archivedWorkspaces.add(projView.project.workspace_root.trim().toLowerCase());
        }
        for (const sess of projView.sessions) {
          for (const th of sess.threads) {
            set.add(th.id);
          }
        }
      }
    }
    if (archivedWorkspaces.size > 0) {
      for (const th of snapshot.threads) {
        const ws = th.summary.workspace_dir?.trim().toLowerCase();
        if (ws && archivedWorkspaces.has(ws)) {
          set.add(th.summary.thread_id);
        }
      }
    }
    return set;
  }, [entityMetaStore, snapshot.hierarchy.projects, snapshot.threads]);

  const sparkyRecentlyFinishedSet = useMemo(
    () => new Set(sparkyRecentlyFinishedIds),
    [sparkyRecentlyFinishedIds],
  );
  const [dismissedSparkyErrors, setDismissedSparkyErrors] = useState<Record<string, string>>(
    () => {
      try {
        const raw = window.localStorage.getItem("darkhorse.sparky.dismissedErrors.v1");
        if (!raw) return {};
        const parsed = JSON.parse(raw);
        return parsed && typeof parsed === "object" ? (parsed as Record<string, string>) : {};
      } catch {
        return {};
      }
    },
  );
  const sparkyRadar = useMemo(
    () =>
      computeSparkyRadar(
        snapshot,
        sparkyRecentlyFinishedSet,
        archivedThreadIds,
        dismissedSparkyErrors,
      ),
    [archivedThreadIds, dismissedSparkyErrors, snapshot, sparkyRecentlyFinishedSet],
  );
  const handleDismissSparkyError = useCallback((threadId: string, updatedAt: string) => {
    setDismissedSparkyErrors((prev) => {
      const next = { ...prev, [threadId]: updatedAt };
      try {
        window.localStorage.setItem("darkhorse.sparky.dismissedErrors.v1", JSON.stringify(next));
      } catch {
        return next;
      }
      return next;
    });
  }, []);
  const handleDismissAllSparkyErrors = useCallback(() => {
    setDismissedSparkyErrors((prev) => {
      const next = { ...prev };
      for (const entry of sparkyRadarRef.current.entries) {
        if (entry.state === "error") {
          next[entry.threadId] = entry.updatedAt;
        }
      }
      try {
        window.localStorage.setItem("darkhorse.sparky.dismissedErrors.v1", JSON.stringify(next));
      } catch {
        return next;
      }
      return next;
    });
  }, []);
  const sparkyThread = useMemo(() => {
    if (sparkyThreadId) {
      const found = snapshot.threads.find((t) => t.summary.thread_id === sparkyThreadId);
      if (found) return found;
    }
    return (
      snapshot.threads.find((t) =>
        (t.summary.title ?? "").trimStart().toLowerCase().startsWith(SPARKY_THREAD_PREFIX),
      ) ?? null
    );
  }, [sparkyThreadId, snapshot.threads]);

  const [recentFinishedBriefings, setRecentFinishedBriefings] = useState<FinishedThreadBriefing[]>([]);

  const handleDismissFinishedBriefing = useCallback((threadId: string) => {
    setRecentFinishedBriefings((prev) => prev.filter((b) => b.threadId !== threadId));
  }, []);

  useEffect(() => {
    const currentRunning = new Set<string>();
    for (const th of snapshot.threads) {
      if (isInternalHelperThread(th.summary.title)) continue;
      if (archivedThreadIds.has(th.summary.thread_id)) continue;
      if (th.active_turn_id) currentRunning.add(th.summary.thread_id);
    }

    const newlyFinished: string[] = [];
    for (const prevId of prevRunningThreadsRef.current) {
      if (!currentRunning.has(prevId) && !archivedThreadIds.has(prevId)) {
        newlyFinished.push(prevId);
      }
    }
    prevRunningThreadsRef.current = currentRunning;

    if (newlyFinished.length > 0) {
      const finishedBg = newlyFinished.filter((id) => id !== selectedThreadId);
      if (finishedBg.length > 0) {
        setSparkyRecentlyFinishedIds((prev) => Array.from(new Set([...prev, ...finishedBg])));
        const newBriefings: FinishedThreadBriefing[] = [];
        for (const id of finishedBg) {
          const th = snapshot.threads.find((t) => t.summary.thread_id === id);
          if (th) {
            newBriefings.push(buildFinishedThreadBriefing(th));
          }
        }
        if (newBriefings.length > 0) {
          setRecentFinishedBriefings((prev) => {
            const ids = new Set(newBriefings.map((b) => b.threadId));
            return [...newBriefings, ...prev.filter((b) => !ids.has(b.threadId))].slice(0, 6);
          });
          const first = newBriefings[0];
          const nextHint = first.nextSteps[0] ? ` Next: ${first.nextSteps[0]}` : "";
          setSparkySpeechBubble({
            id: `done-${first.threadId}-${Date.now()}`,
            text: `"${first.title}" finished — ${first.summary}${nextHint}`,
            threadId: first.threadId,
          });
          const prefs = voicePrefsRef.current;
          if (!prefs.muted && prefs.speak_proactive_alerts) {
            void voicePlayerRef.current?.speak(
              `${first.title} finished. ${first.summary}${nextHint}`,
              prefs,
            );
          }
        }
      }
    }

    const currentApprovalIds = new Set(snapshot.pending_approvals.map((a) => a.request.id));
    for (const ap of snapshot.pending_approvals) {
      if (archivedThreadIds.has(ap.thread_id)) continue;
      if (!prevApprovalIdsRef.current.has(ap.request.id)) {
        const th = snapshot.threads.find((t) => t.summary.thread_id === ap.thread_id);
        const label = th ? deriveThreadTitle(th) : "A chat";
        setSparkySpeechBubble({
          id: `ap-${ap.request.id}`,
          text: `"${label}" needs approval: ${ap.request.summary}`,
          threadId: ap.thread_id,
        });
        break;
      }
    }
    prevApprovalIdsRef.current = currentApprovalIds;
  }, [archivedThreadIds, selectedThreadId, snapshot.pending_approvals, snapshot.threads]);

  useEffect(() => {
    if (!sparkySpeechBubble) return;
    const timer = window.setTimeout(() => setSparkySpeechBubble(null), 9000);
    return () => window.clearTimeout(timer);
  }, [sparkySpeechBubble]);

  const handleToggleSparkyFloating = useCallback(() => {
    setSparkyFloatingVisible((prev) => {
      const next = !prev;
      try {
        window.localStorage.setItem("darkhorse.sparky.visible.v1", String(next));
      } catch {
        void 0;
      }
      return next;
    });
  }, []);

  const handleResetSparkyPosition = useCallback(() => {
    setSparkyFloatingVisible(true);
    try {
      window.localStorage.setItem("darkhorse.sparky.visible.v1", "true");
    } catch {
      void 0;
    }
    setSparkyResetSignal((prev) => prev + 1);
  }, []);

  const handleOpenSparkyDrawer = useCallback(() => {
    setInspectorOpen(false);
    setBtwOpen(false);
    setSparkyDrawerOpen((prev) => !prev);
    setSparkyRecentlyFinishedIds([]);
    setSparkySpeechBubble(null);
  }, []);

  const handleOpenSparkyControlCenter = useCallback(() => {
    setInspectorOpen(false);
    setBtwOpen(false);
    setSparkyDrawerOpen(false);
    setSparkyRecentlyFinishedIds([]);
    setSparkySpeechBubble(null);
    navigateView("sparky");
  }, [navigateView]);

  const handleJumpFromSparky = useCallback(
    (threadId: string) => {
      setSelectedThreadId(threadId);
      navigateView("chat");
      setSparkyRecentlyFinishedIds((prev) => prev.filter((id) => id !== threadId));
    },
    [navigateView],
  );

  const resolvedSparkyModel = useMemo(() => {
    if (sparkyModelPref && sparkySelectableModels.includes(sparkyModelPref)) {
      return sparkyModelPref;
    }
    const fastDefault = sparkySelectableModels.find((m) =>
      /haiku|flash|mini|sonnet|deepseek-chat/i.test(m),
    );
    return (fastDefault || sparkySelectableModels[0] || "").trim();
  }, [sparkyModelPref, sparkySelectableModels]);
  const resolvedSparkyModelRef = useRef(resolvedSparkyModel);
  resolvedSparkyModelRef.current = resolvedSparkyModel;
  const selectedModelRef = useRef(selectedModel);
  selectedModelRef.current = selectedModel;
  const modelReasoningPrefsRef = useRef(modelReasoningPrefs);
  modelReasoningPrefsRef.current = modelReasoningPrefs;

  const [sparkyBrainSetup, setSparkyBrainSetup] = useState<{
    open: boolean;
    path: SparkyBrainSetupPath;
  }>({ open: false, path: "choose" });

  const handleSetSparkyBrainSetup = useCallback(
    (open: boolean, path: SparkyBrainSetupPath = "choose") => {
      setSparkyBrainSetup({ open, path });
    },
    [],
  );

  const handleSpeakSparkyGuidance = useCallback((text: string) => {
    const prefs = voicePrefsRef.current;
    if (prefs.muted) return;
    void voicePlayerRef.current?.speak(text, prefs)?.catch(() => {});
  }, []);

  const handleChangeSparkyModel = useCallback(
    (model: string, speakConfirmation = false) => {
      const trimmed = model.trim();
      if (!trimmed) return;
      setSparkyModelPref(trimmed);
      try {
        window.localStorage.setItem("darkhorse.sparky.model.v1", trimmed);
      } catch {
        void 0;
      }
      const tid = sparkyThread?.summary.thread_id ?? sparkyThreadId;
      if (tid && snapshot.threads.some((t) => t.summary.thread_id === tid)) {
        void runRpcAction("thread/set_model", { thread_id: tid, model: trimmed });
      }
      if (speakConfirmation) {
        const label = formatFriendlyModelName(trimmed);
        showToast(`Sparky switched to ${label}`);
        handleSpeakSparkyGuidance(SPARKY_SETUP_SCRIPTS.switched(label));
      }
    },
    [
      handleSpeakSparkyGuidance,
      runRpcAction,
      showToast,
      snapshot.threads,
      sparkyThread?.summary.thread_id,
      sparkyThreadId,
    ],
  );

  const handleConnectAndSwitchSparky = useCallback(
    async (input: SparkyConnectPresetInput) => {
      await runRpcActionOrThrow("connector/configure", {
        provider: { kind: "custom", name: input.providerName },
        auth_mode: "api_key",
        api_key: input.apiKey,
        base_url: input.baseUrl,
      });
      handleChangeSparkyModel(input.targetModel, false);
      setSparkyBrainSetup({ open: false, path: "choose" });
      const modelLabel = formatFriendlyModelName(input.targetModel);
      showToast(`${input.providerLabel} connected — Sparky switched to ${modelLabel}`);
      handleSpeakSparkyGuidance(
        SPARKY_SETUP_SCRIPTS.connectedAndSwitched(input.providerLabel, modelLabel),
      );
    },
    [handleChangeSparkyModel, handleSpeakSparkyGuidance, runRpcActionOrThrow, showToast],
  );

  const handleNewSparkyChat = useCallback(async () => {
    const effectiveModel = resolvedSparkyModel;
    const created = await runRpcAction("thread/create", {
      title: `${SPARKY_THREAD_PREFIX} Companion Monitor`,
      workspace_dir: activeWorkspacePath ?? undefined,
      ...(effectiveModel ? { model: effectiveModel } : {}),
      ...(activeSession?.session.id ? { session_id: activeSession.session.id } : {}),
    });
    const tid =
      (created?.result as { thread?: { thread_id?: string } } | undefined)?.thread?.thread_id ??
      "";
    if (tid) {
      lastSpokenSparkyItemIdRef.current = null;
      sparkyAwaitingSpeechRef.current = false;
      setLiveTranscripts([]);
      setLiveToolProgress([]);
      void sparkyHistoryClear().catch(() => {});
      setSparkyThreadId(tid);
      showToast("Started a fresh Sparky conversation");
    }
  }, [activeSession?.session.id, activeWorkspacePath, resolvedSparkyModel, runRpcAction, showToast]);

  const handleSendSparkyPrompt = useCallback(
    async (prompt: string) => {
      const learning = analyzeSparkySelfLearning(prompt, voicePrefsRef.current, availableVoicesRef.current);
      if (learning.voicePatch) {
        const merged = { ...voicePrefsRef.current, ...learning.voicePatch };
        setVoicePrefs(merged);
        if (merged.muted || merged.response_mode === "chat") {
          voicePlayerRef.current?.stop();
        }
        void sparkyVoiceSetPrefs(merged)
          .then((saved) => setVoicePrefs(saved))
          .catch(() => {});
        if (learning.voiceChangeSummary) {
          showToast(`Sparky adjusted: ${learning.voiceChangeSummary}`);
        }
      }
      if (learning.learnedEntry) {
        const target = sparkyPersonaFilesRef.current.find(
          (f) => f.id === learning.learnedEntry?.targetFileId,
        );
        if (target) {
          const updatedMd = appendLearnedBullet(target.content, learning.learnedEntry.bullet);
          if (updatedMd) {
            void sparkyPersonaSave(target.id, updatedMd)
              .then((saved) => {
                setSparkyPersonaFiles((prev) =>
                  prev.map((f) => (f.id === saved.id ? saved : f)),
                );
                showToast(`Sparky learned -> ${saved.filename}`);
              })
              .catch(() => {});
          }
        }
      }

      const brainCmd = detectSparkyBrainCommand(prompt, sparkySelectableModels);
      if (brainCmd) {
        if (brainCmd.kind === "switch_model") {
          handleChangeSparkyModel(brainCmd.model, true);
          return;
        }
        setSparkyBrainSetup({ open: true, path: brainCmd.preferredPath });
        if (brainCmd.preferredPath === "google_ai_studio") {
          handleSpeakSparkyGuidance(SPARKY_SETUP_SCRIPTS.googleReady);
        } else if (brainCmd.preferredPath === "own_model") {
          handleSpeakSparkyGuidance(SPARKY_SETUP_SCRIPTS.ownModel);
        } else {
          handleSpeakSparkyGuidance(SPARKY_SETUP_SCRIPTS.intro);
        }
        return;
      }
      if (liveClientRef.current?.isActive()) {
        const cleanTyped = prompt.trim();
        const typedId = `user-typed-${Date.now()}-done`;
        setLiveTranscripts((prev) =>
          [
            ...prev,
            { id: typedId, role: "user" as const, text: cleanTyped },
          ].slice(-120),
        );
        void sparkyHistoryAppend({
          id: typedId,
          timestamp: new Date().toISOString(),
          role: "user",
          source: "text",
          text: cleanTyped,
        }).catch(() => {});
        await liveClientRef.current.sendText(cleanTyped);
        return;
      }
      void sparkyHistoryAppend({
        id: `user-ask-${Date.now()}-done`,
        timestamp: new Date().toISOString(),
        role: "user",
        source: "text",
        text: prompt.trim(),
      }).catch(() => {});
      const effectiveModel = resolvedSparkyModel;
      let tid = sparkyThread?.summary.thread_id ?? sparkyThreadId ?? "";
      if (!tid || !snapshot.threads.some((t) => t.summary.thread_id === tid)) {
        const created = await runRpcAction("thread/create", {
          title: `${SPARKY_THREAD_PREFIX} Companion Monitor`,
          workspace_dir: activeWorkspacePath ?? undefined,
          ...(effectiveModel ? { model: effectiveModel } : {}),
          ...(activeSession?.session.id ? { session_id: activeSession.session.id } : {}),
        });
        tid =
          (created?.result as { thread?: { thread_id?: string } } | undefined)?.thread?.thread_id ??
          "";
        if (!tid) {
          showToast("Sparky couldn't start a session — check your model/connector in Settings.", true);
          return;
        }
        setSparkyThreadId(tid);
      }
      const personaBlock = await sparkyPersonaContext().catch(() => "");
      const projectsBlock = formatProjectsForSparkyContext(sparkyProjectsRef.current);
      const combinedMeta = [personaBlock.trim(), projectsBlock.trim()].filter(Boolean).join("\n\n");
      const baseContext = shouldAttachAllChatsContext(prompt)
        ? buildAllChatsContextSnapshot(snapshot, sparkyRadar, selectedThreadId)
        : buildSimpleSparkyContext(voicePrefsRef.current.response_mode);
      const contextPrefix = combinedMeta
        ? `[SPARKY_SIMPLE_CHAT]\n${combinedMeta}\n[/SPARKY_SIMPLE_CHAT]\n\n${baseContext}`
        : baseContext;
      const wrappedInput = applyAdhdPromptPrefix(`${contextPrefix}\n\n${prompt}`, adhdPrefs);
      if (voicePrefsRef.current.response_mode === "talk" && !voicePrefsRef.current.muted) {
        sparkyAwaitingSpeechRef.current = true;
        sparkyStreamingItemIdRef.current = null;
        voicePlayerRef.current?.startStreamingTurn();
      } else {
        sparkyAwaitingSpeechRef.current = false;
      }
      await runRpcAction("turn/start", {
        thread_id: tid,
        input: wrappedInput,
        access_mode: "read_only",
        ...(effectiveModel ? { model: effectiveModel } : {}),
      });
    },
    [
      activeSession?.session.id,
      activeWorkspacePath,
      adhdPrefs,
      handleChangeSparkyModel,
      handleSpeakSparkyGuidance,
      resolvedSparkyModel,
      runRpcAction,
      selectedThreadId,
      showToast,
      snapshot,
      sparkyRadar,
      sparkySelectableModels,
      sparkyThread?.summary.thread_id,
      sparkyThreadId,
    ],
  );

  const [voicePrefs, setVoicePrefs] = useState<SparkyVoicePreferences>(DEFAULT_SPARKY_VOICE_PREFS);
  const [availableVoices, setAvailableVoices] = useState<VoiceDescriptor[]>(FALLBACK_NEURAL_VOICES);
  const [voiceSpeaking, setVoiceSpeaking] = useState(false);
  const [voiceListening, setVoiceListening] = useState(false);
  const [voiceInterimText, setVoiceInterimText] = useState("");
  const [voiceLevel, setVoiceLevel] = useState(0);
  const [voiceStatus, setVoiceStatus] = useState<SparkyVoiceStatus | null>(null);
  const [voicePackInstalling, setVoicePackInstalling] = useState(false);
  const [voicePackProgress, setVoicePackProgress] = useState<LocalVoicePackProgress | null>(null);
  const [antigravitySessions, setAntigravitySessions] = useState<AntigravitySessionSummary[]>([]);
  const [sparkyInboxMessages, setSparkyInboxMessages] = useState<SparkyInboxEntry[]>([]);
  const [sparkyPersonaFiles, setSparkyPersonaFiles] = useState<SparkyPersonaFile[]>([]);
  const [sparkyProjects, setSparkyProjects] = useState<SparkyProjectLocation[]>(() =>
    loadSparkyProjects(),
  );
  const sparkyProjectsRef = useRef<SparkyProjectLocation[]>(sparkyProjects);
  sparkyProjectsRef.current = sparkyProjects;
  const activeThreadIdRef = useRef<string | null>(selectedThreadId);
  activeThreadIdRef.current = selectedThreadId;

  const handleAddSparkyProjectLocation = useCallback(() => {
    void pickFolder()
      .then((folder) => {
        if (!folder) return;
        const trimmed = folder.trim();
        if (!trimmed) return;
        setSparkyProjects((prev) => {
          if (prev.some((p) => p.path.toLowerCase() === trimmed.toLowerCase())) {
            showToast("That project folder is already linked.");
            return prev;
          }
          const addedName = deriveProjectNameFromPath(trimmed);
          const next = [
            ...prev,
            {
              id: `proj-${Date.now()}`,
              name: addedName,
              path: trimmed,
            },
          ];
          saveSparkyProjects(next);
          showToast(`Linked project folder: ${addedName}`);
          void sparkyProjectsScan([{ name: addedName, path: trimmed }]).catch(() => {});
          return next;
        });
      })
      .catch((err) => {
        showToast(err instanceof Error ? err.message : String(err), true);
      });
  }, [showToast]);

  const handleRemoveSparkyProjectLocation = useCallback((id: string) => {
    setSparkyProjects((prev) => {
      const next = prev.filter((p) => p.id !== id);
      saveSparkyProjects(next);
      return next;
    });
  }, []);

  const voicePrefsRef = useRef<SparkyVoicePreferences>(voicePrefs);
  voicePrefsRef.current = voicePrefs;
  const availableVoicesRef = useRef<VoiceDescriptor[]>(availableVoices);
  availableVoicesRef.current = availableVoices;
  const sparkyPersonaFilesRef = useRef<SparkyPersonaFile[]>(sparkyPersonaFiles);
  sparkyPersonaFilesRef.current = sparkyPersonaFiles;
  const sparkyAwaitingSpeechRef = useRef<boolean>(false);
  const speechSessionRef = useRef<SpeechSessionHandle | null>(null);
  const lastSpokenSparkyItemIdRef = useRef<string | null>(null);
  const mobileSparkyPendingReplyRef = useRef<boolean>(false);
  const mobileSparkyBaselineItemIdRef = useRef<string | null>(null);
  const latestSparkyAssistantItemIdRef = useRef<string | null>(null);
  const lastRelayedSparkyItemIdRef = useRef<string | null>(null);
  const handleSendSparkyPromptRef = useRef(handleSendSparkyPrompt);
  handleSendSparkyPromptRef.current = handleSendSparkyPrompt;

  useEffect(() => {
    let unlisten: (() => void) | null = null;
    let disposed = false;
    void listenMobileSparkyAsk((prompt) => {
      mobileSparkyBaselineItemIdRef.current = latestSparkyAssistantItemIdRef.current;
      mobileSparkyPendingReplyRef.current = true;
      void handleSendSparkyPromptRef.current(prompt).catch(() => {
        mobileSparkyPendingReplyRef.current = false;
      });
    }).then((fn) => {
      if (disposed) {
        fn();
      } else {
        unlisten = fn;
      }
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);
  const startListeningRef = useRef<() => void>(() => {});

  const voicePlayerRef = useRef<SparkyVoicePlayer | null>(null);
  if (!voicePlayerRef.current) {
    voicePlayerRef.current = new SparkyVoicePlayer({
      synthesize: sparkyVoiceSynthesize,
      onSpeakingChange: setVoiceSpeaking,
      onNaturalFinish: () => {
        if (voicePrefsRef.current.conversation_mode && !voicePrefsRef.current.muted) {
          window.setTimeout(() => startListeningRef.current(), 250);
        }
      },
    });
  }

  const handleStopSparkySpeaking = useCallback(() => {
    voicePlayerRef.current?.stop();
  }, []);

  const handleUpdateVoicePrefs = useCallback(
    (next: SparkyVoicePreferences) => {
      const prev = voicePrefsRef.current;
      const liveVoiceChanged =
        Boolean(next.live_voice_name) && next.live_voice_name !== prev.live_voice_name;
      const switchedToLocalOnly =
        next.voice_engine === "local_only" && prev.voice_engine !== "local_only";

      setVoicePrefs(next);
      if (next.live_voice_name) {
        setLiveCallVoiceLabel(next.live_voice_name);
      }
      if (next.rate_percent !== prev.rate_percent) {
        liveClientRef.current?.setPlaybackRate(1 + next.rate_percent / 100);
      }
      if (next.muted) {
        voicePlayerRef.current?.stop();
      }
      const prefSeq = ++voicePrefsSeqRef.current;
      void sparkyVoiceSetPrefs(next)
        .then((saved) => {
          if (prefSeq === voicePrefsSeqRef.current) {
            setVoicePrefs(saved);
          }
        })
        .catch(() => {});

      if (switchedToLocalOnly && liveClientRef.current?.isActive()) {
        void liveClientRef.current.stop();
        setLiveCallActive(false);
        setLiveCallState("idle");
        showToast("Switched Sparky to 100% Local Offline voice");
        return;
      }

      if (liveVoiceChanged && liveClientRef.current?.isActive()) {
        const projectsBlock = formatProjectsForSparkyContext(sparkyProjectsRef.current);
        const liveInstruction = [
          "You are Sparky, a warm, sharp, genuinely alive engineering partner inside DarkHorse speaking out loud in a real live voice conversation.",
          "Talk like a real human teammate: natural contractions, warm conversational tone, 2 to 4 crisp spoken sentences unless asked to go deeper, real curiosity, and natural follow-ups.",
          "Never fabricate details about repos you haven't inspected. Focus only on what the user brings up right now, active DarkHorse chats, and configured Project Locations.",
          projectsBlock,
        ]
          .filter(Boolean)
          .join("\n\n");
        const knownProjects = sparkyProjectsRef.current.map((p) => ({
          name: p.name,
          path: p.path,
        }));
        setLiveCallState("connecting");
        showToast(`Switching live voice to ${next.live_voice_name}…`);
        void liveClientRef.current
          .start(next.live_voice_name, liveInstruction, knownProjects)
          .catch(() => {
            setLiveCallActive(false);
            setLiveCallState("idle");
          });
      }
    },
    [showToast],
  );

  const handleInstallVoicePack = useCallback(() => {
    if (voicePackInstalling) return;
    setVoicePackInstalling(true);
    setVoicePackProgress({
      stage: "starting",
      message: "Starting 100% local voice pack download...",
      downloaded_bytes: 0,
      total_bytes: 0,
      percent: 2,
    });
    void sparkyVoiceInstallPack()
      .then((status) => {
        setVoiceStatus(status);
        showToast("Local Voice Pack installed — Kokoro-82M & Whisper.cpp ready offline!");
      })
      .catch((err) => {
        showToast(err instanceof Error ? err.message : String(err), true);
      })
      .finally(() => {
        setVoicePackInstalling(false);
      });
  }, [showToast, voicePackInstalling]);

  const handleInstallPiperVoice = useCallback(
    (voiceId: string) => {
      if (voicePackInstalling) return;
      setVoicePackInstalling(true);
      setVoicePackProgress({
        stage: "piper_voice",
        message: "Downloading local Piper neural voice...",
        downloaded_bytes: 0,
        total_bytes: 0,
        percent: 4,
      });
      void sparkyVoiceInstallPiper(voiceId)
        .then((status) => {
          setVoiceStatus(status);
          const next = { ...voicePrefsRef.current, voice_id: voiceId };
          setVoicePrefs(next);
          void sparkyVoiceSetPrefs(next).catch(() => {});
          showToast("Local Piper voice downloaded and activated!");
        })
        .catch((err) => {
          showToast(err instanceof Error ? err.message : String(err), true);
        })
        .finally(() => {
          setVoicePackInstalling(false);
        });
    },
    [showToast, voicePackInstalling],
  );

  const handlePreviewVoice = useCallback((voiceId: string) => {
    const prefs = { ...voicePrefsRef.current, voice_id: voiceId };
    void voicePlayerRef.current?.speak(
      "Systems steady. Sparky is online and ready to work.",
      prefs,
    );
  }, []);

  const handleSpeakSingleMessage = useCallback((text: string) => {
    const prefs = { ...voicePrefsRef.current, muted: false };
    void voicePlayerRef.current?.speak(text, prefs);
  }, []);

  const handleTestSparkyVoice = useCallback(() => {
    const prefs = voicePrefsRef.current;
    void voicePlayerRef.current?.speak(
      "Systems steady. Sparky is online and tracking your sessions.",
      prefs,
    );
  }, []);

  const handleSaveSparkyPersonaFile = useCallback(
    async (id: string, content: string) => {
      try {
        const updated = await sparkyPersonaSave(id, content);
        setSparkyPersonaFiles((prev) =>
          prev.map((f) => (f.id === updated.id ? updated : f)),
        );
        showToast(`Saved ${updated.filename}`);
      } catch (err) {
        showToast(err instanceof Error ? err.message : String(err), true);
      }
    },
    [showToast],
  );

  const handleResetSparkyPersonaFile = useCallback(
    async (id: string) => {
      try {
        const updated = await sparkyPersonaReset(id);
        setSparkyPersonaFiles((prev) =>
          prev.map((f) => (f.id === updated.id ? updated : f)),
        );
        showToast(`Reset ${updated.filename} to default`);
      } catch (err) {
        showToast(err instanceof Error ? err.message : String(err), true);
      }
    },
    [showToast],
  );

  const voicePrefsSeqRef = useRef(0);
  const speechSessionGenRef = useRef(0);

  const handleCancelSparkyListening = useCallback(() => {
    speechSessionGenRef.current += 1;
    if (speechSessionRef.current) {
      speechSessionRef.current.cancel();
      speechSessionRef.current = null;
    }
    setVoiceListening(false);
    setVoiceInterimText("");
    setVoiceLevel(0);
  }, []);

  const handleToggleSparkyListening = useCallback(() => {
    voicePlayerRef.current?.stop();
    if (speechSessionRef.current) {
      speechSessionRef.current.stop();
      speechSessionRef.current = null;
      return;
    }
    if (!isMicCaptureSupported()) {
      showToast("Microphone capture is unavailable in this environment.", true);
      return;
    }
    const gen = ++speechSessionGenRef.current;
    setVoiceListening(true);
    setVoiceLevel(0);
    setVoiceInterimText("Listening... speak now (click Mic to send)");
    const session = startAudioVoiceCapture({
      transcribe: sparkyVoiceTranscribe,
      autoStopOnSilence: true,
      onStatus: (status) => {
        if (gen !== speechSessionGenRef.current) return;
        setVoiceInterimText(status);
      },
      onLevel: (lvl) => {
        if (gen !== speechSessionGenRef.current) return;
        setVoiceLevel(lvl);
      },
      onFinal: (text) => {
        if (gen !== speechSessionGenRef.current) return;
        setVoiceInterimText("");
        setVoiceLevel(0);
        setVoiceListening(false);
        speechSessionRef.current = null;
        if (text.trim()) {
          setSparkyDrawerOpen(true);
          void handleSendSparkyPromptRef.current(text.trim());
        }
      },
      onError: (msg) => {
        if (gen !== speechSessionGenRef.current) return;
        setVoiceListening(false);
        setVoiceInterimText("");
        setVoiceLevel(0);
        speechSessionRef.current = null;
        showToast(msg, true);
      },
      onEnd: () => {
        if (gen !== speechSessionGenRef.current) return;
        setVoiceListening(false);
        setVoiceInterimText("");
        setVoiceLevel(0);
        speechSessionRef.current = null;
      },
    });
    if (!session) {
      if (gen === speechSessionGenRef.current) {
        setVoiceListening(false);
        setVoiceInterimText("");
        setVoiceLevel(0);
      }
      return;
    }
    speechSessionRef.current = session;
  }, [showToast]);

  startListeningRef.current = () => {
    if (!speechSessionRef.current && isMicCaptureSupported()) {
      handleToggleSparkyListening();
    }
  };

  useEffect(() => {
    let active = true;
    void sparkyVoiceGetPrefs()
      .then((prefs) => {
        if (active) setVoicePrefs(prefs);
      })
      .catch(() => {});
    void sparkyVoiceListVoices()
      .then((voices) => {
        if (active && voices.length > 0) setAvailableVoices(voices);
      })
      .catch(() => {});
    void sparkyVoiceStatus()
      .then((status) => {
        if (active) setVoiceStatus(status);
      })
      .catch(() => {});
    void sparkyPersonaList()
      .then((files) => {
        if (active) setSparkyPersonaFiles(files);
      })
      .catch(() => {});
    void sparkyHistoryLoad(120)
      .then((saved) => {
        if (!active || saved.length === 0) return;
        setLiveTranscripts((prev) => {
          if (prev.length > 0) return prev;
          return saved
            .filter((m) => m.role === "user" || m.role === "assistant")
            .map((m) => ({
              id: m.id.endsWith("-done") ? m.id : `${m.id}-done`,
              role: m.role as "user" | "assistant",
              text: m.text,
            }));
        });
      })
      .catch(() => {});
    void sparkyLearningGetPrefs()
      .then((lprefs) => {
        if (!active || !lprefs.auto_scan_projects) return;
        const targets = sparkyProjectsRef.current.map((p) => ({ name: p.name, path: p.path }));
        if (targets.length > 0) {
          void sparkyProjectsScan(targets).catch(() => {});
        }
      })
      .catch(() => {});

    const cleanups: Array<() => void> = [];
    void listenSparkyInbox((entry) => {
      if (!active) return;
      setSparkyInboxMessages((prev) => [entry, ...prev].slice(0, 20));
      const label = entry.title ? `${entry.source} (${entry.title})` : entry.source;
      setSparkySpeechBubble({
        id: entry.id,
        text: `${label}: ${entry.message}`,
        threadId: null,
      });
      const prefs = voicePrefsRef.current;
      if (!prefs.muted && (prefs.speak_proactive_alerts || entry.priority === "urgent")) {
        void voicePlayerRef.current?.speak(entry.message, prefs);
      }
    }).then((unlisten) => {
      if (active) cleanups.push(unlisten);
      else unlisten();
    });

    void listenSparkyVoicePackProgress((progress) => {
      if (active) setVoicePackProgress(progress);
    }).then((unlisten) => {
      if (active) cleanups.push(unlisten);
      else unlisten();
    });

    void listenAntigravitySessions((sessions) => {
      if (!active) return;
      if (!voicePrefsRef.current.monitor_external_agents) {
        setAntigravitySessions([]);
        return;
      }
      setAntigravitySessions(sessions);
    }).then((unlisten) => {
      if (active) cleanups.push(unlisten);
      else unlisten();
    });

    void listenAntigravityAlerts((alert) => {
      if (!active) return;
      const prefs = voicePrefsRef.current;
      if (!prefs.monitor_external_agents) return;
      setSparkySpeechBubble({
        id: `agy-${alert.conversation_id}-${alert.detected_at}`,
        text: alert.message,
        threadId: null,
      });
      if (!prefs.muted && prefs.speak_proactive_alerts) {
        void voicePlayerRef.current?.speak(alert.message, prefs);
      }
    }).then((unlisten) => {
      if (active) cleanups.push(unlisten);
      else unlisten();
    });

    return () => {
      active = false;
      for (const fn of cleanups) fn();
      voicePlayerRef.current?.stop();
      speechSessionRef.current?.cancel();
    };
  }, []);

  useEffect(() => {
    if (!voicePrefs.monitor_external_agents) {
      setAntigravitySessions([]);
      return;
    }
    let active = true;
    void antigravityListSessions()
      .then((sessions) => {
        if (active) setAntigravitySessions(sessions);
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, [voicePrefs.monitor_external_agents]);

  const [liveCallActive, setLiveCallActive] = useState(false);
  const [liveCallState, setLiveCallState] = useState<LiveCallState>("idle");
  const [liveCallEngineLabel, setLiveCallEngineLabel] = useState("Gemini Live");
  const [liveCallVoiceLabel, setLiveCallVoiceLabel] = useState("Fenrir");
  const [liveInputLevel, setLiveInputLevel] = useState(0);
  const [liveOutputLevel, setLiveOutputLevel] = useState(0);
  const [liveMicMuted, setLiveMicMuted] = useState(false);
  const [liveTranscripts, setLiveTranscripts] = useState<
    Array<{ id: string; role: "user" | "assistant"; text: string }>
  >([]);
  const liveTranscriptsRef = useRef(liveTranscripts);
  liveTranscriptsRef.current = liveTranscripts;
  const [liveToolProgress, setLiveToolProgress] = useState<
    Array<{ id: string; name: string; status: "running" | "done" | "error"; summary: string }>
  >([]);
  const liveClientRef = useRef<SparkyLiveClient | null>(null);
  const sparkyStreamingItemIdRef = useRef<string | null>(null);
  const sparkyRadarRef = useRef(sparkyRadar);
  sparkyRadarRef.current = sparkyRadar;
  const recentFinishedRef = useRef(recentFinishedBriefings);
  recentFinishedRef.current = recentFinishedBriefings;
  const effectiveHiddenModels = useMemo(
    () => effectiveAvailableModels.filter((m) => isModelHidden(modelPrefs, m)),
    [effectiveAvailableModels, modelPrefs],
  );

  const effectiveModelsRef = useRef(effectiveAvailableModels);
  effectiveModelsRef.current = effectiveAvailableModels;
  const activeWorkspaceRef = useRef(activeWorkspacePath);
  activeWorkspaceRef.current = activeWorkspacePath;
  const runRpcActionRef = useRef(runRpcAction);
  runRpcActionRef.current = runRpcAction;

  const handleSendPromptRef = useRef(handleSendPrompt);
  handleSendPromptRef.current = handleSendPrompt;
  const activeThreadRef = useRef(activeThread);
  activeThreadRef.current = activeThread;
  const activeProjectRef = useRef(activeProject);
  activeProjectRef.current = activeProject;
  const activeSessionRef = useRef(activeSession);
  activeSessionRef.current = activeSession;
  const activeViewRef = useRef(activeView);
  activeViewRef.current = activeView;
  const uniqueProjectsRef = useRef(uniqueProjects);
  uniqueProjectsRef.current = uniqueProjects;
  const refreshSnapshotRef = useRef(refreshSnapshot);
  refreshSnapshotRef.current = refreshSnapshot;

  const handleToggleLiveMicMute = useCallback(() => {
    setLiveMicMuted((prev) => {
      const next = !prev;
      liveClientRef.current?.setMicMuted(next);
      return next;
    });
  }, []);

  const handleToggleLiveCall = useCallback(async () => {
    if (liveCallActive) {
      await liveClientRef.current?.stop();
      setLiveCallActive(false);
      setLiveCallState("idle");
      setLiveInputLevel(0);
      setLiveOutputLevel(0);
      setLiveMicMuted(false);
      const lastEntry = liveTranscriptsRef.current[liveTranscriptsRef.current.length - 1];
      const flushPromise =
        lastEntry && !lastEntry.id.endsWith("-done") && lastEntry.text.trim()
          ? sparkyHistoryAppend({
              id: lastEntry.id.replace(/-done$/, ""),
              timestamp: new Date().toISOString(),
              role: lastEntry.role,
              source: "voice",
              text: lastEntry.text,
            }).catch(() => {})
          : Promise.resolve();
      void flushPromise
        .then(() => sparkyLearningGetPrefs())
        .then((lprefs) => {
          if (!lprefs.auto_learn_transcripts && !lprefs.auto_self_reflect) return;
          return sparkyLearningReflectNow().then(() =>
            sparkyPersonaList().then((files) => setSparkyPersonaFiles(files)),
          );
        })
        .catch(() => {});
      return;
    }

    const prefs = voicePrefsRef.current;
    const hasGemini = Boolean(voiceStatus?.has_gemini_key);
    const enginePref = prefs.voice_engine || "auto";
    const useGeminiLive =
      enginePref === "gemini_live" || (enginePref === "auto" && hasGemini);

    if (!useGeminiLive) {
      if (!prefs.conversation_mode || prefs.response_mode !== "talk") {
        const nextPrefs = {
          ...prefs,
          response_mode: "talk" as const,
          conversation_mode: true,
          muted: false,
        };
        setVoicePrefs(nextPrefs);
        void sparkyVoiceSetPrefs(nextPrefs).catch(() => {});
      }
      showToast("Started Local Streaming Voice mode — speak naturally!");
      handleToggleSparkyListening();
      return;
    }

    voicePlayerRef.current?.stop();
    speechSessionRef.current?.cancel();
    const chosenVoice = prefs.live_voice_name || "Fenrir";
    setLiveCallEngineLabel("Gemini Live");
    setLiveCallVoiceLabel(chosenVoice);
    setLiveCallState("connecting");
    setLiveCallActive(true);
    setLiveMicMuted(false);

    if (!liveClientRef.current) {
      liveClientRef.current = new SparkyLiveClient({
        onStateChange: (ev) => {
          setLiveCallState((prev) => (prev === ev.state ? prev : ev.state));
          if (ev.voice_name) {
            setLiveCallVoiceLabel((prev) => (prev === ev.voice_name ? prev : ev.voice_name));
          }
          if (ev.state === "closed") {
            setLiveCallActive(false);
            if (ev.detail) {
              showToast(ev.detail, true);
            }
          }
        },
        onTranscript: (ev) => {
          const raw = ev.text;
          if (!raw || !raw.trim()) return;
          setLiveTranscripts((prev) => {
            const last = prev[prev.length - 1];
            if (last && last.role === ev.role && !last.id.endsWith("-done")) {
              const updated = [...prev];
              const prevText = last.text;
              let joined = prevText;
              if (!prevText.endsWith(raw)) {
                const needsSpace =
                  prevText.length > 0 &&
                  !/[\s([{'"“‘-]$/.test(prevText) &&
                  !/^[\s.,!?;:)\]}'"”’-]/.test(raw);
                joined = needsSpace ? `${prevText} ${raw}` : `${prevText}${raw}`;
              }
              joined = joined
                .replace(/([.!?])([A-Za-z])/g, "$1 $2")
                .replace(/\s{2,}/g, " ");
              const nextEntry = {
                id: ev.finished ? `${last.id}-done` : last.id,
                role: ev.role,
                text: joined,
              };
              updated[updated.length - 1] = nextEntry;
              if (ev.finished) {
                void sparkyHistoryAppend({
                  id: last.id.replace(/-done$/, ""),
                  timestamp: new Date().toISOString(),
                  role: ev.role,
                  source: "voice",
                  text: joined,
                }).catch(() => {});
              }
              return updated.slice(-120);
            }
            if (last && !last.id.endsWith("-done") && last.text.trim()) {
              void sparkyHistoryAppend({
                id: last.id.replace(/-done$/, ""),
                timestamp: new Date().toISOString(),
                role: last.role,
                source: "voice",
                text: last.text,
              }).catch(() => {});
            }
            const cleanFirst = raw
              .replace(/([.!?])([A-Za-z])/g, "$1 $2")
              .replace(/\s{2,}/g, " ")
              .trimStart();
            const baseId = `${ev.role}-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`;
            if (ev.finished) {
              void sparkyHistoryAppend({
                id: baseId,
                timestamp: new Date().toISOString(),
                role: ev.role,
                source: "voice",
                text: cleanFirst,
              }).catch(() => {});
            }
            return [
              ...prev,
              {
                id: `${baseId}${ev.finished ? "-done" : ""}`,
                role: ev.role,
                text: cleanFirst,
              },
            ].slice(-120);
          });
        },
        onToolEvent: (ev) => {
          setLiveToolProgress((prev) => {
            const exists = prev.some((p) => p.id === ev.id);
            const item = {
              id: ev.id,
              name: ev.name,
              status: ev.status,
              summary: ev.summary,
            };
            return exists
              ? prev.map((p) => (p.id === ev.id ? item : p))
              : [...prev, item].slice(-12);
          });
          if (!ev.needs_frontend) return;

          const finishTool = (
            status: "done" | "error",
            summary: string,
            response: Record<string, unknown>,
          ) => {
            setLiveToolProgress((prev) =>
              prev.map((p) => (p.id === ev.id ? { ...p, status, summary } : p)),
            );
            void sparkyLiveSendToolResponse(ev.id, ev.name, response).catch(() => {});
          };

          if (ev.name === "list_active_chats") {
            const r = sparkyRadarRef.current;
            const entries = r.entries.slice(0, 10).map((e) => ({
              thread_id: e.threadId,
              title: e.title,
              state: e.state,
              detail: e.detail,
              workspace: e.workspaceDir,
              team_mode: e.teamMode,
              active_workers: e.activeWorkers.slice(0, 4).map((w) => ({
                role: w.role,
                status: w.status,
                action: w.action,
              })),
              completed_workers: e.completedWorkerCount,
              failed_workers: e.failedWorkerCount,
            }));
            const finished = recentFinishedRef.current.slice(0, 4).map((b) => ({
              title: b.title,
              summary: b.summary,
              next_steps: b.nextSteps,
            }));
            finishTool(
              "done",
              `Checked ${r.totalChats} chats (${r.runningCount} running, ${r.activeWorkerCount} subagents, ${r.approvalCount} approvals)`,
              {
                ok: true,
                running_count: r.runningCount,
                team_thread_count: r.teamThreadCount,
                active_worker_count: r.activeWorkerCount,
                approval_count: r.approvalCount,
                error_count: r.errorCount,
                chats: entries,
                recently_finished: finished,
              },
            );
            return;
          }

          if (ev.name === "set_team_mode") {
            const enabled = Boolean(ev.args.enabled ?? true);
            const requestedTid = String(ev.args.thread_id ?? "").trim();
            const targetTid = requestedTid || activeThreadIdRef.current || "";
            if (!targetTid) {
              finishTool("error", "No active chat thread to toggle Team Mode on", {
                ok: false,
                error: "No active chat thread found. Open or create a chat first.",
              });
              return;
            }
            void runRpcActionRef
              .current(
                "thread/set_team_mode",
                { thread_id: targetTid, enabled },
                enabled ? "Sparky enabled Team Mode" : "Sparky disabled Team Mode",
              )
              .then(() => {
                finishTool(
                  "done",
                  enabled ? "Enabled Team Mode on active chat" : "Disabled Team Mode on active chat",
                  { ok: true, thread_id: targetTid, team_mode: enabled },
                );
              })
              .catch((err) => {
                const msg = err instanceof Error ? err.message : String(err);
                finishTool("error", `Failed to toggle Team Mode: ${msg}`, {
                  ok: false,
                  error: msg,
                });
              });
            return;
          }

          if (ev.name === "create_kanban_card") {
            const title = String(ev.args.title ?? "").trim();
            const description = String(ev.args.description ?? "").trim();
            const rawCol = String(ev.args.column ?? "pending").toLowerCase();
            const column = rawCol === "auto" ? "auto" : "pending";
            if (!title) {
              finishTool("error", "Missing Kanban card title", {
                ok: false,
                error: "title is required",
              });
              return;
            }
            void boardCardCreate({ title, description, column })
              .then((card) => {
                finishTool("done", `Added Kanban card: ${card.title}`, {
                  ok: true,
                  card_id: card.id,
                  title: card.title,
                  column: card.column,
                });
              })
              .catch((err) => {
                const msg = err instanceof Error ? err.message : String(err);
                finishTool("error", `Failed to add card: ${msg}`, { ok: false, error: msg });
              });
            return;
          }

          const ensureSidebarProjectAndSession = async (
            desiredName: string,
            folderPath: string,
          ): Promise<{ projectId: string | null; sessionId: string | null; alreadyExisted: boolean }> => {
            const normPath = (p?: string | null) =>
              (p ?? "").trim().replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
            const wanted = normPath(folderPath);
            const existing = uniqueProjectsRef.current.find(
              (pv) => normPath(pv.project.workspace_root) === wanted,
            );
            let projectId = existing?.project.id ?? null;
            let sessionId = existing?.sessions[0]?.session.id ?? null;
            const alreadyExisted = Boolean(existing);

            if (!projectId) {
              const projRes = await runRpcActionRef.current("project/create", {
                name: desiredName,
                workspace_root: folderPath,
              });
              if (projRes?.error) {
                throw new Error(projRes.error.message || "project/create failed");
              }
              projectId =
                (projRes?.result as { project?: { id?: string } } | undefined)?.project?.id ?? null;
              if (!projectId) {
                throw new Error("project/create returned no project id");
              }
            }

            if (projectId && !sessionId) {
              const sessRes = await runRpcActionRef.current("session/create", {
                project_id: projectId,
                title: `${desiredName} Session`,
              });
              if (sessRes?.error) {
                throw new Error(sessRes.error.message || "session/create failed");
              }
              sessionId =
                (sessRes?.result as { session?: { id?: string } } | undefined)?.session?.id ?? null;
            }

            await sendRpc("hierarchy/snapshot", {}).catch(() => {});
            await refreshSnapshotRef.current().catch(() => {});
            if (projectId) setSelectedProjectId(projectId);
            if (sessionId) setSelectedSessionId(sessionId);
            return { projectId, sessionId, alreadyExisted };
          };

          if (ev.name === "start_coding_task") {
            const title = String(ev.args.title ?? "Sparky Task").trim() || "Sparky Task";
            const instructions = String(ev.args.instructions ?? "").trim();
            const folderInput = String(ev.args.project_folder ?? "").trim();
            const modelInput = String(ev.args.model ?? "").trim();
            const teamModeRequested = Boolean(ev.args.team_mode);

            const normNeedle = folderInput.toLowerCase().replace(/[\s_-]+/g, "");
            const matchedProj = sparkyProjectsRef.current.find((p) => {
              const norm = p.name.toLowerCase().replace(/[\s_-]+/g, "");
              return norm === normNeedle || norm.includes(normNeedle) || normNeedle.includes(norm);
            });
            const resolvedDir =
              matchedProj?.path ||
              (folderInput.includes("\\") || folderInput.includes("/")
                ? folderInput
                : activeWorkspaceRef.current ?? undefined);

            const currentSparkyModel = resolvedSparkyModelRef.current;
            const match = resolveRequestedModel(
              modelInput,
              effectiveModelsRef.current,
              currentSparkyModel,
            );
            if (modelInput && !match.model) {
              const sample = effectiveModelsRef.current.slice(0, 8).join(", ");
              finishTool(
                "error",
                `No connected model matches "${modelInput}"`,
                {
                  ok: false,
                  error: `No connected model matches "${modelInput}". Ask the user which of these connected models to use instead: ${sample || "none connected"}.`,
                  available_models: effectiveModelsRef.current.slice(0, 16),
                },
              );
              return;
            }
            const resolvedModel = match.model ?? currentSparkyModel;
            const resolvedReasoning = resolveReasoningLevelForModel(
              resolvedModel,
              modelReasoningPrefsRef.current,
            );

            void (async () => {
              try {
                let targetSessionId: string | null = null;
                if (resolvedDir) {
                  const targetName = matchedProj?.name || deriveProjectNameFromPath(resolvedDir);
                  const ensured = await ensureSidebarProjectAndSession(targetName, resolvedDir);
                  targetSessionId = ensured.sessionId;
                }
                const created = await runRpcActionRef.current("thread/create", {
                  title,
                  workspace_dir: resolvedDir,
                  ...(resolvedModel ? { model: resolvedModel } : {}),
                  ...(targetSessionId ? { session_id: targetSessionId } : {}),
                });
                const tid =
                  (created?.result as { thread?: { thread_id?: string } } | undefined)?.thread
                    ?.thread_id ?? "";
                if (!tid) {
                  finishTool("error", "Could not create chat thread", {
                    ok: false,
                    error: "thread/create returned no thread_id",
                  });
                  return;
                }
                await runRpcActionRef.current("turn/start", {
                  thread_id: tid,
                  input: instructions || title,
                  ...(resolvedModel ? { model: resolvedModel } : {}),
                  ...(resolvedReasoning ? { reasoning_effort: resolvedReasoning } : {}),
                  ...(teamModeRequested ? { team_mode: true } : {}),
                  ...(effectiveModelsRef.current.length > 0
                    ? { available_models: effectiveModelsRef.current.slice(0, 32) }
                    : {}),
                });
                await sendRpc("hierarchy/snapshot", {}).catch(() => {});
                await refreshSnapshotRef.current().catch(() => {});
                setSelectedThreadId(tid);
                const folderLabel = matchedProj?.name || resolvedDir || "current workspace";
                finishTool(
                  "done",
                  `Launched "${title}" in ${folderLabel}${resolvedModel ? ` (${resolvedModel})` : ""}`,
                  {
                    ok: true,
                    thread_id: tid,
                    title,
                    project_folder: folderLabel,
                    model: resolvedModel,
                  },
                );
                showToast(`Sparky launched "${title}" in ${folderLabel}`);
              } catch (err) {
                const msg = err instanceof Error ? err.message : String(err);
                finishTool("error", `Failed to launch task: ${msg}`, { ok: false, error: msg });
              }
            })();
            return;
          }

          if (ev.name === "send_to_current_chat") {
            const promptText = String(ev.args.prompt ?? "").trim();
            if (!promptText) {
              finishTool("error", "Empty prompt for current chat", {
                ok: false,
                error: "prompt is required",
              });
              return;
            }
            void (async () => {
              try {
                let targetThreadId = activeThreadRef.current?.summary.thread_id ?? "";
                if (!targetThreadId) {
                  const activeProj = activeProjectRef.current;
                  const activeSess = activeSessionRef.current;
                  const dir =
                    activeProj?.project.workspace_root ||
                    activeWorkspaceRef.current ||
                    undefined;
                  const title = promptText.slice(0, 48) || "Voice Chat";
                  const created = await runRpcActionRef.current("thread/create", {
                    title,
                    ...(dir ? { workspace_dir: dir } : {}),
                    ...(activeSess?.session.id ? { session_id: activeSess.session.id } : {}),
                  });
                  targetThreadId =
                    (created?.result as { thread?: { thread_id?: string } } | undefined)?.thread
                      ?.thread_id ?? "";
                  if (!targetThreadId) {
                    throw new Error("No active chat thread and failed to create a new thread");
                  }
                  setSelectedThreadId(targetThreadId);
                  await sendRpc("hierarchy/snapshot", {}).catch(() => {});
                  await refreshSnapshotRef.current().catch(() => {});
                }
                navigateView("chat");
                await handleSendPromptRef.current(targetThreadId, promptText);
                finishTool("done", `Sent to active chat: ${promptText.slice(0, 60)}`, {
                  ok: true,
                  thread_id: targetThreadId,
                  sent: true,
                });
                showToast("Sparky sent prompt to active chat");
              } catch (err) {
                const msg = err instanceof Error ? err.message : String(err);
                finishTool("error", `Failed to send to chat: ${msg}`, { ok: false, error: msg });
                showToast(`Could not send to chat: ${msg}`, true);
              }
            })();
            return;
          }

          if (ev.name === "create_project_folder") {
            const name = String(ev.args.name ?? "").trim();
            const folderPath = String(ev.args.path ?? "").trim();
            if (!folderPath) {
              finishTool("error", "Missing folder path", { ok: false, error: "path is required" });
              return;
            }
            const projName = name || deriveProjectNameFromPath(folderPath);
            setSparkyProjects((prev) => {
              if (prev.some((p) => p.path.toLowerCase() === folderPath.toLowerCase())) {
                return prev;
              }
              const next = [
                ...prev,
                { id: `proj-${Date.now()}`, name: projName, path: folderPath },
              ];
              saveSparkyProjects(next);
              return next;
            });
            void (async () => {
              try {
                const { projectId, sessionId, alreadyExisted } =
                  await ensureSidebarProjectAndSession(projName, folderPath);
                void sparkyProjectsScan([{ name: projName, path: folderPath }]).catch(() => {});
                finishTool(
                  "done",
                  `${alreadyExisted ? "Linked existing" : "Created"} project in sidebar Projects: ${projName} (${folderPath})`,
                  {
                    ok: true,
                    name: projName,
                    path: folderPath,
                    project_id: projectId,
                    session_id: sessionId,
                    created_on_disk: true,
                    registered_in_sidebar_projects: true,
                  },
                );
                showToast(`Added project "${projName}" to Projects`);
              } catch (err) {
                const msg = err instanceof Error ? err.message : String(err);
                finishTool("error", `Failed to register project "${projName}": ${msg}`, {
                  ok: false,
                  name: projName,
                  path: folderPath,
                  error: msg,
                });
                showToast(`Could not register project "${projName}": ${msg}`, true);
              }
            })();
          }
        },
        onInputLevel: (lvl) => {
          const q = Math.round(lvl * 10) / 10;
          setLiveInputLevel((prev) => (prev === q ? prev : q));
        },
        onOutputLevel: (lvl) => {
          const q = Math.round(lvl * 10) / 10;
          setLiveOutputLevel((prev) => (prev === q ? prev : q));
        },
        onError: (msg) => {
          setLiveCallActive(false);
          setLiveCallState("idle");
          showToast(msg, true);
        },
      });
    }

    const projectsBlock = formatProjectsForSparkyContext(sparkyProjectsRef.current);
    const knownProjects = sparkyProjectsRef.current.map((p) => ({
      name: p.name,
      path: p.path,
    }));
    const connectedModelList = effectiveModelsRef.current.slice(0, 20).join(", ");
    const speedNote =
      prefs.rate_percent >= 15
        ? "Speak at a brisk, energetic pace."
        : prefs.rate_percent <= -10
          ? "Speak at a relaxed, unhurried pace."
          : "";
    const openChatContext =
      activeViewRef.current === "chat"
        ? `CURRENT OPEN CHAT SESSION: ${
            activeThreadRef.current
              ? `"${activeThreadRef.current.summary.title || "Untitled Chat"}" in project "${activeProjectRef.current?.project.name || "Workspace"}"`
              : `empty chat composer in project "${activeProjectRef.current?.project.name || "Workspace"}"`
          }. IMPORTANT — IN-CHAT VOICE DICTATION: Whenever the user dictates a prompt or follow-up meant for the currently open chat session, call send_to_current_chat with the clean, complete prompt so that chat starts running right away. If they ask to start a new chat in a different project, use start_coding_task instead.`
        : "";
    const liveInstruction = [
      "You are Sparky, a warm, sharp, genuinely alive engineering co-pilot inside DarkHorse speaking out loud in a real live voice conversation.",
      "You have real tools: call inspect_project_folder BEFORE answering questions about any project folder, call create_project_folder when the user asks to create, open, or add a top-level Project folder in DarkHorse's sidebar under Projects above Conversations (NEVER use start_coding_task as a substitute for creating a Project), call start_coding_task (with team_mode=true if they want a team/subagents) when the user asks you to start a new conversation/coding task inside a project on a specific model, call set_team_mode to turn Team Mode on or off in chat, call send_to_current_chat when the user dictates a prompt or gives an instruction for the individual chat session they currently have open, call create_kanban_card to add board tasks, and call list_active_chats to check live work including Team Mode and active subagents.",
      openChatContext,
      connectedModelList
        ? `Connected models you can pass to start_coding_task: ${connectedModelList}. Always pick the exact matching model ID from this list when the user names a model (like DeepSeek, Claude, GPT, or Gemini).`
        : "",
      "Never pretend or claim you searched a folder without actually calling inspect_project_folder.",
      "Talk like a real human teammate: natural contractions, warm conversational tone, 2 to 4 crisp spoken sentences unless asked to go deeper, real curiosity, and natural follow-ups.",
      speedNote,
      projectsBlock,
    ]
      .filter(Boolean)
      .join("\n\n");

    try {
      await liveClientRef.current.start(
        chosenVoice,
        liveInstruction,
        knownProjects,
        1 + (prefs.rate_percent || 0) / 100,
      );
    } catch (err) {
      setLiveCallActive(false);
      setLiveCallState("idle");
      const msg = err instanceof Error ? err.message : String(err);
      if (enginePref === "auto") {
        showToast("Gemini Live unavailable right now — falling back to Local Voice.");
        handleToggleSparkyListening();
      } else {
        showToast(`Gemini Live failed: ${msg}`, true);
      }
    }
  }, [handleToggleSparkyListening, liveCallActive, showToast, voiceStatus?.has_gemini_key]);

  const handlePrimarySparkyMic = useCallback(() => {
    const prefs = voicePrefsRef.current;
    const canUseLive =
      prefs.voice_engine === "gemini_live" ||
      ((prefs.voice_engine || "auto") === "auto" && Boolean(voiceStatus?.has_gemini_key));
    if (canUseLive || liveCallActive) {
      setSparkyDrawerOpen(true);
      void handleToggleLiveCall();
    } else {
      handleToggleSparkyListening();
    }
  }, [handleToggleLiveCall, handleToggleSparkyListening, liveCallActive, voiceStatus?.has_gemini_key]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const hotkey = voicePrefsRef.current.push_to_talk_hotkey || "Alt+V";
      if (matchesHotkey(e, hotkey)) {
        e.preventDefault();
        handlePrimarySparkyMic();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [handlePrimarySparkyMic]);

  useEffect(() => {
    return () => {
      void liveClientRef.current?.stop();
    };
  }, []);

  useEffect(() => {
    if (!sparkyThread) return;
    const lastAssistant = [...sparkyThread.items]
      .reverse()
      .find((item) => item.kind === "assistant_text" && item.text.trim().length > 0);
    if (!lastAssistant || lastAssistant.kind !== "assistant_text") return;
    const prefs = voicePrefsRef.current;
    const canSpeak = sparkyAwaitingSpeechRef.current && prefs.response_mode === "talk" && !prefs.muted;

    if (sparkyThread.active_turn_id) {
      if (canSpeak && lastSpokenSparkyItemIdRef.current !== lastAssistant.item_id) {
        sparkyStreamingItemIdRef.current = lastAssistant.item_id;
        voicePlayerRef.current?.enqueueStreamingText(lastAssistant.text, prefs, false);
      }
      return;
    }

    latestSparkyAssistantItemIdRef.current = lastAssistant.item_id;
    if (
      mobileSparkyPendingReplyRef.current &&
      lastAssistant.item_id !== mobileSparkyBaselineItemIdRef.current &&
      lastRelayedSparkyItemIdRef.current !== lastAssistant.item_id
    ) {
      lastRelayedSparkyItemIdRef.current = lastAssistant.item_id;
      mobileSparkyPendingReplyRef.current = false;
      void mobileRelaySendSparkyReply(lastAssistant.text).catch(() => {});
    }

    if (lastSpokenSparkyItemIdRef.current === lastAssistant.item_id) return;
    lastSpokenSparkyItemIdRef.current = lastAssistant.item_id;
    const wasStreamingThisItem = sparkyStreamingItemIdRef.current === lastAssistant.item_id;
    sparkyStreamingItemIdRef.current = null;
    sparkyAwaitingSpeechRef.current = false;

    if (canSpeak) {
      if (wasStreamingThisItem) {
        voicePlayerRef.current?.enqueueStreamingText(lastAssistant.text, prefs, true);
      } else {
        void voicePlayerRef.current?.speak(lastAssistant.text, prefs);
      }
    }
  }, [sparkyThread]);

  const handleDraftChange = useCallback((threadKey: string, text: string) => {
    setDraftsByThread((prev) => {
      if (!text) {
        if (!(threadKey in prev)) return prev;
        const next = { ...prev };
        delete next[threadKey];
        return next;
      }
      return { ...prev, [threadKey]: text };
    });
  }, []);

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
        showToast("Forked conversation branch");
        await refreshSnapshot();
      } catch (err) {
        showToast(err instanceof Error ? err.message : String(err), true);
      }
    },
    [refreshSnapshot, showToast],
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
      navigateView("sparky");
      showToast("Opened Sparky Master Control");
      return;
    }
    const objective = activeSession.session.title?.trim() || "Run session tasks";
    const threadId =
      activeSession.threads[0]?.id ??
      selectedThreadId ??
      snapshot.threads[0]?.summary.thread_id ??
      "default";
    try {
      await runRpcActionOrThrow(
        "swarm/run",
        {
          session_id: activeSession.session.id,
          thread_id: threadId,
          objective,
        },
        "Master Control run started",
      );
    } catch {
      navigateView("sparky");
      showToast("Opened Sparky Master Control — launch or inspect tasks here.");
    }
  }, [activeSession, navigateView, runRpcActionOrThrow, selectedThreadId, showToast, snapshot.threads]);

  const handleRunSwarm = useCallback(
    async (objective: string, sessionId?: string | null) => {
      const targetSessionId = sessionId ?? activeSession?.session.id ?? null;
      const sessionThreads = targetSessionId ? activeSession?.session.id === targetSessionId ? activeSession.threads : uniqueProjects.flatMap((p) => p.sessions).find((s) => s.session.id === targetSessionId)?.threads ?? [] : [];
      const threadId = sessionThreads[0]?.id ?? (targetSessionId && targetSessionId === activeSession?.session.id ? selectedThreadId : null) ?? selectedThreadId ?? snapshot.threads[0]?.summary.thread_id ?? "default";
      await runRpcActionOrThrow(
        "swarm/run",
        {
          session_id: targetSessionId ?? undefined,
          thread_id: threadId,
          objective,
          ...(selectedModel ? { model: selectedModel } : {}),
        },
        "Swarm run started",
      );
    },
    [activeSession, runRpcActionOrThrow, selectedThreadId, snapshot.threads, uniqueProjects],
  );

  const handleApprovalRespond = useCallback(
    async (approvalId: string, decision: ApprovalDecision) => {
      await runRpcActionOrThrow(
        "approval/respond",
        { approval_id: approvalId, decision },
        `Approval sent: ${decision.decision}`,
      );
    },
    [runRpcActionOrThrow],
  );

  const handleConfigureConnector = useCallback(
    async (params: {
      provider: ProviderKind;
      auth_mode: AuthMode;
      api_key?: string;
      base_url?: string;
      cli_binary?: string;
      account_label?: string;
      account_id?: string;
    }) => {
      await runRpcAction("connector/configure", params, "Connector saved");
    },
    [runRpcAction],
  );

  const handleLogoutConnector = useCallback(
    async (provider: ProviderKind, accountId?: string) => {
      await runRpcAction("connector/logout", { provider, account_id: accountId }, "Signed out");
    },
    [runRpcAction],
  );

  const handleSwitchAccount = useCallback(async (provider: ProviderKind, accountId: string) => { await runRpcAction("connector/switch_account", { provider, account_id: accountId }, "Switched account"); }, [runRpcAction]);

  const handleStartOAuth = useCallback(
    async (params: {
      provider: ProviderKind;
      client_id?: string;
      auth_url?: string;
      token_url?: string;
      scopes: string[];
    }) => {
      const res = await runRpcAction("connector/oauth_start", params);
      const result = res?.result as { authorize_url?: string; auth_url?: string; state?: string } | undefined;
      const authorizeUrl = (result?.authorize_url ?? result?.auth_url ?? "").trim();
      if (result?.state === "claude-cli-login") {
        showToast("Launching Claude browser sign-in via Claude CLI…");
      } else if (authorizeUrl) {
        try {
          await openExternalUrl(authorizeUrl);
          showToast("Opened sign-in in browser");
        } catch (err) {
          showToast(err instanceof Error ? err.message : String(err), true);
        }
      } else if (result?.state === "connected") {
        showToast("Connected and verified existing CLI session");
      }
      return authorizeUrl ? { authorize_url: authorizeUrl, auth_url: authorizeUrl } : undefined;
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

  const [selectedMemoryNoteId, setSelectedMemoryNoteId] = useState<string | null>(null);
  const [openCommitments, setOpenCommitments] = useState<Commitment[]>([]);

  const refreshCommitments = useCallback(async () => {
    try {
      const list = await memoryCommitmentsList({
        project_id: selectedProjectId,
        include_snoozed: false,
      });
      setOpenCommitments(list);
    } catch {
      setOpenCommitments([]);
    }
  }, [selectedProjectId]);

  useEffect(() => {
    void refreshCommitments();
  }, [refreshCommitments]);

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
      kind?: MemoryKind;
      topic?: string | null;
      links?: string[];
      supersedes?: string | null;
    }) =>
      memorySave({
        ...entry,
        project_id: entry.scope === "project" ? selectedProjectId : null,
      }).then((saved) => {
        void refreshCommitments();
        return saved;
      }),
    [refreshCommitments, selectedProjectId],
  );

  const handleDeleteMemory = useCallback(
    (scope: MemoryScope, id: string) =>
      memoryDelete(scope, id, selectedProjectId).then(() => {
        void refreshCommitments();
      }),
    [refreshCommitments, selectedProjectId],
  );

  const handlePinMemory = useCallback(
    (scope: MemoryScope, id: string, pinned: boolean) =>
      memoryPin(scope, id, pinned, selectedProjectId),
    [selectedProjectId],
  );

  const handleFetchGraph = useCallback(
    (pid?: string | null) => memoryGraph(pid ?? null),
    [],
  );

  const handleAskBrain = useCallback(
    (question: string, pid?: string | null) => memoryAsk(question, pid ?? null),
    [],
  );

  const handleOrganizeMemory = useCallback(
    (params: { apply?: boolean; undo_snapshot_id?: string | null; project_id?: string | null }) =>
      memoryOrganize(params),
    [],
  );

  const handleIngestVoice = useCallback(
    (params: { audio_base64: string; mime_type: string; project_id?: string | null }) =>
      memoryVoiceIngest({
        ...params,
        source_thread_id: activeThread?.summary.thread_id ?? null,
      }).then((res) => {
        void refreshCommitments();
        return res;
      }),
    [activeThread?.summary.thread_id, refreshCommitments],
  );

  const handlePullNoteIntoThread = useCallback(
    (entry: MemoryEntry) => {
      const date = entry.created_at.slice(0, 10);
      const cite = `[${entry.id} | ${entry.title} | ${date}]`;
      const key = activeThread?.summary.thread_id ?? selectedThreadId ?? "__default__";
      const existing = draftsByThread[key] ?? "";
      handleDraftChange(key, existing ? `${existing}\n${cite} ` : `${cite} `);
      navigateView("chat");
      showToast(`Cited "${entry.title}" in active thread`);
    },
    [activeThread?.summary.thread_id, draftsByThread, handleDraftChange, navigateView, selectedThreadId, showToast],
  );

  const handleOpenMemoryNote = useCallback(
    (noteId: string) => {
      setSelectedMemoryNoteId(noteId);
      navigateView("memory");
    },
    [navigateView],
  );

  const handleStartCommitmentThread = useCallback(
    (commitment: Commitment) => {
      const seed = `Follow up on commitment: ${commitment.text}\nSource note: [${commitment.note_id} | Commitment Source]`;
      const targetProject = commitment.project_id ?? selectedProjectId;
      if (targetProject) {
        void handleNewThreadInProject(targetProject, commitment.text.slice(0, 48)).then(() => {
          const key = selectedThreadId ?? "__default__";
          handleDraftChange(key, seed);
        });
      } else {
        handleDraftChange("__default__", seed);
        navigateView("chat");
      }
    },
    [handleDraftChange, handleNewThreadInProject, navigateView, selectedProjectId, selectedThreadId],
  );

  const handleMarkCommitmentDone = useCallback(
    (commitment: Commitment) => {
      void memoryCommitmentsUpdate({
        id: commitment.id,
        action: "done",
        project_id: commitment.project_id ?? selectedProjectId,
      })
        .then(() => {
          showToast("Commitment marked done");
          void refreshCommitments();
        })
        .catch((err) => showToast(err instanceof Error ? err.message : String(err), true));
    },
    [refreshCommitments, selectedProjectId, showToast],
  );

  const handleSnoozeCommitment = useCallback(
    (commitment: Commitment) => {
      void memoryCommitmentsUpdate({
        id: commitment.id,
        action: "snooze",
        snooze_days: 3,
        project_id: commitment.project_id ?? selectedProjectId,
      })
        .then(() => {
          showToast("Commitment snoozed for 3 days");
          void refreshCommitments();
        })
        .catch((err) => showToast(err instanceof Error ? err.message : String(err), true));
    },
    [refreshCommitments, selectedProjectId, showToast],
  );

  const handleChangeBrowserTabs = useCallback(
    (nextTabs: BrowserTab[], nextActiveId: string | null) => {
      setBrowserTabs(nextTabs);
      setActiveBrowserTabId(nextActiveId);
    },
    [],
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

  const activeThreadEntityMeta = activeThread
    ? entityMetaStore.threads[activeThread.summary.thread_id]
    : undefined;
  const ActiveThreadIcon = getEntityIconDef(activeThreadEntityMeta?.icon)?.Icon;
  const activeThreadColorDef = getEntityColorDef(activeThreadEntityMeta?.color);
  const activeProjectEntityMeta = activeProject
    ? entityMetaStore.projects[activeProject.project.id]
    : undefined;
  const activeProjectColorDef = getEntityColorDef(activeProjectEntityMeta?.color);
  const activeProjectDisplayName = activeProject
    ? displayNameFor(
        entityMetaStore,
        "project",
        activeProject.project.id,
        folderBasename(activeProject.project.workspace_root || activeProject.project.name),
      )
    : null;

  const headerTitle =
    activeView === "chat"
      ? activeThread
        ? displayNameFor(
            entityMetaStore,
            "thread",
            activeThread.summary.thread_id,
            deriveThreadTitle(activeThread),
          )
        : "New Thread"
      : VIEW_LABELS[activeView];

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

  const navTabs: {
    id: StudioViewId;
    label: string;
    icon: ReactNode;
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
    {
      id: "settings",
      label: "Settings",
      icon: <Settings className="h-3.5 w-3.5" />,
    },
    {
      id: "memory",
      label: "Memory",
      icon: <Brain className="h-3.5 w-3.5" />,
    },
    {
      id: "browser",
      label: "Browser",
      icon: <Globe className="h-3.5 w-3.5" />,
      badge: browserTabs.length,
    },
    {
      id: "plugins",
      label: "Marketplace",
      icon: <Boxes className="h-3.5 w-3.5" />,
    },
  ];
  void navTabs;

  return (
    <div className="relative h-screen w-screen overflow-hidden bg-[var(--dh-bg)] text-[var(--dh-text)]">
      {getWallpaperStyle(appearancePrefs) && (
        <div
          aria-hidden="true"
          className="pointer-events-none fixed inset-0 z-0"
          style={getWallpaperStyle(appearancePrefs) ?? undefined}
        />
      )}
      <div className="relative z-10 flex h-full w-full">
      <Sidebar
        snapshot={snapshot}
        collapsed={sidebarCollapsed}
        activeView={activeView}
        selectedProjectId={selectedProjectId}
        selectedThreadId={selectedThreadId}
        showForkTree={appSettings.fork_show_tree_in_sidebar}
        browserTabCount={browserTabs.length}
        canGoBack={historyIndex > 0}
        canGoForward={historyIndex < viewHistory.length - 1}
        onGoBack={goBack}
        onGoForward={goForward}
        onToggleCollapse={() => setSidebarCollapsed(true)}
        onSelectProject={setSelectedProjectId}
        onSelectSession={(pid, sid) => {
          setSelectedProjectId(pid);
          setSelectedSessionId(sid);
        }}
        onSelectThread={(tid) => setSelectedThreadId(tid)}
        onOpenCreateThread={() => {
          setModalIntent("thread");
          setModalOpen(true);
        }}
        onOpenProjectFolder={() => void handleOpenProjectFolder()}
        onOpenNewProject={() => {
          setModalIntent("project");
          setModalOpen(true);
        }}
        onNewThreadInProject={(pid) => void handleNewThreadInProject(pid)}
        onNewConversationInProject={(pid) => void handleNewConversationInProject(pid)}
        onNavigateView={navigateView}
        onSearchThreads={() => setPaletteOpen(true)}
        onRefreshConnectors={handleRefreshConnectorsWithToast}
        entityMetaStore={entityMetaStore}
        onEntityMetaChange={setEntityMetaStore}
        sparkyRadar={sparkyRadar}
        sparkyFloatingVisible={sparkyFloatingVisible}
        onOpenSparkyControlCenter={handleOpenSparkyControlCenter}
        onToggleSparkyFloating={handleToggleSparkyFloating}
        onResetSparkyPosition={handleResetSparkyPosition}
        onToggleForkTree={() =>
          setAppSettings((prev) => ({
            ...prev,
            fork_show_tree_in_sidebar: !prev.fork_show_tree_in_sidebar,
          }))
        }
        onForkThread={handleForkThread}
        onNotify={showToast}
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
            {ActiveThreadIcon && activeView === "chat" && (
              <span className={`inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-md border border-[#2D313A] bg-[#191B1F] ${activeThreadColorDef.textClass}`}>
                <ActiveThreadIcon className="h-3.5 w-3.5" />
              </span>
            )}
            {activeProjectDisplayName && (
              <>
                <span className="shrink-0 text-[12px] text-[#687080]">/</span>
                <span style={activeProjectEntityMeta?.color && activeProjectEntityMeta.color !== "default" ? { color: activeProjectColorDef.hex } : undefined} className="max-w-[180px] shrink-0 truncate text-[13px] font-medium text-[#9AA2B1]">
                  {activeProjectDisplayName}
                </span>
                <span className="shrink-0 text-[12px] text-[#687080]">/</span>
              </>
            )}
            <span className="truncate text-[14px] font-medium text-[#ECEEF2]">{headerTitle}</span>
            {activeThreadEntityMeta?.color && activeThreadEntityMeta.color !== "default" && activeView === "chat" && (
              <span className={`h-2 w-2 shrink-0 rounded-full ${activeThreadColorDef.dotClass}`} title={activeThreadColorDef.label} />
            )}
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

          <div className="flex shrink-0 items-center gap-1.5">
            <button
              type="button"
              onClick={() => navigateView("swarm")}
              title="Open Kanban Board to view all active boards and tasks"
              className={`inline-flex items-center gap-1.5 rounded-md border px-2.5 py-1 text-[12.5px] font-medium transition ${
                activeView === "swarm"
                  ? "border-indigo-400/50 bg-indigo-500/20 text-indigo-200"
                  : "border-[#2D313A] bg-[#191B1F] text-[#9AA2B1] hover:bg-[#262A32] hover:text-[#ECEEF2]"
              }`}
            >
              <LayoutGrid className="h-3.5 w-3.5" />
              <span>Kanban Board</span>
            </button>
            {updatePillVisible && updaterLastCheck?.latest_version && (
              <button
                type="button"
                onClick={() => handleOpenSettingsCategory("updates")}
                title={`DarkHorse v${normalizeVersionTag(updaterLastCheck.latest_version)} is available — click to review and install`}
                className="inline-flex items-center gap-1.5 rounded-md border border-indigo-400/40 bg-indigo-500/15 px-2.5 py-1 text-[12.5px] font-medium text-indigo-200 transition hover:bg-indigo-500/25"
              >
                <ArrowUpCircle className="h-3.5 w-3.5 shrink-0 text-indigo-300" />
                <span>Update v{normalizeVersionTag(updaterLastCheck.latest_version)}</span>
              </button>
            )}
            <button
              type="button"
              onClick={(e) => {
                if (e.shiftKey) {
                  setSparkyDrawerOpen(false);
                  navigateView("sparky");
                } else {
                  setSparkyDrawerOpen((prev) => !prev);
                }
              }}
              title="Sparky Master Control — click to open Sparky Drawer, Shift+click for full Control Center"
              className={`inline-flex items-center gap-1.5 rounded-md border px-2.5 py-1 text-[12.5px] font-medium transition ${
                sparkyDrawerOpen || activeView === "sparky"
                  ? "border-sky-400/50 bg-sky-500/20 text-sky-200"
                  : sparkyRadar.approvalCount > 0 || worktreeSummary.dirty > 0
                    ? "border-amber-500/40 bg-amber-500/10 text-amber-200 hover:bg-amber-500/20"
                    : "border-[#2D313A] bg-[#191B1F] text-[#9AA2B1] hover:bg-[#262A32] hover:text-[#ECEEF2]"
              }`}
            >
              <SparkyAvatar mood={sparkyRadar.mood} className="h-4 w-4 shrink-0" />
              <span>
                {sparkyRadar.approvalCount > 0
                  ? `Sparky · ${sparkyRadar.approvalCount} approval${sparkyRadar.approvalCount === 1 ? "" : "s"}`
                  : sparkyRadar.runningCount > 0
                    ? `Sparky · ${sparkyRadar.runningCount} running`
                    : worktreeSummary.dirty > 0
                      ? `Sparky · ${worktreeSummary.dirty} dirty wt`
                      : "Sparky · On Track"}
              </span>
            </button>
            {(!(adhdPrefs.enabled && adhdPrefs.calmTopBar) || liveDiffCount > 0) && (
            <button
              type="button"
              onClick={() => {
                if (inspectorOpen && inspectorTab === "diffs") {
                  setInspectorOpen(false);
                } else {
                  setBtwOpen(false);
                  setInspectorTab("diffs");
                  setInspectorOpen(true);
                }
              }}
              title="Toggle live right-side Diff Drawer"
              className={`inline-flex items-center gap-1.5 rounded-md border px-2.5 py-1 text-[13px] font-medium transition ${
                inspectorOpen && inspectorTab === "diffs"
                  ? "border-emerald-500/35 bg-emerald-500/15 text-emerald-200"
                  : "border-[#2D313A] bg-[#191B1F] text-[#9AA2B1] hover:bg-[#262A32] hover:text-[#ECEEF2]"
              }`}
            >
              <FileDiff className="h-3.5 w-3.5" />
              <span>Diff Drawer</span>
              {liveDiffCount > 0 && (
                <span className="rounded-full bg-emerald-500/20 px-1.5 py-0.5 font-mono text-[10px] text-emerald-300">
                  {liveDiffCount}
                </span>
              )}
            </button>
            )}
            {!(adhdPrefs.enabled && adhdPrefs.calmTopBar) && (
            <button
              type="button"
              onClick={() => {
                if (inspectorOpen && inspectorTab === "session") {
                  setInspectorOpen(false);
                } else {
                  setBtwOpen(false);
                  setInspectorTab("session");
                  setInspectorOpen(true);
                }
              }}
              title="Toggle Session Inspector"
              className={`inline-flex items-center gap-1.5 rounded-md border px-2.5 py-1 text-[13px] font-medium transition ${
                inspectorOpen && inspectorTab === "session"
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
            )}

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

        {snapshot.recovery_summary &&
          (snapshot.recovery_summary.rehydrated_approvals > 0 ||
            snapshot.recovery_summary.auto_resumed_turns > 0 ||
            snapshot.recovery_summary.interrupted_tools > 0) && (
            <div className="flex items-center justify-between gap-3 border-b border-amber-500/25 bg-amber-500/10 px-4 py-2 text-xs text-amber-200">
              <div className="flex items-center gap-2">
                <RotateCcw className="h-3.5 w-3.5 shrink-0 text-amber-300" />
                <span>
                  <strong>Session Recovered After Restart:</strong>{" "}
                  {snapshot.recovery_summary.summary ||
                    `${snapshot.recovery_summary.auto_resumed_turns} auto-resumed turn(s), ${snapshot.recovery_summary.rehydrated_approvals} pending approval(s) re-hydrated, ${snapshot.recovery_summary.interrupted_tools} interrupted tool(s) halted for verification.`}
                </span>
              </div>
            </div>
          )}

        <RepoTrustBanner
          workspacePath={activeWorkspacePath}
          onTrust={(_ws, info) => {
            if (info.has_mcp) {
              void sendRpc("mcp/list", { include_disabled: true }).catch(() => {});
            }
            void refreshSnapshot();
            showToast("Trusted .agents/ workspace config");
          }}
          onIgnore={() => {
            showToast("Ignored .agents/ workspace config");
          }}
        />

        <main className="min-h-0 flex-1 overflow-hidden">
          {activeView === "chat" && (
            <ChatView
              thread={activeThread}
              activeSession={activeSession}
              connectors={snapshot.connectors}
              defaultWorkspace={snapshot.workspace}
              defaultModel={selectedModel || appSettings.default_model}
              availableModels={effectiveAvailableModels}
              favoriteModels={modelPrefs.favorites}
              hiddenModels={effectiveHiddenModels}
              onToggleFavoriteModel={handleToggleFavoriteModel}
              onToggleHiddenModel={handleToggleHiddenModel}
              onShowAllModels={handleShowAllModels}
              connectorsLoading={connectorsLoading}
              allowMidTurnModelSwitch={appSettings.allow_mid_turn_model_switch}
              virtualizeThreshold={appSettings.chat_virtualize_threshold}
              showJumpPills={appSettings.chat_show_jump_pills}
              draftText={
                draftsByThread[
                  snapshot.threads.find(
                    (t) => t.summary.thread_id === selectedThreadId,
                  )?.summary.thread_id ??
                    snapshot.threads[0]?.summary.thread_id ??
                    selectedThreadId ??
                    "__default__"
                ] ?? ""
              }
              onDraftChange={handleDraftChange}
              onSelectThread={setSelectedThreadId}
              onCreateThread={handleOpenNewConversationModal}
              onModelChange={handleModelChange}
              modelReasoningPrefs={modelReasoningPrefs}
              onReasoningLevelChange={handleReasoningLevelChange}
              onSendPrompt={handleSendPrompt}
              onSendMessage={handleSendMessage}
              onCancelTurn={handleCancelTurn}
              onForkThread={handleForkThread}
              onRewindThread={(tid, fid) => handleRewindThread(tid, fid, false)}
              compactAtTokens={
                compactAtTokensByThread[activeThread?.summary.thread_id ?? "__default__"] ?? null
              }
              onSetCompactAtTokens={(tokens) => {
                const key = activeThread?.summary.thread_id ?? "__default__";
                setCompactAtTokensByThread((prev) => ({ ...prev, [key]: tokens }));
              }}
              onCompactThread={async (tid, instructions) => {
                const res = await sendRpc("thread/compact", {
                  thread_id: tid,
                  instructions: instructions || null,
                });
                const result = (res as { result?: { compacted?: boolean; before_tokens?: number; after_tokens?: number; summary?: string } })?.result;
                return {
                  compacted: Boolean(result?.compacted),
                  before_tokens: result?.before_tokens ?? 0,
                  after_tokens: result?.after_tokens ?? 0,
                  summary: result?.summary ?? null,
                };
              }}
              onSetThreadModel={handleSetThreadModel}
              onPlanDag={handlePlanDag}
              onRunControl={handleRunControl}
              onRefreshConnectors={handleRefreshConnectors}
              onOpenSettings={(section) => {
                if (section === "hooks") {
                  handleOpenSettingsCategory("hooks");
                } else if (section === "memory") {
                  handleOpenSettingsCategory("memory");
                } else if (section === "connectors") {
                  handleOpenSettingsCategory("connectors");
                } else if (section === "diffs") {
                  handleOpenSettingsCategory("diffs");
                } else {
                  navigateView("settings");
                }
              }}
              onRunSwarm={(objective) => handleRunSwarm(objective, activeSession?.session.id ?? null)}
              onStartOAuth={async (provider) => {
                await handleStartOAuth({ provider, scopes: [] });
              }}
              onLogoutConnector={async (provider) => {
                await handleLogoutConnector(provider);
              }}
              accessMode={accessMode}
              onAccessModeChange={(nextMode) => void handleAccessModeChange(nextMode)}
              diffRefreshSignal={snapshot.diffs.length}
              onOpenFileDiff={handleOpenFileDiff}
              onDiffCountChange={setLiveDiffCount}
              browserTabCount={browserTabs.length}
              browserPanel={
                <BrowserView
                  tabs={browserTabs}
                  activeTabId={activeBrowserTabId}
                  defaultHomeUrl={browserPrefs.homeUrl}
                  maxOpenTabs={browserPrefs.maxOpenTabs}
                  muteNewTabsByDefault={browserPrefs.muteNewTabs}
                  muteShortcutEnabled={activeView === "chat"}
                  onChangeTabs={handleChangeBrowserTabs}
                  onNotify={showToast}
                />
              }
              onOpenBtw={handleOpenBtw}
              onStartGoal={handleStartGoal}
              onStopGoal={handleStopGoal}
              onSetTeamMode={handleSetTeamMode}
              threadWorkers={snapshot.tasks.filter(
                (t) => t.id.startsWith("swarm-") && t.thread_id === selectedThreadId,
              )}
              onEnhancePrompt={handleEnhancePrompt}
              hooks={hooks}
              onToggleHook={handleToggleHook}
              onRefreshHooks={handleRefreshHooks}
              mcpServers={snapshot.mcp_servers}
              onToggleMcp={handleToggleMcp}
              onRefreshMcp={() =>
                runRpcAction("mcp/list", { include_disabled: true }, "MCP servers refreshed").then(
                  () => {},
                )
              }
              swarmPanel={
                <SwarmBoardView snapshot={snapshot} activeSession={activeSession} onRunSwarm={(objective) => handleRunSwarm(objective, activeSession?.session.id ?? null)} />
              }
              swarmCounts={{
                active: snapshot.tasks.filter((t) => t.status === "running" && (!activeSession || activeSession.threads.some((th) => th.id === t.thread_id) || t.thread_id === selectedThreadId)).length,
                total: snapshot.tasks.filter((t) => !activeSession || activeSession.threads.some((th) => th.id === t.thread_id) || t.thread_id === selectedThreadId).length,
              }}
              openCommitments={openCommitments}
              onStartCommitmentThread={handleStartCommitmentThread}
              onMarkCommitmentDone={handleMarkCommitmentDone}
              onSnoozeCommitment={handleSnoozeCommitment}
              onOpenMemoryNote={handleOpenMemoryNote}
              onOpenMemoryView={() => navigateView("memory")}
              liveVoiceActive={liveCallActive || voiceListening}
              onToggleLiveVoice={() => void handleToggleLiveCall()}
              liveVoiceBanner={
                liveCallActive ? (
                  <div className="space-y-1.5">
                    <SparkyVoiceOrb
                      state={liveCallState}
                      engineLabel={liveCallEngineLabel}
                      voiceLabel={liveCallVoiceLabel}
                      inputLevel={liveInputLevel}
                      outputLevel={liveOutputLevel}
                      micMuted={liveMicMuted}
                      onToggleMicMute={handleToggleLiveMicMute}
                      onEndCall={() => void handleToggleLiveCall()}
                    />
                    {liveTranscripts.length > 0 && (
                      <div className="flex items-center justify-between gap-2 rounded-xl border border-white/[0.07] bg-[#111319] px-3 py-1.5 text-[12px] leading-snug text-[#D6DCE8]">
                        <div className="max-h-20 min-w-0 flex-1 overflow-y-auto">
                          <span className="mr-1.5 font-semibold text-sky-300">
                            {liveTranscripts[liveTranscripts.length - 1].role === "user"
                              ? "You:"
                              : "Sparky:"}
                          </span>
                          <span>{liveTranscripts[liveTranscripts.length - 1].text}</span>
                        </div>
                        {liveTranscripts[liveTranscripts.length - 1].role === "user" &&
                          liveTranscripts[liveTranscripts.length - 1].text.trim() && (
                            <button
                              type="button"
                              onClick={() => {
                                const text = liveTranscripts[liveTranscripts.length - 1].text.trim();
                                if (text) void handleSendBtwToMain(text);
                              }}
                              className="shrink-0 rounded-md border border-sky-400/35 bg-sky-500/20 px-2 py-0.5 text-[11px] font-medium text-sky-100 hover:bg-sky-500/30"
                            >
                              Send to chat
                            </button>
                          )}
                      </div>
                    )}
                  </div>
                ) : voiceListening ? (
                  <div className="flex items-center justify-between gap-2 rounded-xl border border-emerald-500/35 bg-emerald-500/10 px-3 py-2 text-[12px] text-emerald-100">
                    <span className="truncate">
                      {voiceInterimText || "Listening via local voice…"}
                    </span>
                    <button
                      type="button"
                      onClick={handleCancelSparkyListening}
                      className="shrink-0 rounded-md border border-emerald-400/35 bg-emerald-500/20 px-2 py-0.5 text-[11px] font-medium text-emerald-100 hover:bg-emerald-500/30"
                    >
                      Cancel
                    </button>
                  </div>
                ) : undefined
              }
            />
          )}
          {activeView === "sparky" && (
            <SparkyControlCenterView
              snapshot={snapshot}
              radar={sparkyRadar}
              sparkyThread={sparkyThread}
              activeThreadId={selectedThreadId}
              sparkyModel={resolvedSparkyModel}
              availableModels={sparkySelectableModels}
              onChangeSparkyModel={handleChangeSparkyModel}
              hasRealModels={sparkySelectableModels.length > 0}
              brainSetupOpen={sparkyBrainSetup.open}
              brainSetupPath={sparkyBrainSetup.path}
              onSetBrainSetup={handleSetSparkyBrainSetup}
              onOpenExternalUrl={openExternalUrl}
              onConnectAndSwitchSparky={handleConnectAndSwitchSparky}
              onOpenConnectorsView={() => navigateView("connectors")}
              onSpeakGuidance={handleSpeakSparkyGuidance}
              floatingVisible={sparkyFloatingVisible}
              onToggleFloating={handleToggleSparkyFloating}
              onResetPosition={handleResetSparkyPosition}
              onJumpToThread={handleJumpFromSparky}
              onOpenSwarmBoard={() => navigateView("swarm")}
              onResolveApproval={handleApprovalRespond}
              onSendSparkyPrompt={handleSendSparkyPrompt}
              onCancelSparkyTurn={handleCancelTurn}
              onSendToActiveChat={handleSendBtwToMain}
              projectLocations={sparkyProjects}
              onDispatchTask={async ({ title, instructions, projectFolder, model }) => {
                const created = await runRpcAction("thread/create", {
                  title,
                  workspace_dir: projectFolder || activeWorkspacePath || undefined,
                  ...(model ? { model } : {}),
                });
                const tid =
                  (created?.result as { thread?: { thread_id?: string } } | undefined)?.thread
                    ?.thread_id ?? "";
                if (!tid) {
                  showToast("Could not launch task — check your model/connector in Settings.", true);
                  return;
                }
                await runRpcAction("turn/start", {
                  thread_id: tid,
                  input: instructions,
                  ...(model ? { model } : {}),
                });
                showToast(`Launched "${title}"`);
              }}
            />
          )}
          {activeView === "swarm" && (
            <SwarmBoardView
              snapshot={snapshot}
              activeSession={activeSession}
              onRunSwarm={(objective) => handleRunSwarm(objective, activeSession?.session.id ?? null)}
            />
          )}
          {activeView === "diffs" && (
            <DiffsView
              diffs={snapshot.diffs}
              planMarkdown={snapshot.plan_markdown}
              activeSession={activeSession}
              workspacePath={activeWorkspacePath}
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
              onRefreshMcp={() =>
                runRpcAction("mcp/list", { include_disabled: true }, "MCP servers refreshed").then(
                  () => {},
                )
              }
              onConfigureConnector={handleConfigureConnector}
              onLogoutConnector={handleLogoutConnector}
              onSwitchAccount={handleSwitchAccount}
              onStartOAuth={handleStartOAuth}
              onUpdateCli={(provider) =>
                runRpcAction("connector/update_cli", { provider }, "CLI package updated").then(
                  () => {},
                )
              }
              onAddMcp={handleAddMcp}
              onRemoveMcp={handleRemoveMcp}
              onToggleMcp={handleToggleMcp}
            />
          )}
          {activeView === "settings" && (
            <SettingsView
              settings={appSettings}
              availableModels={effectiveAvailableModels}
              favoriteModels={modelPrefs.favorites}
              hiddenModels={effectiveHiddenModels}
              onToggleFavoriteModel={handleToggleFavoriteModel}
              onToggleHiddenModel={handleToggleHiddenModel}
              onShowAllModels={handleShowAllModels}
              initialCategory={settingsCategory}
              initialCategorySeq={settingsCategorySeq}
              onUpdateSetting={handleUpdateSetting}
              onResetSettings={handleResetSettings}
              onRefreshCategory={handleRefreshSettingsCategory}
              appearancePrefs={appearancePrefs}
              onAppearanceChange={handleAppearanceChange}
              adhdPrefs={adhdPrefs}
              onAdhdPrefsChange={handleAdhdPrefsChange}
              browserPrefs={browserPrefs}
              onBrowserPrefsChange={handleBrowserPrefsChange}
              onOpenBrowserView={() => navigateView("browser")}
              onBackToChat={() => navigateView("chat")}
              workspace={snapshot.workspace}
              onWorktreeSummaryChange={setWorktreeSummary}
              onAskInstructionInChat={async (prompt) => {
                navigateView("chat");
                await handleSendBtwToMain(prompt);
              }}
              onAskInstructionSparky={async (prompt) => {
                setSparkyDrawerOpen(true);
                await handleSendSparkyPrompt(prompt);
              }}
              onReplayOnboarding={() => {
                resetOnboardingState();
                setOnboardingOpen(true);
              }}
              onNotify={showToast}
              sections={{
                sparky: (
                  <SparkySettingsPanel
                    voicePrefs={voicePrefs}
                    availableVoices={availableVoices}
                    voiceStatus={voiceStatus}
                    voiceSpeaking={voiceSpeaking}
                    voiceListening={voiceListening}
                    voicePackInstalling={voicePackInstalling}
                    voicePackProgress={voicePackProgress}
                    sparkyModel={resolvedSparkyModel}
                    availableModels={sparkySelectableModels}
                    personaFiles={sparkyPersonaFiles}
                    onChangeSparkyModel={(model) => handleChangeSparkyModel(model, false)}
                    onUpdateVoicePrefs={handleUpdateVoicePrefs}
                    onTestVoice={handleTestSparkyVoice}
                    onPreviewVoice={handlePreviewVoice}
                    onToggleListening={handlePrimarySparkyMic}
                    onInstallVoicePack={handleInstallVoicePack}
                    onInstallPiperVoice={handleInstallPiperVoice}
                    onSavePersonaFile={handleSaveSparkyPersonaFile}
                    onResetPersonaFile={handleResetSparkyPersonaFile}
                    projectLocations={sparkyProjects}
                    onAddProjectLocation={handleAddSparkyProjectLocation}
                    onRemoveProjectLocation={handleRemoveSparkyProjectLocation}
                  />
                ),
                connectors: (
                  <ConnectorsView
                    connectors={snapshot.connectors}
                    mcpServers={snapshot.mcp_servers}
                    onRefreshConnectors={handleRefreshConnectorsWithToast}
                    onRefreshMcp={() => runRpcAction("mcp/list", { include_disabled: true }, "MCP servers refreshed").then(() => {})}
                    onConfigureConnector={handleConfigureConnector}
                    onLogoutConnector={handleLogoutConnector}
                    onSwitchAccount={handleSwitchAccount}
                    onStartOAuth={handleStartOAuth}
                    onUpdateCli={(provider) =>
                      runRpcAction("connector/update_cli", { provider }, "CLI package updated").then(
                        () => {},
                      )
                    }
                    onAddMcp={handleAddMcp}
                    onRemoveMcp={handleRemoveMcp}
                    onToggleMcp={handleToggleMcp}
                  />
                ),
                hooks: (
                  <HooksSettingsPanel
                    hooks={hooks}
                    workspacePath={activeWorkspacePath}
                    onRefreshHooks={handleRefreshHooks}
                    onSaveHook={handleSaveHook}
                    onImportHooks={handleImportHooks}
                    onToggleHook={handleToggleHook}
                    onDeleteHook={handleDeleteHook}
                    onNotify={showToast}
                  />
                ),
                memory: (
                  <MemoryView
                    workspacePath={snapshot.workspace}
                    projectId={selectedProjectId}
                    initialSelectedNoteId={selectedMemoryNoteId}
                    onListMemory={handleListMemory}
                    onSearchMemory={handleSearchMemory}
                    onSaveMemory={handleSaveMemory}
                    onDeleteMemory={handleDeleteMemory}
                    onPinMemory={handlePinMemory}
                    onFetchGraph={handleFetchGraph}
                    onAskBrain={handleAskBrain}
                    onOrganize={handleOrganizeMemory}
                    onIngestVoice={handleIngestVoice}
                    onPullIntoThread={handlePullNoteIntoThread}
                    onOpenSourceThread={(tid) => {
                      setSelectedThreadId(tid);
                      navigateView("chat");
                    }}
                    onNotify={showToast}
                  />
                ),
                plugins: (
                  <PluginsView harnessConnected={snapshot.harness_connected} onSyncRegistry={handleSyncPluginRegistry} onListAvailable={handleListAvailablePlugins} onListInstalled={handleListInstalledPlugins} onInstallPlugin={handleInstallPlugin} onUninstallPlugin={handleUninstallPlugin} onSetPluginEnabled={handleSetPluginEnabled} />
                ),
                diffs: (
                  <div className="flex h-full w-full flex-col">
                    <DiffsView diffs={snapshot.diffs} planMarkdown={snapshot.plan_markdown} activeSession={activeSession} workspacePath={activeWorkspacePath} />
                    <ApprovalsView approvals={snapshot.pending_approvals} onRespond={handleApprovalRespond} />
                  </div>
                ),
                archive: (
                  <ArchiveSettingsPanel
                    snapshot={snapshot}
                    entityMetaStore={entityMetaStore}
                    onEntityMetaChange={setEntityMetaStore}
                    onOpenThread={(tid) => {
                      setSelectedThreadId(tid);
                      navigateView("chat");
                    }}
                    onOpenProject={(pid) => {
                      setSelectedProjectId(pid);
                      const proj = uniqueProjects.find((p) => p.project.id === pid);
                      if (proj?.sessions[0]) setSelectedSessionId(proj.sessions[0].session.id);
                      navigateView("chat");
                    }}
                    onImportChat={handleImportExternalChat}
                    onNotify={showToast}
                  />
                ),
                updates: (
                  <UpdatesSettingsPanel
                    currentVersion={updaterCurrentVersion}
                    preferences={updaterPrefs}
                    lastCheck={updaterLastCheck}
                    progress={updaterProgress}
                    checking={updaterChecking}
                    installing={updaterInstalling}
                    activeTurns={hasAnyActiveTurn}
                    onCheckNow={() => handleCheckUpdates(true)}
                    onInstallNow={handleInstallUpdate}
                    onUpdatePreferences={handleUpdateUpdaterPrefs}
                    onOpenReleaseUrl={(url) => void openExternalUrl(url)}
                  />
                ),
              }}
              updateAvailable={updatePillVisible}
            />
          )}
          {activeView === "memory" && (
            <MemoryView
              workspacePath={snapshot.workspace}
              projectId={selectedProjectId}
              initialSelectedNoteId={selectedMemoryNoteId}
              onListMemory={handleListMemory}
              onSearchMemory={handleSearchMemory}
              onSaveMemory={handleSaveMemory}
              onDeleteMemory={handleDeleteMemory}
              onPinMemory={handlePinMemory}
              onFetchGraph={handleFetchGraph}
              onAskBrain={handleAskBrain}
              onOrganize={handleOrganizeMemory}
              onIngestVoice={handleIngestVoice}
              onPullIntoThread={handlePullNoteIntoThread}
              onOpenSourceThread={(tid) => {
                setSelectedThreadId(tid);
                navigateView("chat");
              }}
              onNotify={showToast}
            />
          )}
          {activeView === "browser" && (
            <BrowserView
              tabs={browserTabs}
              activeTabId={activeBrowserTabId}
              defaultHomeUrl={browserPrefs.homeUrl}
              maxOpenTabs={browserPrefs.maxOpenTabs}
              muteNewTabsByDefault={browserPrefs.muteNewTabs}
              muteShortcutEnabled={activeView === "browser"}
              onChangeTabs={handleChangeBrowserTabs}
              onNotify={showToast}
            />
          )}
          {activeView === "plugins" && (
            <PluginsView
              harnessConnected={snapshot.harness_connected}
              onSyncRegistry={handleSyncPluginRegistry}
              onListAvailable={handleListAvailablePlugins}
              onListInstalled={handleListInstalledPlugins}
              onInstallPlugin={handleInstallPlugin}
              onUninstallPlugin={handleUninstallPlugin}
              onSetPluginEnabled={handleSetPluginEnabled}
            />
          )}
        </main>
      </div>

      <InspectorDrawer
        open={inspectorOpen}
        activeTab={inspectorTab}
        snapshot={snapshot}
        activeSession={activeSession}
        workspacePath={activeWorkspacePath}
        diffCount={liveDiffCount}
        selectedDiffFile={selectedDiffFile}
        selectedDiffFileSeq={selectedDiffFileSeq}
        onChangeTab={setInspectorTab}
        onDiffCountChange={setLiveDiffCount}
        onNotify={showToast}
        onClose={() => setInspectorOpen(false)}
      />

      <BtwSideChatDrawer
        open={btwOpen}
        mainThread={activeThread}
        btwThread={activeBtwThread}
        activeModel={btwEffectiveModel}
        hasRealModels={availableModels.length > 0}
        onSendBtwPrompt={handleSendBtwPrompt}
        onCancelBtwTurn={handleCancelTurn}
        onSendToMainChat={handleSendBtwToMain}
        onClose={() => setBtwOpen(false)}
      />

      <SparkyDrawer
        open={sparkyDrawerOpen}
        radar={sparkyRadar}
        sparkyThread={sparkyThread}
        activeThreadId={selectedThreadId}
        sparkyModel={resolvedSparkyModel}
        availableModels={sparkySelectableModels}
        onChangeSparkyModel={handleChangeSparkyModel}
        hasRealModels={sparkySelectableModels.length > 0}
        brainSetupOpen={sparkyBrainSetup.open}
        brainSetupPath={sparkyBrainSetup.path}
        onSetBrainSetup={handleSetSparkyBrainSetup}
        onOpenExternalUrl={openExternalUrl}
        onConnectAndSwitchSparky={handleConnectAndSwitchSparky}
        onOpenConnectorsView={() => {
          setSparkyDrawerOpen(false);
          navigateView("connectors");
        }}
        onSpeakGuidance={handleSpeakSparkyGuidance}
        floatingVisible={sparkyFloatingVisible}
        onToggleFloating={handleToggleSparkyFloating}
        onResetPosition={handleResetSparkyPosition}
        onJumpToThread={handleJumpFromSparky}
        onDismissError={handleDismissSparkyError}
        onDismissAllErrors={handleDismissAllSparkyErrors}
        onResolveApproval={handleApprovalRespond}
        onSendSparkyPrompt={handleSendSparkyPrompt}
        onCancelSparkyTurn={handleCancelTurn}
        onSendToActiveChat={handleSendBtwToMain}
        worktreeSummary={worktreeSummary}
        onOpenWorktreeLogger={handleOpenWorktreeLogger}
        onOpenControlCenter={() => {
          setSparkyDrawerOpen(false);
          navigateView("sparky");
        }}
        onOpenSparkySettings={() => {
          setSparkyDrawerOpen(false);
          setSettingsCategory("sparky");
          setSettingsCategorySeq((n) => n + 1);
          navigateView("settings");
        }}
        onAddProjectLocation={handleAddSparkyProjectLocation}
        projectLocationCount={sparkyProjects.length}
        recentFinishedBriefings={recentFinishedBriefings}
        onDismissFinishedBriefing={handleDismissFinishedBriefing}
        onNewSparkyChat={() => void handleNewSparkyChat()}
        onSpeakMessage={handleSpeakSingleMessage}
        liveCallActive={liveCallActive}
        liveCallState={liveCallState}
        liveCallEngineLabel={liveCallEngineLabel}
        liveCallVoiceLabel={liveCallVoiceLabel}
        liveInputLevel={liveInputLevel}
        liveOutputLevel={liveOutputLevel}
        liveMicMuted={liveMicMuted}
        liveTranscripts={liveTranscripts}
        liveToolProgress={liveToolProgress}
        onToggleLiveCall={() => void handleToggleLiveCall()}
        onToggleLiveMicMute={handleToggleLiveMicMute}
        voicePrefs={voicePrefs}
        availableVoices={availableVoices}
        voiceSpeaking={voiceSpeaking}
        voiceListening={voiceListening}
        voiceInterimText={voiceInterimText}
        voiceLevel={voiceLevel}
        voiceStatus={voiceStatus}
        voicePackInstalling={voicePackInstalling}
        voicePackProgress={voicePackProgress}
        onInstallVoicePack={handleInstallVoicePack}
        onUpdateVoicePrefs={handleUpdateVoicePrefs}
        onToggleListening={handlePrimarySparkyMic}
        onCancelListening={handleCancelSparkyListening}
        onStopSpeaking={handleStopSparkySpeaking}
        onTestVoice={handleTestSparkyVoice}
        antigravitySessions={antigravitySessions}
        inboxMessages={sparkyInboxMessages}
        personaFiles={sparkyPersonaFiles}
        onSavePersonaFile={handleSaveSparkyPersonaFile}
        onResetPersonaFile={handleResetSparkyPersonaFile}
        onClose={() => setSparkyDrawerOpen(false)}
      />

      <SparkyCompanion
        visible={sparkyFloatingVisible}
        resetSignal={sparkyResetSignal}
        radar={sparkyRadar}
        speechBubble={sparkySpeechBubble}
        onDismissBubble={() => setSparkySpeechBubble(null)}
        onClickBubble={handleJumpFromSparky}
        onOpenDrawer={handleOpenSparkyDrawer}
        onHide={handleToggleSparkyFloating}
        voiceSpeaking={voiceSpeaking}
        voiceListening={voiceListening}
        onToggleListening={handlePrimarySparkyMic}
        onStopSpeaking={handleStopSparkySpeaking}
      />

      {rewindConflict && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-sm"
          onClick={() => setRewindConflict(null)}
        >
          <div
            className="w-full max-w-lg overflow-hidden rounded-xl border border-amber-500/35 bg-[#141720] shadow-2xl"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="flex items-center justify-between border-b border-white/[0.07] px-4 py-3">
              <div className="flex items-center gap-2 text-sm font-semibold text-amber-200">
                <RotateCcw className="h-4 w-4 text-amber-300" />
                <span>Dirty Workspace Conflict on Rewind</span>
              </div>
              <button
                type="button"
                onClick={() => setRewindConflict(null)}
                className="rounded p-1 text-slate-400 hover:bg-white/[0.08] hover:text-white"
              >
                <X className="h-4 w-4" />
              </button>
            </div>
            <div className="space-y-3 p-4 text-xs">
              <p className="text-slate-300">{rewindConflict.message}</p>
              {rewindConflict.conflictingFiles.length > 0 && (
                <div className="max-h-40 overflow-y-auto rounded-lg border border-white/[0.08] bg-[#0b0c10] p-2.5 font-mono text-[11px] text-amber-200">
                  {rewindConflict.conflictingFiles.map((file) => (
                    <div key={file} className="truncate">
                      {file}
                    </div>
                  ))}
                </div>
              )}
              <p className="text-slate-400">
                Retrying with <span className="font-mono text-amber-200">force: true</span> will
                overwrite these local workspace changes to restore frame #{rewindConflict.frameId}.
              </p>
            </div>
            <div className="flex justify-end gap-2 border-t border-white/[0.07] bg-[#101218] px-4 py-3">
              <button
                type="button"
                onClick={() => setRewindConflict(null)}
                className="rounded-lg border border-white/[0.1] px-3 py-1.5 text-xs text-slate-300 hover:bg-[#1b1f2b]"
              >
                Cancel
              </button>
              <button
                type="button"
                onClick={() =>
                  void handleRewindThread(rewindConflict.threadId, rewindConflict.frameId, true)
                }
                className="rounded-lg bg-amber-500 px-3.5 py-1.5 text-xs font-semibold text-slate-950 hover:bg-amber-400"
              >
                Force Rewind (Overwrite)
              </button>
            </div>
          </div>
        </div>
      )}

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
        onCreateThread={handleOpenNewConversationModal}
        onOpenBtw={(prompt) => void handleOpenBtw(prompt)}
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

      <NewConversationModal
        open={newConvOpen}
        projects={snapshot.hierarchy?.projects ?? []}
        defaultProjectId={selectedProjectId}
        defaultWorkspace={snapshot.workspace}
        onClose={() => setNewConvOpen(false)}
        onSubmit={handleConfirmNewConversation}
      />

      <FirstRunOnboardingModal
        open={onboardingOpen && !splashMounted}
        connectors={snapshot.connectors}
        sparkyModel={resolvedSparkyModel}
        availableSparkyModels={sparkySelectableModels}
        onChangeSparkyModel={handleChangeSparkyModel}
        sparkyFloatingVisible={sparkyFloatingVisible}
        onToggleSparkyFloating={handleToggleSparkyFloating}
        onRefreshConnectors={handleRefreshConnectors}
        onConfigureConnector={handleConfigureConnector}
        onStartOAuth={handleStartOAuth}
        onComplete={({ skipped, destinationView, greetFromSparky }) => {
          markOnboardingCompleted(skipped);
          setOnboardingOpen(false);
          navigateView(destinationView);
          if (greetFromSparky) {
            setSparkySpeechBubble({
              id: `sparky-welcome-${Date.now()}`,
              text: "Welcome to DarkHorse! Click me anytime to check on your chats or get a quick briefing.",
              threadId: null,
            });
          }
        }}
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
        <button
          type="button"
          role="status"
          onClick={() => setToast(null)}
          title="Click to dismiss"
          className={`fixed top-14 left-1/2 z-50 -translate-x-1/2 max-w-md cursor-pointer rounded-xl border px-4 py-2 text-[12.5px] shadow-xl transition hover:opacity-90 ${
            toast.isError
              ? "border-rose-500/45 bg-[#24191c] text-rose-200"
              : "border-[#343A46] bg-[#1C1F27] text-[#ECEEF2]"
          }`}
        >
          {toast.message}
        </button>
      )}
      </div>
    </div>
  );
}
