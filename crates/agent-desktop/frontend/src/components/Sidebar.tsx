import { useEffect, useRef, useState } from "react";
import {
  Archive,
  Check,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  CornerDownRight,
  Folder,
  FolderOpen,
  FolderPlus,
  Globe,
  MessageSquare,
  PanelLeftClose,
  Pencil,
  Plus,
  RotateCcw,
  Search,
  Settings,
  X,
} from "lucide-react";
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
import { UsageMeterPopover } from "./UsageMeterPopover";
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
}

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
  browserTabCount,
  canGoBack,
  canGoForward,
  onGoBack,
  onGoForward,
  onToggleCollapse,
  onSelectProject,
  onSelectSession,
  onSelectThread,
  onOpenCreateThread,
  onOpenProjectFolder,
  onOpenNewProject,
  onNewThreadInProject,
  onNewConversationInProject,
  onNavigateView,
  onSearchThreads,
  onRefreshConnectors,
  entityMetaStore,
  onEntityMetaChange,
}: SidebarProps) {
  const [expandedProjects, setExpandedProjects] = useState<Record<string, boolean>>({});
  const [customizeTarget, setCustomizeTarget] = useState<CustomizeTarget | null>(null);
  const [internalMetaStore, setInternalMetaStore] = useState<EntityMetaStore>(
    () => entityMetaStore ?? loadEntityMetaStore(),
  );
  const metaStore = entityMetaStore ?? internalMetaStore;
  const applyMetaStore = (store: EntityMetaStore) => {
    if (!entityMetaStore) setInternalMetaStore(store);
    onEntityMetaChange?.(store);
  };

  if (collapsed) {
    return null;
  }

  const projects = deduplicateProjects(snapshot.hierarchy?.projects ?? []).filter(
    (pv) => !metaStore.projects[pv.project.id]?.archived,
  );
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

  const isBtwThread = (title?: string | null) =>
    (title ?? "").trimStart().startsWith("[btw]");

  const threadById = new Map(snapshot.threads.map((t) => [t.summary.thread_id, t]));
  const projectThreadIds = new Set<string>();
  const extraThreadsByProject = new Map<string, Array<{ thread: { id: string; title: string; parent_thread_id?: string | null; updated_at: string }; sessionId: string }>>();
  for (const pv of projects) {
    for (const sv of pv.sessions) {
      for (const th of sv.threads) {
        projectThreadIds.add(th.id);
      }
    }
  }
  for (const th of snapshot.threads) {
    if (isBtwThread(th.summary.title)) continue;
    if (projectThreadIds.has(th.summary.thread_id)) continue;
    const thWs = normalizePath(th.summary.workspace_dir);
    if (!thWs) continue;
    const matched = projects.find((pv) => normalizePath(pv.project.workspace_root) === thWs);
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
  const standaloneThreads = snapshot.threads.filter(
    (t) => !projectThreadIds.has(t.summary.thread_id) && !isBtwThread(t.summary.title),
  );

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

      <div className="p-3 pb-2">
        <button
          type="button"
          onClick={onOpenCreateThread}
          className="flex w-full items-center justify-center gap-2 rounded-lg border border-[#2D313A] bg-[#202329] px-3 py-2 text-[14px] font-medium text-[#ECEEF2] transition hover:bg-[#262A32]"
        >
          <Plus className="h-4 w-4 text-[#9AA2B1]" />
          <span>New Thread</span>
        </button>
        <button
          type="button"
          onClick={onOpenProjectFolder}
          className="mt-2 flex w-full items-center justify-center gap-2 rounded-lg border border-[#2D313A] bg-[#191B1F] px-3 py-2 text-[13px] text-[#9AA2B1] transition hover:bg-[#202329] hover:text-[#ECEEF2]"
        >
          <FolderOpen className="h-3.5 w-3.5" />
          <span>Open Project Folder</span>
        </button>
      </div>

      <div className="min-h-0 flex-1 overflow-y-auto px-2 py-2.5">
        <div className="mb-1 flex items-center justify-between px-2">
          <span className="text-[12px] font-medium text-[#687080]">Projects</span>
          <button
            type="button"
            onClick={onOpenNewProject}
            title="Open / Create Project"
            className="rounded p-1 text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
          >
            <FolderPlus className="h-3.5 w-3.5" />
          </button>
        </div>

        {projects.length === 0 ? (
          <button
            type="button"
            onClick={onOpenNewProject}
            className="mb-4 flex w-full items-center gap-2 rounded-lg border border-dashed border-[#2D313A] px-2.5 py-2 text-[13px] text-[#9AA2B1] transition hover:bg-[#202329] hover:text-[#ECEEF2]"
          >
            <FolderPlus className="h-3.5 w-3.5 text-[#687080]" />
            <span>Open a project folder</span>
          </button>
        ) : (
          <div className="mb-4 space-y-0.5">
            {projects.map((pv) => {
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
                  !metaStore.threads[entry.thread.id]?.archived &&
                  !isBtwThread(entry.thread.title),
              );
              const projSelected = selectedProjectId === pv.project.id;

              return (
                <div key={pv.project.id}>
                  <div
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
                      onClick={() => archiveEntity("project", pv.project.id)}
                      title={`Archive project ${displayName}`}
                      aria-label={`Archive project ${displayName}`}
                      className="rounded p-1 text-[#9AA2B1] opacity-0 transition hover:bg-[#262A32] hover:text-amber-300 focus:opacity-100 group-hover:opacity-100"
                    >
                      <Archive className="h-3.5 w-3.5" />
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
                          <div key={thread.id} className="group relative flex w-full items-center gap-1">
                            <button
                              type="button"
                              style={{ paddingLeft: `${10 + depth * 14}px` }}
                              onClick={() => {
                                clearRestoredHighlight("thread", thread.id);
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
                                      <span style={thMeta?.color && thMeta.color !== "default" ? { color: thColor.hex } : undefined} className="truncate">{thName}</span>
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
        )}

        <div className="mb-1 flex items-center justify-between px-2">
          <span className="text-[12px] font-medium text-[#687080]">Threads</span>
        </div>

        <div className="space-y-0.5">
          {standaloneThreads.length === 0 ? (
            <div className="px-2.5 py-1.5 text-[13px] text-[#687080]">No standalone threads</div>
          ) : (
            flattenThreadTree(
              standaloneThreads.filter((t) => !metaStore.threads[t.summary.thread_id]?.archived),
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
                <div key={id} className="group relative flex w-full items-center gap-1">
                  <button
                    type="button"
                    style={{ paddingLeft: `${10 + depth * 14}px` }}
                    onClick={() => {
                      clearRestoredHighlight("thread", id);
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
                      <span style={thMeta?.color && thMeta.color !== "default" ? { color: thColorDef.hex } : undefined} className="truncate">{thDisplayName}</span>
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
                    onClick={() => archiveEntity("thread", id)}
                    title={`Archive thread ${thDisplayName}`}
                    aria-label={`Archive thread ${thDisplayName}`}
                    className="shrink-0 rounded p-1 text-[#9AA2B1] opacity-0 transition hover:bg-[#262A32] hover:text-amber-300 focus:opacity-100 group-hover:opacity-100"
                  >
                    <Archive className="h-3.5 w-3.5" />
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
        <button type="button" onClick={() => onNavigateView("browser")} title="Browser" className={`flex flex-1 items-center gap-2 rounded-lg px-2 py-1.5 text-[13px] transition ${activeView === "browser" ? "bg-[#262A32] font-medium text-[#ECEEF2]" : "text-[#9AA2B1] hover:bg-[#202329] hover:text-[#ECEEF2]"}`}>
          <Globe className="h-4 w-4 shrink-0" />
          <span>Browser</span>
          {browserTabCount > 0 && <span className="ml-auto rounded-full bg-[#262A32] px-1.5 py-0.5 font-mono text-[11px] text-[#9AA2B1]">{browserTabCount}</span>}
        </button>
        <button type="button" onClick={() => onNavigateView("settings")} title="Settings" className={`relative flex flex-1 items-center gap-2 rounded-lg px-2 py-1.5 text-[13px] transition ${activeView === "settings" ? "bg-[#262A32] font-medium text-[#ECEEF2]" : "text-[#9AA2B1] hover:bg-[#202329] hover:text-[#ECEEF2]"}`}>
          <Settings className="h-4 w-4 shrink-0" />
          <span>Settings</span>
          {approvalCount > 0 && <span title={`${approvalCount} pending approvals`} className="ml-auto h-2 w-2 shrink-0 rounded-full bg-amber-400" />}
        </button>
      </div>
    </aside>
  );
}
