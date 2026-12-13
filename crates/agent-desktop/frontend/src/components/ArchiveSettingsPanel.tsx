import { useEffect, useMemo, useState } from "react";
import {
  Archive,
  ArchiveRestore,
  Check,
  Download,
  ExternalLink,
  Folder,
  FolderOpen,
  MessageSquare,
  RefreshCw,
  Search,
} from "lucide-react";
import {
  getEntityColorDef,
  getEntityIconDef,
  setEntityMeta,
  type EntityMetaKind,
  type EntityMetaStore,
} from "../lib/entityMeta";
import {
  discoverExternalChats,
  pickFolder,
  readExternalChat,
  type ExternalChatMessage,
  type ExternalChatSummary,
} from "../lib/tauri";
import type { StudioSnapshot } from "../lib/types";
import { deduplicateProjects, folderBasename } from "./NewThreadModal";
import { deriveThreadTitle } from "./Sidebar";

interface ArchiveSettingsPanelProps {
  snapshot: StudioSnapshot;
  entityMetaStore: EntityMetaStore;
  onEntityMetaChange: (store: EntityMetaStore) => void;
  onOpenThread: (threadId: string) => void;
  onOpenProject: (projectId: string) => void;
  onImportChat: (params: {
    title: string;
    workspaceDir: string | null;
    source: string;
    messages: ExternalChatMessage[];
  }) => Promise<void>;
  onNotify?: (message: string, isError?: boolean) => void;
}

const SOURCE_LABELS: Record<string, { label: string; badgeClass: string }> = {
  claude: { label: "Claude Code", badgeClass: "bg-amber-500/15 text-amber-300 border-amber-500/30" },
  codex: { label: "Codex CLI", badgeClass: "bg-emerald-500/15 text-emerald-300 border-emerald-500/30" },
  opencode: { label: "OpenCode", badgeClass: "bg-sky-500/15 text-sky-300 border-sky-500/30" },
  antigravity: { label: "Antigravity", badgeClass: "bg-violet-500/15 text-violet-300 border-violet-500/30" },
  freebuff: { label: "Freebuff", badgeClass: "bg-pink-500/15 text-pink-300 border-pink-500/30" },
};

function formatDateShort(iso?: string | null): string {
  if (!iso) return "";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "";
  return d.toLocaleDateString(undefined, { month: "short", day: "numeric", year: "numeric" });
}

export function ArchiveSettingsPanel({
  snapshot,
  entityMetaStore,
  onEntityMetaChange,
  onOpenThread,
  onOpenProject,
  onImportChat,
  onNotify,
}: ArchiveSettingsPanelProps) {
  const [subTab, setSubTab] = useState<"archived" | "import">("archived");
  const [archiveFilter, setArchiveFilter] = useState<"all" | "projects" | "threads">("all");
  const [archiveQuery, setArchiveQuery] = useState("");

  const [externalChats, setExternalChats] = useState<ExternalChatSummary[]>([]);
  const [loadingExternal, setLoadingExternal] = useState(false);
  const [sourceFilter, setSourceFilter] = useState<string>("all");
  const [importQuery, setImportQuery] = useState("");
  const [selectedKeys, setSelectedKeys] = useState<Record<string, boolean>>({});
  const [folderOverrides, setFolderOverrides] = useState<Record<string, string>>({});
  const [globalOverrideFolder, setGlobalOverrideFolder] = useState("");
  const [useDetectedFolder, setUseDetectedFolder] = useState(true);
  const [importingKey, setImportingKey] = useState<string | null>(null);
  const [bulkImporting, setBulkImporting] = useState(false);

  const archivedProjects = useMemo(() => {
    const all = deduplicateProjects(snapshot.hierarchy?.projects ?? []);
    return all.filter((pv) => entityMetaStore.projects[pv.project.id]?.archived);
  }, [entityMetaStore.projects, snapshot.hierarchy?.projects]);

  const archivedThreads = useMemo(() => {
    return snapshot.threads.filter((th) => entityMetaStore.threads[th.summary.thread_id]?.archived);
  }, [entityMetaStore.threads, snapshot.threads]);

  const totalArchived = archivedProjects.length + archivedThreads.length;

  const filteredArchivedProjects = useMemo(() => {
    if (archiveFilter === "threads") return [];
    const q = archiveQuery.trim().toLowerCase();
    if (!q) return archivedProjects;
    return archivedProjects.filter((pv) => {
      const meta = entityMetaStore.projects[pv.project.id];
      const name = (meta?.customName || pv.project.name || "").toLowerCase();
      const root = (pv.project.workspace_root || "").toLowerCase();
      return name.includes(q) || root.includes(q);
    });
  }, [archiveFilter, archiveQuery, archivedProjects, entityMetaStore.projects]);

  const filteredArchivedThreads = useMemo(() => {
    if (archiveFilter === "projects") return [];
    const q = archiveQuery.trim().toLowerCase();
    if (!q) return archivedThreads;
    return archivedThreads.filter((th) => {
      const meta = entityMetaStore.threads[th.summary.thread_id];
      const title = (meta?.customName || deriveThreadTitle(th)).toLowerCase();
      const dir = (th.summary.workspace_dir || "").toLowerCase();
      return title.includes(q) || dir.includes(q);
    });
  }, [archiveFilter, archiveQuery, archivedThreads, entityMetaStore.threads]);

  const restoreEntity = (kind: EntityMetaKind, id: string, label: string) => {
    const existing = kind === "project" ? entityMetaStore.projects[id] : entityMetaStore.threads[id];
    const next = setEntityMeta(kind, id, {
      ...existing,
      archived: false,
      archivedAt: undefined,
    });
    onEntityMetaChange(next);
    onNotify?.(`Restored ${kind}: ${label}`);
  };

  const restoreAll = () => {
    let next = entityMetaStore;
    for (const pv of archivedProjects) {
      next = setEntityMeta("project", pv.project.id, {
        ...next.projects[pv.project.id],
        archived: false,
        archivedAt: undefined,
      });
    }
    for (const th of archivedThreads) {
      next = setEntityMeta("thread", th.summary.thread_id, {
        ...next.threads[th.summary.thread_id],
        archived: false,
        archivedAt: undefined,
      });
    }
    onEntityMetaChange(next);
    onNotify?.(`Restored ${totalArchived} archived item(s)`);
  };

  const refreshExternal = async () => {
    setLoadingExternal(true);
    try {
      const list = await discoverExternalChats();
      setExternalChats(list);
    } catch (err) {
      onNotify?.(err instanceof Error ? err.message : "Failed to scan local chats", true);
    } finally {
      setLoadingExternal(false);
    }
  };

  useEffect(() => {
    if (subTab === "import" && externalChats.length === 0 && !loadingExternal) {
      void refreshExternal();
    }
  }, [subTab]);

  const chatKey = (c: ExternalChatSummary) => `${c.source}:${c.file_path}`;

  const filteredExternal = useMemo(() => {
    const q = importQuery.trim().toLowerCase();
    return externalChats.filter((c) => {
      if (sourceFilter !== "all" && c.source !== sourceFilter) return false;
      if (!q) return true;
      return (
        c.title.toLowerCase().includes(q) ||
        (c.workspace_dir ?? "").toLowerCase().includes(q) ||
        c.source.toLowerCase().includes(q)
      );
    });
  }, [externalChats, importQuery, sourceFilter]);

  const selectedChats = useMemo(
    () => filteredExternal.filter((c) => selectedKeys[chatKey(c)]),
    [filteredExternal, selectedKeys],
  );

  const resolveWorkspaceForChat = (c: ExternalChatSummary): string | null => {
    const key = chatKey(c);
    if (folderOverrides[key]?.trim()) return folderOverrides[key].trim();
    if (!useDetectedFolder && globalOverrideFolder.trim()) return globalOverrideFolder.trim();
    if (c.workspace_dir?.trim()) return c.workspace_dir.trim();
    if (globalOverrideFolder.trim()) return globalOverrideFolder.trim();
    return null;
  };

  const handleImportSingle = async (c: ExternalChatSummary) => {
    const key = chatKey(c);
    setImportingKey(key);
    try {
      const messages = await readExternalChat(c.source, c.file_path);
      if (messages.length === 0) {
        onNotify?.(`No user/assistant messages found in "${c.title}"`, true);
        return;
      }
      await onImportChat({
        title: c.title,
        workspaceDir: resolveWorkspaceForChat(c),
        source: c.source,
        messages,
      });
      setSelectedKeys((prev) => {
        const next = { ...prev };
        delete next[key];
        return next;
      });
    } catch (err) {
      onNotify?.(err instanceof Error ? err.message : "Import failed", true);
    } finally {
      setImportingKey(null);
    }
  };

  const handleImportSelected = async () => {
    if (selectedChats.length === 0) return;
    setBulkImporting(true);
    let ok = 0;
    for (const c of selectedChats) {
      try {
        const messages = await readExternalChat(c.source, c.file_path);
        if (messages.length === 0) continue;
        await onImportChat({
          title: c.title,
          workspaceDir: resolveWorkspaceForChat(c),
          source: c.source,
          messages,
        });
        ok += 1;
      } catch {
        onNotify?.(`Skipped "${c.title}" due to import error`, true);
      }
    }
    setSelectedKeys({});
    setBulkImporting(false);
    onNotify?.(`Imported ${ok} of ${selectedChats.length} chat(s) into DarkHorse`);
  };

  return (
    <div className="flex h-full min-h-0 w-full flex-col overflow-hidden">
      <div className="flex shrink-0 flex-wrap items-center justify-between gap-3 border-b border-[#2D313A] px-6 py-3">
        <div className="flex items-center gap-1.5">
          <button
            type="button"
            onClick={() => setSubTab("archived")}
            className={`inline-flex items-center gap-2 rounded-lg px-3 py-1.5 text-[13px] font-medium transition ${
              subTab === "archived"
                ? "bg-[#262A32] text-[#ECEEF2]"
                : "text-[#9AA2B1] hover:bg-[#202329] hover:text-[#ECEEF2]"
            }`}
          >
            <Archive className="h-3.5 w-3.5" />
            <span>Archived</span>
            <span className="rounded-full bg-white/[0.08] px-1.5 py-0.5 font-mono text-[10px]">
              {totalArchived}
            </span>
          </button>
          <button
            type="button"
            onClick={() => setSubTab("import")}
            className={`inline-flex items-center gap-2 rounded-lg px-3 py-1.5 text-[13px] font-medium transition ${
              subTab === "import"
                ? "bg-[#262A32] text-[#ECEEF2]"
                : "text-[#9AA2B1] hover:bg-[#202329] hover:text-[#ECEEF2]"
            }`}
          >
            <Download className="h-3.5 w-3.5" />
            <span>Import External Chats</span>
          </button>
        </div>

        {subTab === "archived" && totalArchived > 0 && (
          <button
            type="button"
            onClick={restoreAll}
            className="inline-flex items-center gap-1.5 rounded-lg border border-[#2D313A] bg-[#202329] px-3 py-1.5 text-[12px] text-[#ECEEF2] transition hover:bg-[#262A32]"
          >
            <ArchiveRestore className="h-3.5 w-3.5" />
            <span>Restore All</span>
          </button>
        )}

        {subTab === "import" && (
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={() => void refreshExternal()}
              disabled={loadingExternal}
              className="inline-flex items-center gap-1.5 rounded-lg border border-[#2D313A] bg-[#202329] px-3 py-1.5 text-[12px] text-[#ECEEF2] transition hover:bg-[#262A32] disabled:opacity-50"
            >
              <RefreshCw className={`h-3.5 w-3.5 ${loadingExternal ? "animate-spin" : ""}`} />
              <span>Rescan Local Tools</span>
            </button>
            {selectedChats.length > 0 && (
              <button
                type="button"
                onClick={() => void handleImportSelected()}
                disabled={bulkImporting}
                className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-500 px-3 py-1.5 text-[12px] font-semibold text-white transition hover:bg-indigo-400 disabled:opacity-50"
              >
                <Download className="h-3.5 w-3.5" />
                <span>{bulkImporting ? "Importing…" : `Import Selected (${selectedChats.length})`}</span>
              </button>
            )}
          </div>
        )}
      </div>

      {subTab === "archived" ? (
        <div className="flex min-h-0 flex-1 flex-col overflow-hidden">
          <div className="flex shrink-0 flex-wrap items-center gap-2.5 border-b border-[#2D313A]/70 px-6 py-3">
            <div className="relative min-w-[220px] flex-1">
              <Search className="pointer-events-none absolute left-3 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-[#687080]" />
              <input
                type="text"
                value={archiveQuery}
                onChange={(e) => setArchiveQuery(e.target.value)}
                placeholder="Search archived projects & chats…"
                className="w-full rounded-lg border border-[#2D313A] bg-[#141518] py-1.5 pl-8 pr-3 text-[13px] text-[#ECEEF2] outline-none focus:border-indigo-400"
              />
            </div>
            {(["all", "projects", "threads"] as const).map((f) => (
              <button
                key={f}
                type="button"
                onClick={() => setArchiveFilter(f)}
                className={`rounded-lg border px-2.5 py-1 text-[12px] capitalize transition ${
                  archiveFilter === f
                    ? "border-indigo-400/50 bg-indigo-500/20 text-indigo-200"
                    : "border-[#2D313A] bg-[#1A1C21] text-[#9AA2B1] hover:text-[#ECEEF2]"
                }`}
              >
                {f}
              </button>
            ))}
          </div>

          <div className="min-h-0 flex-1 overflow-y-auto px-6 py-4">
            {filteredArchivedProjects.length === 0 && filteredArchivedThreads.length === 0 ? (
              <div className="flex flex-col items-center justify-center rounded-xl border border-dashed border-[#2D313A] py-16 text-center">
                <Archive className="mb-3 h-8 w-8 text-[#687080]" />
                <p className="text-sm font-medium text-[#ECEEF2]">No archived chats or projects</p>
                <p className="mt-1 max-w-md text-xs text-[#687080]">
                  Hover over any project or thread in the sidebar and click the archive box icon to move it here without deleting its history.
                </p>
              </div>
            ) : (
              <div className="space-y-5">
                {filteredArchivedProjects.length > 0 && (
                  <section>
                    <h3 className="mb-2 text-[11px] font-semibold uppercase tracking-wider text-[#687080]">
                      Archived Projects ({filteredArchivedProjects.length})
                    </h3>
                    <div className="divide-y divide-[#2D313A]/60 rounded-xl border border-[#2D313A] bg-[#16181D]">
                      {filteredArchivedProjects.map((pv) => {
                        const meta = entityMetaStore.projects[pv.project.id];
                        const name = meta?.customName?.trim() || folderBasename(pv.project.workspace_root || pv.project.name);
                        const Icon = getEntityIconDef(meta?.icon)?.Icon ?? Folder;
                        const color = getEntityColorDef(meta?.color);
                        const threadCount = pv.sessions.reduce((acc, s) => acc + s.threads.length, 0);
                        return (
                          <div key={pv.project.id} className="flex items-center justify-between gap-4 px-4 py-3">
                            <div className="flex min-w-0 items-center gap-3">
                              <Icon className={`h-4 w-4 shrink-0 ${color.textClass}`} />
                              <div className="min-w-0">
                                <div className="truncate text-[13px] font-medium text-[#ECEEF2]">{name}</div>
                                <div className="truncate font-mono text-[11px] text-[#687080]">
                                  {pv.project.workspace_root} · {threadCount} thread{threadCount === 1 ? "" : "s"}
                                  {meta?.archivedAt ? ` · archived ${formatDateShort(meta.archivedAt)}` : ""}
                                </div>
                              </div>
                            </div>
                            <div className="flex shrink-0 items-center gap-2">
                              <button
                                type="button"
                                onClick={() => {
                                  restoreEntity("project", pv.project.id, name);
                                  onOpenProject(pv.project.id);
                                }}
                                className="inline-flex items-center gap-1 rounded-lg border border-[#2D313A] bg-[#202329] px-2.5 py-1 text-[12px] text-[#ECEEF2] transition hover:bg-[#262A32]"
                              >
                                <ExternalLink className="h-3 w-3" />
                                <span>Open</span>
                              </button>
                              <button
                                type="button"
                                onClick={() => restoreEntity("project", pv.project.id, name)}
                                className="inline-flex items-center gap-1 rounded-lg border border-indigo-400/40 bg-indigo-500/15 px-2.5 py-1 text-[12px] text-indigo-200 transition hover:bg-indigo-500/25"
                              >
                                <ArchiveRestore className="h-3 w-3" />
                                <span>Restore</span>
                              </button>
                            </div>
                          </div>
                        );
                      })}
                    </div>
                  </section>
                )}

                {filteredArchivedThreads.length > 0 && (
                  <section>
                    <h3 className="mb-2 text-[11px] font-semibold uppercase tracking-wider text-[#687080]">
                      Archived Threads ({filteredArchivedThreads.length})
                    </h3>
                    <div className="divide-y divide-[#2D313A]/60 rounded-xl border border-[#2D313A] bg-[#16181D]">
                      {filteredArchivedThreads.map((th) => {
                        const id = th.summary.thread_id;
                        const meta = entityMetaStore.threads[id];
                        const title = meta?.customName?.trim() || deriveThreadTitle(th);
                        const Icon = getEntityIconDef(meta?.icon)?.Icon ?? MessageSquare;
                        const color = getEntityColorDef(meta?.color);
                        return (
                          <div key={id} className="flex items-center justify-between gap-4 px-4 py-3">
                            <div className="flex min-w-0 items-center gap-3">
                              <Icon className={`h-4 w-4 shrink-0 ${color.textClass}`} />
                              <div className="min-w-0">
                                <div className="truncate text-[13px] font-medium text-[#ECEEF2]">{title}</div>
                                <div className="truncate font-mono text-[11px] text-[#687080]">
                                  {th.summary.workspace_dir || "Standalone"} · {th.items.length} items
                                  {meta?.archivedAt ? ` · archived ${formatDateShort(meta.archivedAt)}` : ""}
                                </div>
                              </div>
                            </div>
                            <div className="flex shrink-0 items-center gap-2">
                              <button
                                type="button"
                                onClick={() => {
                                  restoreEntity("thread", id, title);
                                  onOpenThread(id);
                                }}
                                className="inline-flex items-center gap-1 rounded-lg border border-[#2D313A] bg-[#202329] px-2.5 py-1 text-[12px] text-[#ECEEF2] transition hover:bg-[#262A32]"
                              >
                                <ExternalLink className="h-3 w-3" />
                                <span>Open</span>
                              </button>
                              <button
                                type="button"
                                onClick={() => restoreEntity("thread", id, title)}
                                className="inline-flex items-center gap-1 rounded-lg border border-indigo-400/40 bg-indigo-500/15 px-2.5 py-1 text-[12px] text-indigo-200 transition hover:bg-indigo-500/25"
                              >
                                <ArchiveRestore className="h-3 w-3" />
                                <span>Restore</span>
                              </button>
                            </div>
                          </div>
                        );
                      })}
                    </div>
                  </section>
                )}
              </div>
            )}
          </div>
        </div>
      ) : (
        <div className="flex min-h-0 flex-1 flex-col overflow-hidden">
          <div className="shrink-0 space-y-2.5 border-b border-[#2D313A]/70 px-6 py-3">
            <div className="flex flex-wrap items-center gap-2">
              <div className="relative min-w-[220px] flex-1">
                <Search className="pointer-events-none absolute left-3 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-[#687080]" />
                <input
                  type="text"
                  value={importQuery}
                  onChange={(e) => setImportQuery(e.target.value)}
                  placeholder="Filter discovered chats by title or project folder…"
                  className="w-full rounded-lg border border-[#2D313A] bg-[#141518] py-1.5 pl-8 pr-3 text-[13px] text-[#ECEEF2] outline-none focus:border-indigo-400"
                />
              </div>
              {["all", "claude", "codex", "opencode", "antigravity", "freebuff"].map((src) => (
                <button
                  key={src}
                  type="button"
                  onClick={() => setSourceFilter(src)}
                  className={`rounded-lg border px-2.5 py-1 text-[12px] transition ${
                    sourceFilter === src
                      ? "border-indigo-400/50 bg-indigo-500/20 text-indigo-200"
                      : "border-[#2D313A] bg-[#1A1C21] text-[#9AA2B1] hover:text-[#ECEEF2]"
                  }`}
                >
                  {src === "all" ? "All" : (SOURCE_LABELS[src]?.label ?? src)}
                </button>
              ))}
            </div>

            <div className="flex flex-wrap items-center gap-3 rounded-lg border border-[#2D313A] bg-[#141518] px-3 py-2 text-[12px]">
              <label className="inline-flex cursor-pointer items-center gap-2 text-[#ECEEF2]">
                <input
                  type="checkbox"
                  checked={useDetectedFolder}
                  onChange={(e) => setUseDetectedFolder(e.target.checked)}
                  className="accent-indigo-500"
                />
                <span>Auto-link each chat&apos;s detected project folder</span>
              </label>
              <div className="flex min-w-[240px] flex-1 items-center gap-1.5">
                <input
                  type="text"
                  value={globalOverrideFolder}
                  onChange={(e) => setGlobalOverrideFolder(e.target.value)}
                  placeholder={useDetectedFolder ? "Fallback project folder (optional)…" : "Target project folder for imported chats…"}
                  className="min-w-0 flex-1 rounded-md border border-[#2D313A] bg-[#191B1F] px-2.5 py-1 font-mono text-[11px] text-[#ECEEF2] outline-none focus:border-indigo-400"
                />
                <button
                  type="button"
                  onClick={() => {
                    void pickFolder().then((picked) => {
                      if (picked) setGlobalOverrideFolder(picked);
                    });
                  }}
                  className="inline-flex items-center gap-1 rounded-md border border-[#2D313A] bg-[#202329] px-2.5 py-1 text-[11px] text-[#ECEEF2] transition hover:bg-[#262A32]"
                >
                  <FolderOpen className="h-3.5 w-3.5" />
                  <span>Browse</span>
                </button>
              </div>
            </div>
          </div>

          <div className="min-h-0 flex-1 overflow-y-auto px-6 py-4">
            {loadingExternal ? (
              <div className="py-16 text-center text-xs text-[#9AA2B1]">
                Scanning Claude Code, Codex, OpenCode, Antigravity, and Freebuff sessions…
              </div>
            ) : filteredExternal.length === 0 ? (
              <div className="flex flex-col items-center justify-center rounded-xl border border-dashed border-[#2D313A] py-16 text-center">
                <Download className="mb-3 h-8 w-8 text-[#687080]" />
                <p className="text-sm font-medium text-[#ECEEF2]">No local chats matched</p>
                <p className="mt-1 max-w-md text-xs text-[#687080]">
                  Click Rescan Local Tools or switch the provider filter to browse sessions from Claude Code, Codex, OpenCode, Antigravity, and Freebuff.
                </p>
              </div>
            ) : (
              <div className="divide-y divide-[#2D313A]/60 rounded-xl border border-[#2D313A] bg-[#16181D]">
                {filteredExternal.map((c) => {
                  const key = chatKey(c);
                  const checked = Boolean(selectedKeys[key]);
                  const badge = SOURCE_LABELS[c.source] ?? {
                    label: c.source,
                    badgeClass: "bg-slate-500/15 text-slate-300 border-slate-500/30",
                  };
                  const resolvedDir = resolveWorkspaceForChat(c);
                  return (
                    <div key={key} className="flex flex-wrap items-center justify-between gap-3 px-4 py-3">
                      <div className="flex min-w-0 flex-1 items-start gap-3">
                        <button
                          type="button"
                          onClick={() => setSelectedKeys((prev) => ({ ...prev, [key]: !prev[key] }))}
                          aria-label={`Select ${c.title}`}
                          className={`mt-0.5 flex h-4 w-4 shrink-0 items-center justify-center rounded border transition ${
                            checked
                              ? "border-indigo-400 bg-indigo-500 text-white"
                              : "border-[#3B404C] bg-[#141518]"
                          }`}
                        >
                          {checked && <Check className="h-3 w-3" />}
                        </button>
                        <div className="min-w-0 flex-1">
                          <div className="flex flex-wrap items-center gap-2">
                            <span className={`rounded border px-1.5 py-0.5 font-mono text-[10px] font-semibold ${badge.badgeClass}`}>
                              {badge.label}
                            </span>
                            <span className="truncate text-[13px] font-medium text-[#ECEEF2]">{c.title}</span>
                          </div>
                          <div className="mt-1 flex flex-wrap items-center gap-2 font-mono text-[11px] text-[#687080]">
                            <input
                              type="text"
                              value={folderOverrides[key] ?? resolvedDir ?? ""}
                              onChange={(e) =>
                                setFolderOverrides((prev) => ({ ...prev, [key]: e.target.value }))
                              }
                              placeholder="Set project folder…"
                              className="min-w-[200px] max-w-md flex-1 rounded border border-[#2D313A] bg-[#141518] px-2 py-0.5 font-mono text-[11px] text-[#9AA2B1] outline-none focus:border-indigo-400 focus:text-[#ECEEF2]"
                            />
                            {c.message_count > 0 && <span>{c.message_count} msgs</span>}
                            <span>{formatDateShort(c.updated_at)}</span>
                          </div>
                        </div>
                      </div>
                      <button
                        type="button"
                        disabled={importingKey === key || bulkImporting}
                        onClick={() => void handleImportSingle(c)}
                        className="inline-flex shrink-0 items-center gap-1.5 rounded-lg border border-indigo-400/40 bg-indigo-500/15 px-3 py-1.5 text-[12px] font-medium text-indigo-200 transition hover:bg-indigo-500/25 disabled:opacity-50"
                      >
                        <Download className="h-3.5 w-3.5" />
                        <span>{importingKey === key ? "Importing…" : "Import"}</span>
                      </button>
                    </div>
                  );
                })}
              </div>
            )}
          </div>
        </div>
      )}
    </div>
  );
}
