import { useEffect, useRef, useState } from "react";
import {
  Archive,
  ArchiveRestore,
  Check,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  CornerDownRight,
  Eye,
  EyeOff,
  Folder,
  FolderOpen,
  FolderPlus,
  MessageSquare,
  PanelLeftClose,
  Pencil,
  Pin,
  Plus,
  RotateCcw,
  Search,
  Settings,
  SlidersHorizontal,
  X,
} from "lucide-react";
import { SparkyAvatar } from "./SparkyAvatar";
import { isInternalHelperThread, type SparkyRadarSummary } from "../lib/sparkyMonitor";
import {
  ENTITY_COLORS,
  ENTITY_ICONS,
  getEntityColorDef,
  getEntityIconDef,
  loadEntityMetaStore,
  setEntityMeta,
  type EntityColor,
  type EntityIcon,
  type EntityMeta,
  type EntityMetaKind,
  type EntityMetaStore,
} from "../lib/entityMeta";
import { deduplicateProjects, folderBasename } from "./NewThreadModal";
import {
  buildThreadMarkdown,
  SidebarContextMenu,
  type SidebarContextMenuState,
} from "./SidebarContextMenu";
import { UsageMeterPopover } from "./UsageMeterPopover";
import { getThreadSessionPath } from "../lib/tauri";
import type { StudioSnapshot, StudioViewId, ThreadView } from "../lib/types";

interface SidebarProps {
  snapshot: StudioSnapshot;
  collapsed: boolean;
  activeView: StudioViewId;
  selectedProjectId: string | null;
  selectedThreadId: string | null;
  showForkTree: boolean;
  browserTabCount: number;
  canGoBack: boolean;
  canGoForward: boolean;
  onGoBack: () => void;
  onGoForward: () => void;
  onToggleCollapse: () => void;
  onSelectProject: (projectId: string) => void;
  onSelectSession: (projectId: string, sessionId: string) => void;
  onSelectThread: (threadId: string) => void;
  onOpenCreateThread: () => void;
  onOpenProjectFolder: () => void;
  onOpenNewProject: () => void;
  onNewThreadInProject: (projectId: string) => void;
  onNewConversationInProject: (projectId: string) => void;
  onNavigateView: (view: StudioViewId) => void;
  onSearchThreads?: () => void;
  onRefreshConnectors?: () => Promise<void>;
  entityMetaStore?: EntityMetaStore;
  onEntityMetaChange?: (store: EntityMetaStore) => void;
  sparkyRadar?: SparkyRadarSummary;
  sparkyFloatingVisible?: boolean;
  onOpenSparkyControlCenter?: () => void;
  onToggleSparkyFloating?: () => void;
  onResetSparkyPosition?: () => void;
  onToggleForkTree?: () => void;
  onForkThread?: (threadId: string, frameId: string) => Promise<void> | void;
  onNotify?: (message: string, isError?: boolean) => void;
}

type SidebarGroupBy = "project" | "status" | "none";
type SidebarSortBy = "manual" | "recent" | "alpha";

interface SidebarViewPrefs {
  groupBy: SidebarGroupBy;
  sortBy: SidebarSortBy;
  archivedOnly: boolean;
  projectsOpen: boolean;
}

const SIDEBAR_PREFS_KEY = "darkhorse.sidebar.prefs.v1";

function loadSidebarViewPrefs(): SidebarViewPrefs {
  const defaults: SidebarViewPrefs = {
    groupBy: "project",
    sortBy: "manual",
    archivedOnly: false,
    projectsOpen: true,
  };
  if (typeof window === "undefined" || !window.localStorage) return defaults;
  try {
    const raw = window.localStorage.getItem(SIDEBAR_PREFS_KEY);
    if (!raw) return defaults;
    const p = JSON.parse(raw) as Partial<SidebarViewPrefs>;
    return {
      groupBy: p.groupBy === "project" || p.groupBy === "status" || p.groupBy === "none" ? p.groupBy : "project",
      sortBy: p.sortBy === "manual" || p.sortBy === "recent" || p.sortBy === "alpha" ? p.sortBy : "manual",
      archivedOnly: Boolean(p.archivedOnly),
      projectsOpen: typeof p.projectsOpen === "boolean" ? p.projectsOpen : true,
    };
  } catch {
    return defaults;
  }
}

function saveSidebarViewPrefs(prefs: SidebarViewPrefs): void {
  if (typeof window === "undefined" || !window.localStorage) return;
  try {
    window.localStorage.setItem(SIDEBAR_PREFS_KEY, JSON.stringify(prefs));
  } catch {
    void 0;
  }
}

const GROUP_BY_LABELS: Record<SidebarGroupBy, string> = {
  project: "Project",
  status: "Status",
  none: "None",
};

const SORT_BY_LABELS: Record<SidebarSortBy, string> = {
  manual: "Manual Order",
  recent: "Recent Activity",
  alpha: "Alphabetical",
};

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
  return "Untitled";
}

interface ThreadTreeEntry<T> {
  item: T;
  id: string;
  parentId: string | null;
  depth: number;
}

function flattenThreadTree<T>(
  items: T[],
  getId: (item: T) => string,
  getParentId: (item: T) => string | null | undefined,
  enableTree: boolean,
): ThreadTreeEntry<T>[] {
  if (!enableTree) {
    return items.map((item) => ({
      item,
      id: getId(item),
      parentId: getParentId(item) ?? null,
      depth: 0,
    }));
  }
  const byId = new Map<string, T>();
  for (const item of items) {
    byId.set(getId(item), item);
  }
  const childrenMap = new Map<string, T[]>();
  const roots: T[] = [];
  for (const item of items) {
    const id = getId(item);
    const parentId = getParentId(item) ?? null;
    if (parentId && parentId !== id && byId.has(parentId)) {
      const list = childrenMap.get(parentId) ?? [];
      list.push(item);
      childrenMap.set(parentId, list);
    } else {
      roots.push(item);
    }
  }
  const out: ThreadTreeEntry<T>[] = [];
  const visited = new Set<string>();
  const walk = (item: T, depth: number) => {
    const id = getId(item);
    if (visited.has(id)) return;
    visited.add(id);
    out.push({ item, id, parentId: getParentId(item) ?? null, depth });
    const children = childrenMap.get(id) ?? [];
    for (const child of children) {
      walk(child, Math.min(depth + 1, 4));
    }
  };
  for (const root of roots) {
    walk(root, 0);
  }
  for (const item of items) {
    if (!visited.has(getId(item))) {
      walk(item, 0);
    }
  }
  return out;
}

interface CustomizeTarget {
  kind: EntityMetaKind;
  id: string;
  fallbackName: string;
}

function EntityMetaPopover({
  target,
  store,
  onApply,
  onClose,
}: {
  target: CustomizeTarget;
  store: EntityMetaStore;
  onApply: (store: EntityMetaStore) => void;
  onClose: () => void;
}) {
  const existing = target.kind === "project" ? store.projects[target.id] : store.threads[target.id];
  const [draftName, setDraftName] = useState(existing?.customName?.trim() ?? "");
  const [draftColor, setDraftColor] = useState<EntityColor>(existing?.color ?? "default");
  const [draftIcon, setDraftIcon] = useState<EntityIcon | undefined>(existing?.icon);
  const inputRef = useRef<HTMLInputElement | null>(null);
  const rootRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    inputRef.current?.focus();
    inputRef.current?.select();
  }, []);

  const applyMeta = (meta: EntityMeta) => {
    const next = setEntityMeta(target.kind, target.id, meta);
    onApply(next);
  };

  const saveDraft = () => {
    const trimmed = draftName.trim();
    applyMeta({
      ...(trimmed ? { customName: trimmed } : {}),
      ...(draftColor && draftColor !== "default" ? { color: draftColor } : {}),
      ...(draftIcon ? { icon: draftIcon } : {}),
    });
  };

  const saveAndClose = () => {
    saveDraft();
    onClose();
  };

  useEffect(() => {
    const onPointerDown = (event: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(event.target as Node)) {
        saveDraft();
        onClose();
      }
    };
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") onClose();
    };
    document.addEventListener("mousedown", onPointerDown);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onPointerDown);
      document.removeEventListener("keydown", onKey);
    };
  });

  const pickColor = (color: EntityColor) => {
    setDraftColor(color);
  };

  const pickIcon = (icon: EntityIcon) => {
    setDraftIcon((current) => (current === icon ? undefined : icon));
  };

  const resetAll = () => {
    setDraftName("");
    setDraftColor("default");
    setDraftIcon(undefined);
    applyMeta({});
    onClose();
  };

  return (
    <div
      ref={rootRef}
      role="dialog"
      aria-label={`Customize ${target.kind === "project" ? "project" : "thread"}`}
      className="absolute right-0 top-full z-30 mt-1 w-[228px] rounded-xl border border-[#2D313A] bg-[#202329] p-2.5 shadow-2xl shadow-black/50"
      onContextMenu={(e) => e.preventDefault()}
    >
      <div className="mb-2 flex items-center justify-between">
        <span className="truncate text-[11px] font-semibold tracking-wide text-[#9AA2B1] uppercase">
          {target.kind === "project" ? "Project" : "Thread"}
        </span>
        <button type="button" onClick={onClose} title="Close" className="rounded p-0.5 text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]">
          <X className="h-3.5 w-3.5" />
        </button>
      </div>
      <input
        ref={inputRef}
        type="text"
        value={draftName}
        onChange={(e) => setDraftName(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            saveAndClose();
          }
          if (e.key === "Escape") {
            e.preventDefault();
            e.stopPropagation();
            setDraftName(existing?.customName?.trim() ?? "");
            onClose();
          }
        }}
        placeholder={target.fallbackName}
        aria-label={target.kind === "project" ? "Project name" : "Thread name"}
        className="w-full rounded-lg border border-[#2D313A] bg-[#141518] px-2.5 py-1.5 text-[13px] text-[#ECEEF2] outline-none placeholder:text-[#687080] focus:border-[#4B5565]"
      />
      <div className="mt-2.5">
        <div className="mb-1.5 text-[11px] text-[#687080]">Color</div>
        <div className="flex flex-wrap items-center gap-1.5">
          {ENTITY_COLORS.map((color) => (
            <button
              key={color.id}
              type="button"
              title={color.label}
              aria-label={`Color ${color.label}`}
              aria-pressed={draftColor === color.id}
              onClick={() => pickColor(color.id)}
              className={`flex h-5 w-5 items-center justify-center rounded-full border transition ${draftColor === color.id ? "border-white/80 ring-2 ring-white/25" : "border-white/10 hover:border-white/40"}`}
              style={{ backgroundColor: color.hex }}
            >
              {draftColor === color.id && <Check className="h-3 w-3 text-white drop-shadow" />}
            </button>
          ))}
        </div>
      </div>
      <div className="mt-2.5">
        <div className="mb-1.5 text-[11px] text-[#687080]">Icon</div>
        <div className="grid grid-cols-6 gap-1">
          {ENTITY_ICONS.map(({ id, label, Icon }) => (
            <button
              key={id}
              type="button"
              title={label}
              aria-label={`Icon ${label}`}
              aria-pressed={draftIcon === id}
              onClick={() => pickIcon(id)}
              className={`flex h-7 items-center justify-center rounded-lg border transition ${draftIcon === id ? "border-indigo-400/60 bg-indigo-500/15 text-indigo-200" : "border-[#2D313A] bg-[#191B1F] text-[#9AA2B1] hover:bg-[#262A32] hover:text-[#ECEEF2]"}`}
            >
              <Icon className="h-4 w-4" />
            </button>
          ))}
        </div>
      </div>
      <div className="mt-2.5 flex w-full items-center justify-between gap-2">
        <button
          type="button"
          onClick={resetAll}
          className="inline-flex items-center gap-1.5 rounded-lg border border-[#2D313A] bg-[#191B1F] px-2.5 py-1.5 text-[12px] text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
        >
          <RotateCcw className="h-3.5 w-3.5" />
          <span>Reset</span>
        </button>
        <button
          type="button"
          onClick={saveAndClose}
          className="inline-flex items-center gap-1.5 rounded-lg bg-[#ECEEF2] px-2.5 py-1.5 text-[12px] font-semibold text-[#141518] transition hover:bg-white"
        >
          <Check className="h-3.5 w-3.5" />
          <span>Save</span>
        </button>
      </div>
    </div>
  );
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

export function Sidebar({
  snapshot,
  collapsed,
  activeView,
  selectedProjectId,
  selectedThreadId,
  showForkTree,
  browserTabCount: _browserTabCount,
  canGoBack,
  canGoForward,
  onGoBack,
  onGoForward,
  onToggleCollapse,
  onSelectProject,
  onSelectSession,
  onSelectThread,
  onOpenCreateThread,
  onOpenNewProject,
  onNewThreadInProject,
  onNewConversationInProject,
  onNavigateView,
  onSearchThreads,
  onRefreshConnectors,
  entityMetaStore,
  onEntityMetaChange,
  sparkyRadar,
  sparkyFloatingVisible = true,
  onOpenSparkyControlCenter,
  onToggleSparkyFloating,
  onResetSparkyPosition,
  onToggleForkTree,
  onForkThread,
  onNotify,
}: SidebarProps) {
  const [expandedProjects, setExpandedProjects] = useState<Record<string, boolean>>({});
  const [customizeTarget, setCustomizeTarget] = useState<CustomizeTarget | null>(null);
  const [contextMenu, setContextMenu] = useState<SidebarContextMenuState | null>(null);
  const [internalMetaStore, setInternalMetaStore] = useState<EntityMetaStore>(
    () => entityMetaStore ?? loadEntityMetaStore(),
  );
  const [viewPrefs, setViewPrefs] = useState<SidebarViewPrefs>(() => loadSidebarViewPrefs());
  const [controlsOpen, setControlsOpen] = useState(false);
  const [controlsSubmenu, setControlsSubmenu] = useState<"group" | "sort" | null>(null);
  const [advancedOpen, setAdvancedOpen] = useState(false);
  const controlsRef = useRef<HTMLDivElement | null>(null);

  const updateViewPrefs = (patch: Partial<SidebarViewPrefs>) => {
    setViewPrefs((prev) => {
      const next = { ...prev, ...patch };
      saveSidebarViewPrefs(next);
      return next;
    });
  };

  useEffect(() => {
    if (!controlsOpen) return;
    const onPointerDown = (event: MouseEvent) => {
      if (controlsRef.current && !controlsRef.current.contains(event.target as Node)) {
        setControlsOpen(false);
        setControlsSubmenu(null);
      }
    };
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        setControlsOpen(false);
        setControlsSubmenu(null);
      }
    };
    document.addEventListener("mousedown", onPointerDown);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onPointerDown);
      document.removeEventListener("keydown", onKey);
    };
  }, [controlsOpen]);

  const metaStore = entityMetaStore ?? internalMetaStore;
  const applyMetaStore = (store: EntityMetaStore) => {
    if (!entityMetaStore) setInternalMetaStore(store);
    onEntityMetaChange?.(store);
  };

  const archiveEntity = (kind: EntityMetaKind, id: string) => {
    const existing =
      kind === "project" ? metaStore.projects[id] : metaStore.threads[id];
    const next = setEntityMeta(kind, id, {
      ...existing,
      archived: true,
      archivedAt: new Date().toISOString(),
      restoredHighlight: false,
    });
    applyMetaStore(next);
  };

  useEffect(() => {
    if (collapsed) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (!(event.ctrlKey && event.altKey && event.key.toLowerCase() === "a")) return;
      const target = event.target as HTMLElement | null;
      if (
        target &&
        (target.tagName === "INPUT" ||
          target.tagName === "TEXTAREA" ||
          target.isContentEditable)
      ) {
        return;
      }
      if (!selectedThreadId) return;
      event.preventDefault();
      archiveEntity("thread", selectedThreadId);
      onNotify?.("Archived conversation");
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  });

  if (collapsed) {
    return null;
  }

  const allProjects = deduplicateProjects(snapshot.hierarchy?.projects ?? []);
  const projects = allProjects.filter((pv) => {
    const meta = metaStore.projects[pv.project.id];
    if (meta?.deleted) return false;
    const isArchived = Boolean(meta?.archived);
    return viewPrefs.archivedOnly ? isArchived : !isArchived;
  });
  const togglePinEntity = (kind: EntityMetaKind, id: string, label?: string) => {
    const existing =
      kind === "project" ? metaStore.projects[id] : metaStore.threads[id];
    const nextPinned = !existing?.pinned;
    const next = setEntityMeta(kind, id, {
      ...existing,
      pinned: nextPinned,
      pinnedAt: nextPinned ? new Date().toISOString() : undefined,
    });
    applyMetaStore(next);
    if (label) {
      onNotify?.(nextPinned ? `Pinned ${label}` : `Unpinned ${label}`);
    }
  };
  const toggleUnreadThread = (id: string) => {
    const existing = metaStore.threads[id];
    const nextUnread = !existing?.unread;
    const next = setEntityMeta("thread", id, {
      ...existing,
      unread: nextUnread,
    });
    applyMetaStore(next);
  };
  const clearThreadSelectionIndicators = (id: string) => {
    const existing = metaStore.threads[id];
    if (!existing?.unread && !existing?.restoredHighlight) return;
    const next = setEntityMeta("thread", id, {
      ...existing,
      unread: false,
      restoredHighlight: false,
    });
    applyMetaStore(next);
  };
  const deleteEntity = (kind: EntityMetaKind, id: string, label: string) => {
    const existing =
      kind === "project" ? metaStore.projects[id] : metaStore.threads[id];
    const next = setEntityMeta(kind, id, {
      ...existing,
      deleted: true,
      pinned: false,
      pinnedAt: undefined,
    });
    applyMetaStore(next);
    onNotify?.(`Deleted ${label}`);
  };
  const copyToClipboard = (label: string, text: string) => {
    if (!text) {
      onNotify?.(`Nothing to copy for ${label}`, true);
      return;
    }
    if (navigator.clipboard?.writeText) {
      void navigator.clipboard.writeText(text).then(
        () => onNotify?.(`Copied ${label}`),
        () => onNotify?.(`Failed to copy ${label}`, true),
      );
    } else {
      onNotify?.(`Clipboard unavailable`, true);
    }
  };
  const exportThreadMarkdown = (title: string, thread?: ThreadView | null) => {
    const md = buildThreadMarkdown(title, thread);
    const slug =
      title
        .toLowerCase()
        .replace(/[^a-z0-9]+/g, "-")
        .replace(/^-+|-+$/g, "")
        .slice(0, 48) || "conversation";
    const blob = new Blob([md], { type: "text/markdown;charset=utf-8" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = `${slug}.md`;
    document.body.appendChild(a);
    a.click();
    a.remove();
    URL.revokeObjectURL(url);
    onNotify?.(`Exported ${slug}.md`);
  };
  const restoreEntity = (kind: EntityMetaKind, id: string) => {
    const existing =
      kind === "project" ? metaStore.projects[id] : metaStore.threads[id];
    const next = setEntityMeta(kind, id, {
      ...existing,
      archived: false,
      archivedAt: undefined,
      restoredHighlight: true,
    });
    applyMetaStore(next);
  };
  const clearRestoredHighlight = (kind: EntityMetaKind, id: string) => {
    const existing =
      kind === "project" ? metaStore.projects[id] : metaStore.threads[id];
    if (!existing?.restoredHighlight) return;
    const next = setEntityMeta(kind, id, {
      ...existing,
      restoredHighlight: false,
    });
    applyMetaStore(next);
  };
  const isProjectOpen = (id: string) => expandedProjects[id] ?? true;

  const normalizePath = (p?: string | null) =>
    (p ?? "").trim().replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();

  const isHiddenHelper = (title?: string | null) => isInternalHelperThread(title);

  const threadById = new Map(snapshot.threads.map((t) => [t.summary.thread_id, t]));
  const projectThreadIds = new Set<string>();
  const extraThreadsByProject = new Map<string, Array<{ thread: { id: string; title: string; parent_thread_id?: string | null; updated_at: string }; sessionId: string }>>();
  for (const pv of allProjects) {
    for (const sv of pv.sessions) {
      for (const th of sv.threads) {
        projectThreadIds.add(th.id);
      }
    }
  }
  for (const th of snapshot.threads) {
    if (isHiddenHelper(th.summary.title)) continue;
    if (projectThreadIds.has(th.summary.thread_id)) continue;
    const thWs = normalizePath(th.summary.workspace_dir);
    if (!thWs) continue;
    const matched = allProjects.find((pv) => normalizePath(pv.project.workspace_root) === thWs);
    if (matched) {
      projectThreadIds.add(th.summary.thread_id);
      const list = extraThreadsByProject.get(matched.project.id) ?? [];
      list.push({
        thread: {
          id: th.summary.thread_id,
          title: th.summary.title || "Untitled",
          parent_thread_id: th.summary.parent_thread_id ?? null,
          updated_at: th.summary.updated_at,
        },
        sessionId: matched.sessions[0]?.session.id ?? "",
      });
      extraThreadsByProject.set(matched.project.id, list);
    }
  }
  const sortThreadViews = (list: ThreadView[]): ThreadView[] => {
    const compareBase = (a: ThreadView, b: ThreadView): number => {
      const aPinned = Boolean(metaStore.threads[a.summary.thread_id]?.pinned);
      const bPinned = Boolean(metaStore.threads[b.summary.thread_id]?.pinned);
      if (aPinned !== bPinned) return aPinned ? -1 : 1;
      if (viewPrefs.sortBy === "recent") {
        return new Date(b.summary.updated_at).getTime() - new Date(a.summary.updated_at).getTime();
      }
      if (viewPrefs.sortBy === "alpha") {
        const na = metaStore.threads[a.summary.thread_id]?.customName?.trim() || deriveThreadTitle(a);
        const nb = metaStore.threads[b.summary.thread_id]?.customName?.trim() || deriveThreadTitle(b);
        return na.localeCompare(nb);
      }
      return 0;
    };
    return [...list].sort(compareBase);
  };

  const visibleConversations = sortThreadViews(
    snapshot.threads.filter((t) => {
      if (isHiddenHelper(t.summary.title)) return false;
      const meta = metaStore.threads[t.summary.thread_id];
      if (meta?.deleted) return false;
      const isArchived = Boolean(meta?.archived);
      if (viewPrefs.archivedOnly ? !isArchived : isArchived) return false;
      if (viewPrefs.groupBy === "project" && !viewPrefs.archivedOnly) {
        return !projectThreadIds.has(t.summary.thread_id);
      }
      return true;
    }),
  );

  const sortedProjects = [...projects].sort((a, b) => {
    const aPinned = Boolean(metaStore.projects[a.project.id]?.pinned);
    const bPinned = Boolean(metaStore.projects[b.project.id]?.pinned);
    if (aPinned !== bPinned) return aPinned ? -1 : 1;
    if (viewPrefs.sortBy === "alpha") {
      const na =
        metaStore.projects[a.project.id]?.customName?.trim() ||
        folderBasename(a.project.workspace_root || a.project.name);
      const nb =
        metaStore.projects[b.project.id]?.customName?.trim() ||
        folderBasename(b.project.workspace_root || b.project.name);
      return na.localeCompare(nb);
    }
    return 0;
  });

  const pendingApprovalThreadIds = new Set(snapshot.pending_approvals.map((a) => a.thread_id));

  const approvalCount = snapshot.pending_approvals.length;

  const dotClass =
    snapshot.harness_status === "connected"
      ? "bg-emerald-400"
      : snapshot.harness_status === "connecting"
        ? "bg-amber-400"
        : "bg-rose-400";

  return (
    <aside className="flex h-full w-[260px] shrink-0 flex-col border-r border-[#2D313A] bg-[#191B1F]">
      <div className="flex h-[44px] shrink-0 items-center justify-between border-b border-[#2D313A] px-3">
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
        <div className="flex items-center gap-0.5">
          <button
            type="button"
            onClick={onGoBack}
            disabled={!canGoBack}
            title="Back"
            className="rounded-md p-1.5 text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2] disabled:cursor-not-allowed disabled:opacity-35"
          >
            <ChevronLeft className="h-4 w-4" />
          </button>
          <button
            type="button"
            onClick={onGoForward}
            disabled={!canGoForward}
            title="Forward"
            className="rounded-md p-1.5 text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2] disabled:cursor-not-allowed disabled:opacity-35"
          >
            <ChevronRight className="h-4 w-4" />
          </button>
          {onSearchThreads ? (
            <button
              type="button"
              onClick={onSearchThreads}
              title="Search threads (Ctrl+K)"
              className="rounded-md p-1.5 text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
            >
              <Search className="h-4 w-4" />
            </button>
          ) : null}
          <button
            type="button"
            onClick={onToggleCollapse}
            title="Collapse sidebar"
            className="rounded-md p-1.5 text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
          >
            <PanelLeftClose className="h-4 w-4" />
          </button>
        </div>
      </div>

      {onOpenSparkyControlCenter && (
        <div className="border-b border-[#2D313A] px-2.5 py-2">
          <div
            className={`group flex w-full items-center gap-2 rounded-xl border px-2 py-1.5 transition ${
              activeView === "sparky"
                ? "border-sky-500/45 bg-sky-500/15 text-[#ECEEF2]"
                : "border-[#2D313A] bg-[#202329]/80 text-[#ECEEF2] hover:border-sky-500/35 hover:bg-[#262A32]"
            }`}
          >
            <button
              type="button"
              onClick={onOpenSparkyControlCenter}
              title="Open Sparky Master Control Center"
              className="flex min-w-0 flex-1 items-center gap-2 text-left"
            >
              <div className="relative flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border border-[#2D313A] bg-[#16181D]">
                <SparkyAvatar mood={sparkyRadar?.mood ?? "idle"} className="h-7 w-7" />
              </div>
              <div className="min-w-0 flex-1">
                <div className="flex items-center gap-1.5">
                  <span className="text-[13px] font-semibold leading-tight text-[#ECEEF2]">
                    Sparky
                  </span>
                  {sparkyRadar?.badgeText && (
                    <span
                      style={{ backgroundColor: sparkyRadar.badgeColor }}
                      className="inline-flex h-4 min-w-[16px] items-center justify-center rounded-full px-1 text-[10px] font-bold text-white"
                    >
                      {sparkyRadar.badgeText}
                    </span>
                  )}
                </div>
                <div className="truncate text-[11px] text-[#9AA2B1]">
                  {sparkyRadar?.statusLine ?? "Monitoring all chats"}
                </div>
              </div>
            </button>
            {onToggleSparkyFloating && (
              <button
                type="button"
                onClick={onToggleSparkyFloating}
                title={sparkyFloatingVisible ? "Hide floating Sparky" : "Show floating Sparky"}
                aria-label={sparkyFloatingVisible ? "Hide floating Sparky" : "Show floating Sparky"}
                className={`shrink-0 rounded-md p-1 transition ${
                  sparkyFloatingVisible
                    ? "text-sky-300 hover:bg-[#191B1F]"
                    : "text-[#687080] hover:bg-[#191B1F] hover:text-[#ECEEF2]"
                }`}
              >
                {sparkyFloatingVisible ? (
                  <Eye className="h-3.5 w-3.5" />
                ) : (
                  <EyeOff className="h-3.5 w-3.5" />
                )}
              </button>
            )}
          </div>
        </div>
      )}

      <div className="min-h-0 flex-1 overflow-y-auto px-2 py-2.5">
        <div className="relative mb-1.5 flex items-center justify-between px-2">
          <button
            type="button"
            onClick={() => updateViewPrefs({ projectsOpen: !viewPrefs.projectsOpen })}
            className="flex items-center gap-1 text-[12px] font-medium text-[#9AA2B1] transition hover:text-[#ECEEF2]"
          >
            <span>Projects</span>
            {viewPrefs.projectsOpen ? (
              <ChevronDown className="h-3 w-3 text-[#687080]" />
            ) : (
              <ChevronRight className="h-3 w-3 text-[#687080]" />
            )}
            {viewPrefs.archivedOnly && (
              <span className="ml-1 rounded bg-amber-500/15 px-1 py-0.5 text-[10px] text-amber-300">
                Archived
              </span>
            )}
          </button>
          <div className="flex items-center gap-0.5" ref={controlsRef}>
            <button
              type="button"
              onClick={onOpenNewProject}
              title="Open / Create Project"
              className="rounded p-1 text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
            >
              <FolderPlus className="h-3.5 w-3.5" />
            </button>
            <button
              type="button"
              onClick={() => {
                setControlsOpen((prev) => !prev);
                setControlsSubmenu(null);
              }}
              title="Group, sort & filter"
              aria-label="Group, sort and filter"
              aria-expanded={controlsOpen}
              className={`rounded p-1 transition ${
                controlsOpen || viewPrefs.archivedOnly || viewPrefs.groupBy !== "project" || viewPrefs.sortBy !== "manual"
                  ? "bg-[#262A32] text-[#ECEEF2]"
                  : "text-[#9AA2B1] hover:bg-[#262A32] hover:text-[#ECEEF2]"
              }`}
            >
              <SlidersHorizontal className="h-3.5 w-3.5" />
            </button>

            {controlsOpen && (
              <div
                role="dialog"
                aria-label="Sidebar grouping and sorting"
                className="absolute right-0 top-full z-40 mt-1.5 w-[224px] rounded-xl border border-[#2D313A] bg-[#181A1F] p-1.5 text-[13px] text-[#ECEEF2] shadow-2xl shadow-black/70"
              >
                <button
                  type="button"
                  onClick={() => setControlsSubmenu((prev) => (prev === "group" ? null : "group"))}
                  className="flex w-full items-center justify-between rounded-lg px-2.5 py-2 text-left transition hover:bg-[#262A32]"
                >
                  <span>Group By</span>
                  <span className="flex items-center gap-1 text-[12px] text-[#9AA2B1]">
                    <span>{GROUP_BY_LABELS[viewPrefs.groupBy]}</span>
                    <ChevronRight className={`h-3.5 w-3.5 transition ${controlsSubmenu === "group" ? "rotate-90" : ""}`} />
                  </span>
                </button>
                {controlsSubmenu === "group" && (
                  <div className="mb-1 ml-2 space-y-0.5 border-l border-[#2D313A] pl-2">
                    {(["project", "status", "none"] as SidebarGroupBy[]).map((opt) => (
                      <button
                        key={opt}
                        type="button"
                        onClick={() => {
                          updateViewPrefs({ groupBy: opt });
                          setControlsSubmenu(null);
                        }}
                        className="flex w-full items-center justify-between rounded-md px-2 py-1 text-[12px] text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
                      >
                        <span>{GROUP_BY_LABELS[opt]}</span>
                        {viewPrefs.groupBy === opt && <Check className="h-3.5 w-3.5 text-sky-400" />}
                      </button>
                    ))}
                  </div>
                )}

                <button
                  type="button"
                  onClick={() => setControlsSubmenu((prev) => (prev === "sort" ? null : "sort"))}
                  className="flex w-full items-center justify-between rounded-lg px-2.5 py-2 text-left transition hover:bg-[#262A32]"
                >
                  <span>Sort By</span>
                  <span className="flex items-center gap-1 text-[12px] text-[#9AA2B1]">
                    <span>{SORT_BY_LABELS[viewPrefs.sortBy]}</span>
                    <ChevronRight className={`h-3.5 w-3.5 transition ${controlsSubmenu === "sort" ? "rotate-90" : ""}`} />
                  </span>
                </button>
                {controlsSubmenu === "sort" && (
                  <div className="mb-1 ml-2 space-y-0.5 border-l border-[#2D313A] pl-2">
                    {(["manual", "recent", "alpha"] as SidebarSortBy[]).map((opt) => (
                      <button
                        key={opt}
                        type="button"
                        onClick={() => {
                          updateViewPrefs({ sortBy: opt });
                          setControlsSubmenu(null);
                        }}
                        className="flex w-full items-center justify-between rounded-md px-2 py-1 text-[12px] text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
                      >
                        <span>{SORT_BY_LABELS[opt]}</span>
                        {viewPrefs.sortBy === opt && <Check className="h-3.5 w-3.5 text-sky-400" />}
                      </button>
                    ))}
                  </div>
                )}

                <button
                  type="button"
                  onClick={() => updateViewPrefs({ archivedOnly: !viewPrefs.archivedOnly })}
                  className="flex w-full items-center justify-between rounded-lg px-2.5 py-2 text-left transition hover:bg-[#262A32]"
                >
                  <span>Archived Only</span>
                  <span
                    className={`relative inline-flex h-5 w-9 shrink-0 items-center rounded-full transition ${
                      viewPrefs.archivedOnly ? "bg-sky-500" : "bg-[#2D313A]"
                    }`}
                  >
                    <span
                      className={`inline-block h-3.5 w-3.5 rounded-full bg-white shadow transition ${
                        viewPrefs.archivedOnly ? "translate-x-4" : "translate-x-1"
                      }`}
                    />
                  </span>
                </button>

                <div className="my-1 border-t border-[#2D313A]" />
                <button
                  type="button"
                  onClick={() => setAdvancedOpen((prev) => !prev)}
                  className="flex w-full items-center justify-between rounded-lg px-2.5 py-1.5 text-left text-[12px] text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
                >
                  <span>Advanced</span>
                  <ChevronDown className={`h-3.5 w-3.5 transition ${advancedOpen ? "rotate-180" : ""}`} />
                </button>
                {advancedOpen && (
                  <div className="mt-0.5 space-y-0.5 px-1 pb-1">
                    {onToggleForkTree && (
                      <button
                        type="button"
                        onClick={onToggleForkTree}
                        className="flex w-full items-center justify-between rounded-md px-2 py-1.5 text-[12px] text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
                      >
                        <span>Show Fork Tree</span>
                        <span className={`text-[11px] ${showForkTree ? "text-sky-400" : "text-[#687080]"}`}>
                          {showForkTree ? "On" : "Off"}
                        </span>
                      </button>
                    )}
                    {onToggleSparkyFloating && (
                      <button
                        type="button"
                        onClick={onToggleSparkyFloating}
                        className="flex w-full items-center justify-between rounded-md px-2 py-1.5 text-[12px] text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
                      >
                        <span>Floating Sparky</span>
                        <span className={`text-[11px] ${sparkyFloatingVisible ? "text-sky-400" : "text-[#687080]"}`}>
                          {sparkyFloatingVisible ? "Shown" : "Hidden"}
                        </span>
                      </button>
                    )}
                    {onResetSparkyPosition && sparkyFloatingVisible && (
                      <button
                        type="button"
                        onClick={() => {
                          onResetSparkyPosition();
                          setControlsOpen(false);
                        }}
                        className="flex w-full items-center justify-between rounded-md px-2 py-1.5 text-[12px] text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
                      >
                        <span>Reset Sparky Position</span>
                        <RotateCcw className="h-3 w-3" />
                      </button>
                    )}
                  </div>
                )}
              </div>
            )}
          </div>
        </div>

        {viewPrefs.projectsOpen && viewPrefs.groupBy === "project" && (
          sortedProjects.length === 0 ? (
            viewPrefs.archivedOnly ? (
              <div className="mb-4 px-2.5 py-1.5 text-[12px] text-[#687080]">No archived projects</div>
            ) : (
              <button
                type="button"
                onClick={onOpenNewProject}
                className="mb-4 flex w-full items-center gap-2 rounded-lg border border-dashed border-[#2D313A] px-2.5 py-2 text-[13px] text-[#9AA2B1] transition hover:bg-[#202329] hover:text-[#ECEEF2]"
              >
                <FolderPlus className="h-3.5 w-3.5 text-[#687080]" />
                <span>Open a project folder</span>
              </button>
            )
          ) : (
            <div className="mb-4 space-y-0.5">
              {sortedProjects.map((pv) => {
                const open = isProjectOpen(pv.project.id);
                const fallbackName = folderBasename(pv.project.workspace_root || pv.project.name);
                const projMeta = metaStore.projects[pv.project.id];
                const displayName = projMeta?.customName?.trim() ? projMeta.customName.trim() : fallbackName;
                const ProjIcon = getEntityIconDef(projMeta?.icon)?.Icon;
                const projColorDef = getEntityColorDef(projMeta?.color);
                const projCustomizing =
                  customizeTarget?.kind === "project" && customizeTarget.id === pv.project.id;
                const projThreads = [
                  ...pv.sessions.flatMap((sv) =>
                    sv.threads.map((th) => ({ thread: th, sessionId: sv.session.id })),
                  ),
                  ...(extraThreadsByProject.get(pv.project.id) ?? []),
                ].filter(
                  (entry) =>
                    !isHiddenHelper(entry.thread.title) &&
                    !metaStore.threads[entry.thread.id]?.deleted &&
                    (viewPrefs.archivedOnly
                      ? Boolean(metaStore.threads[entry.thread.id]?.archived)
                      : !metaStore.threads[entry.thread.id]?.archived),
                );
                projThreads.sort((a, b) => {
                  const aPinned = Boolean(metaStore.threads[a.thread.id]?.pinned);
                  const bPinned = Boolean(metaStore.threads[b.thread.id]?.pinned);
                  if (aPinned !== bPinned) return aPinned ? -1 : 1;
                  if (viewPrefs.sortBy === "recent") {
                    return new Date(b.thread.updated_at).getTime() - new Date(a.thread.updated_at).getTime();
                  }
                  if (viewPrefs.sortBy === "alpha") {
                    return a.thread.title.localeCompare(b.thread.title);
                  }
                  return 0;
                });
                const projSelected = selectedProjectId === pv.project.id;

              return (
                <div key={pv.project.id}>
                  <div
                    onContextMenu={(e) => {
                      e.preventDefault();
                      setContextMenu({
                        kind: "project",
                        id: pv.project.id,
                        x: e.clientX,
                        y: e.clientY,
                        title: displayName,
                        projectId: pv.project.id,
                        projectName: folderBasename(pv.project.workspace_root || pv.project.name),
                        workspacePath: pv.project.workspace_root,
                      });
                    }}
                    className={`relative group flex w-full items-center justify-between gap-1 rounded-lg px-2 py-1.5 text-[13px] transition ${
                      projMeta?.restoredHighlight
                        ? "bg-amber-400/15 text-amber-100 ring-1 ring-amber-400/35 hover:bg-amber-400/20"
                        : projSelected
                          ? "text-[#ECEEF2] hover:bg-[#202329]"
                          : "text-[#9AA2B1] hover:bg-[#202329] hover:text-[#ECEEF2]"
                    }`}
                  >
                    <button
                      type="button"
                      onClick={() => {
                        clearRestoredHighlight("project", pv.project.id);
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
                      {ProjIcon ? (
                        <ProjIcon className={`h-3.5 w-3.5 shrink-0 ${projColorDef.textClass}`} />
                      ) : open ? (
                        <FolderOpen className="h-3.5 w-3.5 shrink-0 text-[#9AA2B1]" />
                      ) : (
                        <Folder className="h-3.5 w-3.5 shrink-0 text-[#9AA2B1]" />
                      )}
                      {projMeta?.color && projMeta.color !== "default" && (
                        <span className={`h-2 w-2 shrink-0 rounded-full ${projColorDef.dotClass}`} title={projColorDef.label} />
                      )}
                      <span style={projMeta?.color && projMeta.color !== "default" ? { color: projColorDef.hex } : undefined} className="truncate font-medium">{displayName}</span>
                      {projMeta?.pinned && (
                        <Pin className="h-3 w-3 shrink-0 text-amber-300/85" aria-label="Pinned project" />
                      )}
                    </button>
                    <button
                      type="button"
                      onClick={() => setCustomizeTarget(projCustomizing ? null : { kind: "project", id: pv.project.id, fallbackName })}
                      title={`Customize project ${displayName}`}
                      aria-label={`Customize project ${displayName}`}
                      aria-expanded={projCustomizing}
                      className={`rounded p-1 text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2] ${projCustomizing ? "opacity-100" : "opacity-0 focus:opacity-100 group-hover:opacity-100"}`}
                    >
                      <Pencil className="h-3.5 w-3.5" />
                    </button>
                    {projCustomizing && (
                      <EntityMetaPopover
                        target={{ kind: "project", id: pv.project.id, fallbackName }}
                        store={metaStore}
                        onApply={applyMetaStore}
                        onClose={() => setCustomizeTarget(null)}
                      />
                    )}
                    <button
                      type="button"
                      onClick={() => onNewThreadInProject(pv.project.id)}
                      title={`New thread in ${displayName}`}
                      className="rounded p-1 text-[#9AA2B1] opacity-0 transition hover:bg-[#262A32] hover:text-[#ECEEF2] group-hover:opacity-100"
                    >
                      <Plus className="h-3.5 w-3.5" />
                    </button>
                    <button
                      type="button"
                      onClick={() => onNewConversationInProject(pv.project.id)}
                      title={`New conversation in ${displayName}`}
                      className="rounded p-1 text-[#9AA2B1] opacity-0 transition hover:bg-[#262A32] hover:text-[#ECEEF2] group-hover:opacity-100"
                    >
                      <MessageSquare className="h-3 w-3" />
                    </button>
                    <button
                      type="button"
                      onClick={() =>
                        viewPrefs.archivedOnly
                          ? restoreEntity("project", pv.project.id)
                          : archiveEntity("project", pv.project.id)
                      }
                      title={
                        viewPrefs.archivedOnly
                          ? `Restore project ${displayName}`
                          : `Archive project ${displayName}`
                      }
                      aria-label={
                        viewPrefs.archivedOnly
                          ? `Restore project ${displayName}`
                          : `Archive project ${displayName}`
                      }
                      className="rounded p-1 text-[#9AA2B1] opacity-0 transition hover:bg-[#262A32] hover:text-amber-300 focus:opacity-100 group-hover:opacity-100"
                    >
                      {viewPrefs.archivedOnly ? (
                        <ArchiveRestore className="h-3.5 w-3.5" />
                      ) : (
                        <Archive className="h-3.5 w-3.5" />
                      )}
                    </button>
                  </div>

                  {open && projThreads.length > 0 && (
                    <div className="mt-0.5 space-y-0.5 pl-4">
                      {flattenThreadTree(
                        projThreads,
                        (x) => x.thread.id,
                        (x) => x.thread.parent_thread_id,
                        showForkTree,
                      ).map(({ item: { thread, sessionId }, depth }) => {
                        const active = selectedThreadId === thread.id;
                        const fullView = threadById.get(thread.id);
                        const label = fullView
                          ? deriveThreadTitle(fullView)
                          : thread.title || "Untitled";
                        return (
                          <div
                            key={thread.id}
                            onContextMenu={(e) => {
                              e.preventDefault();
                              const thMeta = metaStore.threads[thread.id];
                              const thTitle = thMeta?.customName?.trim() || label;
                              setContextMenu({
                                kind: "thread",
                                id: thread.id,
                                x: e.clientX,
                                y: e.clientY,
                                title: thTitle,
                                projectId: pv.project.id,
                                projectName: displayName,
                                workspacePath: fullView?.summary.workspace_dir ?? pv.project.workspace_root,
                                updatedAt: fullView?.summary.updated_at ?? thread.updated_at,
                                isRunning: Boolean(fullView?.active_turn_id),
                                thread: fullView ?? null,
                              });
                            }}
                            className="group relative flex w-full items-center gap-1"
                          >
                            <button
                              type="button"
                              style={{ paddingLeft: `${10 + depth * 14}px` }}
                              onClick={() => {
                                clearThreadSelectionIndicators(thread.id);
                                onSelectSession(pv.project.id, sessionId);
                                onSelectThread(thread.id);
                                onNavigateView("chat");
                              }}
                              className={`flex min-w-0 flex-1 items-center justify-between gap-2 rounded-lg py-1.5 pr-2.5 text-left text-[13px] transition ${
                                metaStore.threads[thread.id]?.restoredHighlight
                                  ? "bg-amber-400/15 font-medium text-amber-100 ring-1 ring-amber-400/35 hover:bg-amber-400/20"
                                  : active
                                    ? "bg-[#262A32] font-medium text-[#ECEEF2]"
                                    : "text-[#9AA2B1] hover:bg-[#202329] hover:text-[#ECEEF2]"
                              }`}
                            >
                              <span className="flex min-w-0 items-center gap-1.5">
                                {depth > 0 && (
                                  <CornerDownRight className="h-3 w-3 shrink-0 text-indigo-400/75" />
                                )}
                                {(() => {
                                  const thMeta = metaStore.threads[thread.id];
                                  const ThIcon = getEntityIconDef(thMeta?.icon)?.Icon;
                                  const thColor = getEntityColorDef(thMeta?.color);
                                  const thName = thMeta?.customName?.trim() ? thMeta.customName.trim() : label;
                                  return (
                                    <>
                                      {ThIcon ? (
                                        <ThIcon className={`h-3 w-3 shrink-0 ${thColor.textClass}`} />
                                      ) : (
                                        <MessageSquare className="h-3 w-3 shrink-0 text-[#687080]" />
                                      )}
                                      {thMeta?.color && thMeta.color !== "default" && (
                                        <span className={`h-2 w-2 shrink-0 rounded-full ${thColor.dotClass}`} title={thColor.label} />
                                      )}
                                      <span style={thMeta?.color && thMeta.color !== "default" ? { color: thColor.hex } : undefined} className={`truncate ${thMeta?.unread ? "font-semibold text-[#ECEEF2]" : ""}`}>{thName}</span>
                                      {thMeta?.pinned && (
                                        <Pin className="h-3 w-3 shrink-0 text-amber-300/85" aria-label="Pinned conversation" />
                                      )}
                                      {thMeta?.unread && (
                                        <span className="h-2 w-2 shrink-0 rounded-full bg-sky-400" title="Unread" />
                                      )}
                                    </>
                                  );
                                })()}
                              </span>
                              <span className="shrink-0 font-mono text-[11px] text-[#687080]">
                                {formatRelativeTime(thread.updated_at)}
                              </span>
                            </button>
                            <button
                              type="button"
                              onClick={() => setCustomizeTarget(customizeTarget?.kind === "thread" && customizeTarget.id === thread.id ? null : { kind: "thread", id: thread.id, fallbackName: label })}
                              title={`Customize thread ${label}`}
                              aria-label={`Customize thread ${label}`}
                              aria-expanded={customizeTarget?.kind === "thread" && customizeTarget.id === thread.id}
                              className={`shrink-0 rounded p-1 text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2] ${customizeTarget?.kind === "thread" && customizeTarget.id === thread.id ? "opacity-100" : "opacity-0 focus:opacity-100 group-hover:opacity-100"}`}
                            >
                              <Pencil className="h-3.5 w-3.5" />
                            </button>
                            <button
                              type="button"
                              onClick={() => archiveEntity("thread", thread.id)}
                              title={`Archive thread ${label}`}
                              aria-label={`Archive thread ${label}`}
                              className="shrink-0 rounded p-1 text-[#9AA2B1] opacity-0 transition hover:bg-[#262A32] hover:text-amber-300 focus:opacity-100 group-hover:opacity-100"
                            >
                              <Archive className="h-3.5 w-3.5" />
                            </button>
                            {customizeTarget?.kind === "thread" && customizeTarget.id === thread.id && (
                              <EntityMetaPopover
                                target={{ kind: "thread", id: thread.id, fallbackName: label }}
                                store={metaStore}
                                onApply={applyMetaStore}
                                onClose={() => setCustomizeTarget(null)}
                              />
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
          )
        )}

        <div className="mb-1.5 flex items-center justify-between px-2">
          <span className="text-[12px] font-medium text-[#9AA2B1]">
            {viewPrefs.archivedOnly
              ? "Archived Conversations"
              : viewPrefs.groupBy === "status"
                ? "Conversations · By Status"
                : "Conversations"}
          </span>
          <button
            type="button"
            onClick={onOpenCreateThread}
            title="New conversation"
            aria-label="New conversation"
            className="rounded p-1 text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
          >
            <Plus className="h-3.5 w-3.5" />
          </button>
        </div>

        <div className="space-y-0.5">
          {visibleConversations.length === 0 ? (
            <div className="px-2.5 py-1.5 text-[13px] text-[#687080]">
              {viewPrefs.archivedOnly ? "No archived conversations" : "No conversations yet"}
            </div>
          ) : viewPrefs.groupBy === "status" ? (
            (["approval", "running", "idle"] as const).map((bucket) => {
              const bucketThreads = visibleConversations.filter((t) => {
                const isAp = pendingApprovalThreadIds.has(t.summary.thread_id);
                const isRun = Boolean(t.active_turn_id);
                if (bucket === "approval") return isAp;
                if (bucket === "running") return !isAp && isRun;
                return !isAp && !isRun;
              });
              if (bucketThreads.length === 0) return null;
              const bucketLabel =
                bucket === "approval"
                  ? "Needs Approval"
                  : bucket === "running"
                    ? "Running"
                    : "Idle";
              return (
                <div key={bucket} className="mb-2 space-y-0.5">
                  <div className="px-2 pt-1 text-[11px] font-medium uppercase tracking-wide text-[#687080]">
                    {bucketLabel} ({bucketThreads.length})
                  </div>
                  {bucketThreads.map((th) => {
                    const id = th.summary.thread_id;
                    const active = selectedThreadId === id;
                    const fallbackName = deriveThreadTitle(th);
                    const thMeta = metaStore.threads[id];
                    const thDisplayName = thMeta?.customName?.trim()
                      ? thMeta.customName.trim()
                      : fallbackName;
                    const thCustomizing =
                      customizeTarget?.kind === "thread" && customizeTarget.id === id;
                    return (
                      <div
                        key={id}
                        onContextMenu={(e) => {
                          e.preventDefault();
                          const ws = th.summary.workspace_dir ?? snapshot.workspace;
                          const matchedProj = allProjects.find(
                            (pv) => normalizePath(pv.project.workspace_root) === normalizePath(ws),
                          );
                          setContextMenu({
                            kind: "thread",
                            id,
                            x: e.clientX,
                            y: e.clientY,
                            title: thDisplayName,
                            projectId: matchedProj?.project.id ?? null,
                            projectName: matchedProj
                              ? metaStore.projects[matchedProj.project.id]?.customName?.trim() ||
                                folderBasename(matchedProj.project.workspace_root || matchedProj.project.name)
                              : ws
                                ? folderBasename(ws)
                                : null,
                            workspacePath: ws,
                            updatedAt: th.summary.updated_at,
                            isRunning: Boolean(th.active_turn_id),
                            thread: th,
                          });
                        }}
                        className="group relative flex w-full items-center gap-1"
                      >
                        <button
                          type="button"
                          onClick={() => {
                            clearThreadSelectionIndicators(id);
                            onSelectThread(id);
                            onNavigateView("chat");
                          }}
                          className={`flex min-w-0 flex-1 items-center justify-between gap-2 rounded-lg px-2.5 py-1.5 text-left text-[13px] transition ${
                            active
                              ? "bg-[#262A32] font-medium text-[#ECEEF2]"
                              : "text-[#9AA2B1] hover:bg-[#202329] hover:text-[#ECEEF2]"
                          }`}
                        >
                          <span className="flex min-w-0 items-center gap-1.5">
                            <span className={`truncate ${thMeta?.unread ? "font-semibold text-[#ECEEF2]" : ""}`}>
                              {thDisplayName}
                            </span>
                            {thMeta?.pinned && (
                              <Pin className="h-3 w-3 shrink-0 text-amber-300/85" aria-label="Pinned conversation" />
                            )}
                            {thMeta?.unread && (
                              <span className="h-2 w-2 shrink-0 rounded-full bg-sky-400" title="Unread" />
                            )}
                          </span>
                          <span className="shrink-0 font-mono text-[11px] text-[#687080]">
                            {formatRelativeTime(th.summary.updated_at)}
                          </span>
                        </button>
                        <button
                          type="button"
                          onClick={() =>
                            viewPrefs.archivedOnly
                              ? restoreEntity("thread", id)
                              : archiveEntity("thread", id)
                          }
                          title={
                            viewPrefs.archivedOnly
                              ? `Restore thread ${thDisplayName}`
                              : `Archive thread ${thDisplayName}`
                          }
                          aria-label={
                            viewPrefs.archivedOnly
                              ? `Restore thread ${thDisplayName}`
                              : `Archive thread ${thDisplayName}`
                          }
                          className="shrink-0 rounded p-1 text-[#9AA2B1] opacity-0 transition hover:bg-[#262A32] hover:text-amber-300 focus:opacity-100 group-hover:opacity-100"
                        >
                          {viewPrefs.archivedOnly ? (
                            <ArchiveRestore className="h-3.5 w-3.5" />
                          ) : (
                            <Archive className="h-3.5 w-3.5" />
                          )}
                        </button>
                        {thCustomizing && (
                          <EntityMetaPopover
                            target={{ kind: "thread", id, fallbackName }}
                            store={metaStore}
                            onApply={applyMetaStore}
                            onClose={() => setCustomizeTarget(null)}
                          />
                        )}
                      </div>
                    );
                  })}
                </div>
              );
            })
          ) : (
            flattenThreadTree(
              visibleConversations,
              (t) => t.summary.thread_id,
              (t) => t.summary.parent_thread_id,
              showForkTree,
            ).map(({ item: th, depth }) => {
              const id = th.summary.thread_id;
              const active = selectedThreadId === id;
              const fallbackName = deriveThreadTitle(th);
              const thMeta = metaStore.threads[id];
              const ThIcon = getEntityIconDef(thMeta?.icon)?.Icon;
              const thColorDef = getEntityColorDef(thMeta?.color);
              const thDisplayName = thMeta?.customName?.trim() ? thMeta.customName.trim() : fallbackName;
              const thCustomizing = customizeTarget?.kind === "thread" && customizeTarget.id === id;
              return (
                <div
                  key={id}
                  onContextMenu={(e) => {
                    e.preventDefault();
                    const ws = th.summary.workspace_dir ?? snapshot.workspace;
                    const matchedProj = allProjects.find(
                      (pv) => normalizePath(pv.project.workspace_root) === normalizePath(ws),
                    );
                    setContextMenu({
                      kind: "thread",
                      id,
                      x: e.clientX,
                      y: e.clientY,
                      title: thDisplayName,
                      projectId: matchedProj?.project.id ?? null,
                      projectName: matchedProj
                        ? metaStore.projects[matchedProj.project.id]?.customName?.trim() ||
                          folderBasename(matchedProj.project.workspace_root || matchedProj.project.name)
                        : ws
                          ? folderBasename(ws)
                          : null,
                      workspacePath: ws,
                      updatedAt: th.summary.updated_at,
                      isRunning: Boolean(th.active_turn_id),
                      thread: th,
                    });
                  }}
                  className="group relative flex w-full items-center gap-1"
                >
                  <button
                    type="button"
                    style={{ paddingLeft: `${10 + depth * 14}px` }}
                    onClick={() => {
                      clearThreadSelectionIndicators(id);
                      onSelectThread(id);
                      onNavigateView("chat");
                    }}
                    className={`flex min-w-0 flex-1 items-center justify-between gap-2 rounded-lg py-1.5 pr-2.5 text-left text-[13px] transition ${
                      thMeta?.restoredHighlight
                        ? "bg-amber-400/15 font-medium text-amber-100 ring-1 ring-amber-400/35 hover:bg-amber-400/20"
                        : active
                          ? "bg-[#262A32] font-medium text-[#ECEEF2]"
                          : "text-[#9AA2B1] hover:bg-[#202329] hover:text-[#ECEEF2]"
                    }`}
                  >
                    <span className="flex min-w-0 items-center gap-1.5">
                      {depth > 0 && (
                        <CornerDownRight className="h-3 w-3 shrink-0 text-indigo-400/75" />
                      )}
                      {ThIcon ? (
                        <ThIcon className={`h-3 w-3 shrink-0 ${thColorDef.textClass}`} />
                      ) : (
                        <MessageSquare className="h-3 w-3 shrink-0 text-[#687080]" />
                      )}
                      {thMeta?.color && thMeta.color !== "default" && (
                        <span className={`h-2 w-2 shrink-0 rounded-full ${thColorDef.dotClass}`} title={thColorDef.label} />
                      )}
                      <span style={thMeta?.color && thMeta.color !== "default" ? { color: thColorDef.hex } : undefined} className={`truncate ${thMeta?.unread ? "font-semibold text-[#ECEEF2]" : ""}`}>{thDisplayName}</span>
                      {thMeta?.pinned && (
                        <Pin className="h-3 w-3 shrink-0 text-amber-300/85" aria-label="Pinned conversation" />
                      )}
                      {thMeta?.unread && (
                        <span className="h-2 w-2 shrink-0 rounded-full bg-sky-400" title="Unread" />
                      )}
                    </span>
                    <span className="shrink-0 font-mono text-[11px] text-[#687080]">
                      {formatRelativeTime(th.summary.updated_at)}
                    </span>
                  </button>
                  <button
                    type="button"
                    onClick={() => setCustomizeTarget(thCustomizing ? null : { kind: "thread", id, fallbackName })}
                    title={`Customize thread ${thDisplayName}`}
                    aria-label={`Customize thread ${thDisplayName}`}
                    aria-expanded={thCustomizing}
                    className={`shrink-0 rounded p-1 text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2] ${thCustomizing ? "opacity-100" : "opacity-0 focus:opacity-100 group-hover:opacity-100"}`}
                  >
                    <Pencil className="h-3.5 w-3.5" />
                  </button>
                  <button
                    type="button"
                    onClick={() =>
                      viewPrefs.archivedOnly
                        ? restoreEntity("thread", id)
                        : archiveEntity("thread", id)
                    }
                    title={
                      viewPrefs.archivedOnly
                        ? `Restore thread ${thDisplayName}`
                        : `Archive thread ${thDisplayName}`
                    }
                    aria-label={
                      viewPrefs.archivedOnly
                        ? `Restore thread ${thDisplayName}`
                        : `Archive thread ${thDisplayName}`
                    }
                    className="shrink-0 rounded p-1 text-[#9AA2B1] opacity-0 transition hover:bg-[#262A32] hover:text-amber-300 focus:opacity-100 group-hover:opacity-100"
                  >
                    {viewPrefs.archivedOnly ? (
                      <ArchiveRestore className="h-3.5 w-3.5" />
                    ) : (
                      <Archive className="h-3.5 w-3.5" />
                    )}
                  </button>
                  {thCustomizing && (
                    <EntityMetaPopover
                      target={{ kind: "thread", id, fallbackName }}
                      store={metaStore}
                      onApply={applyMetaStore}
                      onClose={() => setCustomizeTarget(null)}
                    />
                  )}
                </div>
              );
            })
          )}
        </div>
      </div>

      <div className="flex shrink-0 items-center gap-1 border-t border-[#2D313A] px-2 py-1.5">
        <UsageMeterPopover
          connectors={snapshot.connectors}
          modelUsage={snapshot.model_usage ?? []}
          threads={snapshot.threads}
          onRefresh={onRefreshConnectors}
          onOpenConnectors={() => onNavigateView("connectors")}
        />
        <button type="button" onClick={() => onNavigateView("settings")} title="Settings" className={`relative flex flex-1 items-center gap-2 rounded-lg px-2 py-1.5 text-[13px] transition ${activeView === "settings" ? "bg-[#262A32] font-medium text-[#ECEEF2]" : "text-[#9AA2B1] hover:bg-[#202329] hover:text-[#ECEEF2]"}`}>
          <Settings className="h-4 w-4 shrink-0" />
          <span>Settings</span>
          {approvalCount > 0 && <span title={`${approvalCount} pending approvals`} className="ml-auto h-2 w-2 shrink-0 rounded-full bg-amber-400" />}
        </button>
      </div>
      {contextMenu && (
        <SidebarContextMenu
          menu={contextMenu}
          meta={
            contextMenu.kind === "project"
              ? metaStore.projects[contextMenu.id]
              : metaStore.threads[contextMenu.id]
          }
          projectMeta={
            contextMenu.projectId ? metaStore.projects[contextMenu.projectId] : undefined
          }
          onClose={() => setContextMenu(null)}
          onRename={() =>
            setCustomizeTarget({
              kind: contextMenu.kind,
              id: contextMenu.id,
              fallbackName: contextMenu.title,
            })
          }
          onTogglePin={() => togglePinEntity(contextMenu.kind, contextMenu.id, contextMenu.title)}
          onTogglePinProject={
            contextMenu.projectId
              ? () =>
                  togglePinEntity(
                    "project",
                    contextMenu.projectId!,
                    contextMenu.projectName ?? "project",
                  )
              : undefined
          }
          onToggleUnread={
            contextMenu.kind === "thread" ? () => toggleUnreadThread(contextMenu.id) : undefined
          }
          onCopyText={copyToClipboard}
          onFork={
            contextMenu.kind === "thread" &&
            onForkThread &&
            (contextMenu.thread?.items?.length ?? 0) > 0
              ? () => {
                  const items = contextMenu.thread?.items ?? [];
                  const lastFrameId = items[items.length - 1]?.item_id;
                  if (!lastFrameId) return;
                  void onForkThread(contextMenu.id, lastFrameId);
                }
              : undefined
          }
          onExportMarkdown={
            contextMenu.kind === "thread"
              ? () => exportThreadMarkdown(contextMenu.title, contextMenu.thread)
              : undefined
          }
          onCopyPath={() => {
            if (contextMenu.kind === "thread") {
              void getThreadSessionPath(contextMenu.id, snapshot.workspace).then(
                (path) => copyToClipboard("conversation path", path),
                () => onNotify?.("Failed to resolve conversation path", true),
              );
              return;
            }
            const base = (contextMenu.workspacePath ?? snapshot.workspace ?? "").replace(/[\\/]+$/, "");
            copyToClipboard("project path", base || contextMenu.id);
          }}
          onArchiveOrRestore={() => {
            const isArch = Boolean(
              (contextMenu.kind === "project"
                ? metaStore.projects[contextMenu.id]
                : metaStore.threads[contextMenu.id]
              )?.archived,
            );
            if (isArch) {
              restoreEntity(contextMenu.kind, contextMenu.id);
              onNotify?.(`Restored ${contextMenu.title}`);
            } else {
              archiveEntity(contextMenu.kind, contextMenu.id);
              onNotify?.(`Archived ${contextMenu.title}`);
            }
          }}
          onDelete={() => deleteEntity(contextMenu.kind, contextMenu.id, contextMenu.title)}
          onNewThreadInProject={
            contextMenu.kind === "project"
              ? () => onNewThreadInProject(contextMenu.id)
              : undefined
          }
          onNewConversationInProject={
            contextMenu.kind === "project"
              ? () => onNewConversationInProject(contextMenu.id)
              : undefined
          }
        />
      )}
    </aside>
  );
}
