import { useCallback, useEffect, useMemo, useState } from "react";
import {
  Check,
  Download,
  Plus,
  Power,
  RefreshCw,
  Search,
  Trash2,
  Webhook,
  X,
} from "lucide-react";
import { hooksDiscover } from "../lib/tauri";
import type { HookConfig } from "../lib/types";

interface HooksSettingsPanelProps {
  hooks: HookConfig[];
  workspacePath?: string | null;
  onRefreshHooks: () => Promise<void>;
  onSaveHook: (hook: HookConfig) => Promise<void>;
  onImportHooks: (hooks: HookConfig[]) => Promise<void>;
  onToggleHook: (id: string, enabled: boolean) => Promise<void>;
  onDeleteHook: (id: string) => Promise<void>;
  onNotify?: (message: string, isError?: boolean) => void;
}

const HOOK_EVENTS = [
  "SessionStart",
  "UserPromptSubmit",
  "PreToolUse",
  "PostToolUse",
  "Stop",
  "PreCompact",
  "Notification",
];

const SOURCE_BADGES: Record<string, { label: string; cls: string }> = {
  claude: { label: "Claude Code", cls: "border-amber-500/30 bg-amber-500/15 text-amber-300" },
  antigravity: {
    label: "Antigravity",
    cls: "border-violet-500/30 bg-violet-500/15 text-violet-300",
  },
  gemini: { label: "Gemini CLI", cls: "border-sky-500/30 bg-sky-500/15 text-sky-300" },
  codex: { label: "Codex CLI", cls: "border-emerald-500/30 bg-emerald-500/15 text-emerald-300" },
  agents: { label: "Agents", cls: "border-indigo-500/30 bg-indigo-500/15 text-indigo-300" },
  workspace: { label: "Workspace", cls: "border-cyan-500/30 bg-cyan-500/15 text-cyan-300" },
  custom: { label: "Custom", cls: "border-[#2D313A] bg-[#202329] text-[#9AA2B1]" },
};

function hookDedupKey(h: Pick<HookConfig, "event" | "matcher" | "command">): string {
  return `${h.event.trim().toLowerCase()}|${(h.matcher ?? "").trim().toLowerCase()}|${h.command.trim()}`;
}

export function HooksSettingsPanel({
  hooks,
  workspacePath,
  onRefreshHooks,
  onSaveHook,
  onImportHooks,
  onToggleHook,
  onDeleteHook,
  onNotify,
}: HooksSettingsPanelProps) {
  const [pageTab, setPageTab] = useState<"configured" | "detected">("configured");
  const [discovered, setDiscovered] = useState<HookConfig[]>([]);
  const [scanning, setScanning] = useState(false);
  const [refreshing, setRefreshing] = useState(false);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [importingAll, setImportingAll] = useState(false);
  const [query, setQuery] = useState("");
  const [addOpen, setAddOpen] = useState(false);

  const [draftName, setDraftName] = useState("");
  const [draftEvent, setDraftEvent] = useState("PreToolUse");
  const [draftMatcher, setDraftMatcher] = useState("");
  const [draftCommand, setDraftCommand] = useState("");
  const [draftDescription, setDraftDescription] = useState("");
  const [savingDraft, setSavingDraft] = useState(false);

  const scanMachine = useCallback(async () => {
    setScanning(true);
    try {
      const found = await hooksDiscover(workspacePath);
      setDiscovered(found);
    } catch (err) {
      onNotify?.(err instanceof Error ? err.message : String(err), true);
    } finally {
      setScanning(false);
    }
  }, [onNotify, workspacePath]);

  useEffect(() => {
    void scanMachine();
  }, [scanMachine]);

  const handleRefreshAll = async () => {
    if (refreshing) return;
    setRefreshing(true);
    try {
      await Promise.all([onRefreshHooks(), scanMachine()]);
    } finally {
      setRefreshing(false);
    }
  };

  const installedKeys = useMemo(() => new Set(hooks.map(hookDedupKey)), [hooks]);

  const unimportedDiscovered = useMemo(
    () => discovered.filter((h) => !installedKeys.has(hookDedupKey(h))),
    [discovered, installedKeys],
  );

  const matchesQuery = useCallback(
    (h: HookConfig) => {
      const q = query.trim().toLowerCase();
      if (!q) return true;
      return (
        h.name.toLowerCase().includes(q) ||
        h.event.toLowerCase().includes(q) ||
        (h.matcher ?? "").toLowerCase().includes(q) ||
        h.command.toLowerCase().includes(q) ||
        h.source.toLowerCase().includes(q)
      );
    },
    [query],
  );

  const filteredHooks = useMemo(() => hooks.filter(matchesQuery), [hooks, matchesQuery]);
  const filteredDiscovered = useMemo(
    () => discovered.filter(matchesQuery),
    [discovered, matchesQuery],
  );

  const enabledCount = hooks.filter((h) => h.enabled).length;

  const handleToggle = async (hook: HookConfig) => {
    setBusyId(hook.id);
    try {
      await onToggleHook(hook.id, !hook.enabled);
    } finally {
      setBusyId(null);
    }
  };

  const handleDelete = async (hook: HookConfig) => {
    setBusyId(hook.id);
    try {
      await onDeleteHook(hook.id);
    } finally {
      setBusyId(null);
    }
  };

  const handleImportOne = async (hook: HookConfig) => {
    setBusyId(hook.id);
    try {
      await onImportHooks([hook]);
    } finally {
      setBusyId(null);
    }
  };

  const handleImportAll = async () => {
    if (unimportedDiscovered.length === 0 || importingAll) return;
    setImportingAll(true);
    try {
      await onImportHooks(unimportedDiscovered);
    } finally {
      setImportingAll(false);
    }
  };

  const handleCreateCustom = async () => {
    if (!draftCommand.trim() || !draftEvent.trim() || savingDraft) return;
    setSavingDraft(true);
    try {
      await onSaveHook({
        id: `hook-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`,
        name: draftName.trim() || draftEvent.trim(),
        event: draftEvent.trim(),
        matcher: draftMatcher.trim() || null,
        command: draftCommand.trim(),
        enabled: true,
        source: "custom",
        source_path: null,
        description: draftDescription.trim() || null,
      });
      setDraftName("");
      setDraftMatcher("");
      setDraftCommand("");
      setDraftDescription("");
      setAddOpen(false);
      setPageTab("configured");
    } finally {
      setSavingDraft(false);
    }
  };

  return (
    <div className="h-full w-full overflow-y-auto bg-[#0b0c10] p-6">
      <div className="w-full space-y-5">
        <div className="flex flex-wrap items-center justify-between gap-4 border-b border-white/[0.07] pb-4">
          <div>
            <div className="flex items-center gap-2">
              <Webhook className="h-5 w-5 text-indigo-400" />
              <h1 className="text-lg font-semibold text-white">Lifecycle Hooks</h1>
              <span className="rounded-full border border-white/[0.08] bg-[#141720] px-2 py-0.5 font-mono text-[11px] text-slate-300">
                {enabledCount} enabled · {hooks.length} configured · {discovered.length} detected
              </span>
            </div>
            <p className="mt-1 text-xs text-slate-400">
              Manage shell hooks for lifecycle events, import hooks already installed on this
              machine, and toggle them on demand from any thread.
            </p>
          </div>

          <div className="flex shrink-0 items-center gap-2">
            <button
              type="button"
              onClick={() => setAddOpen((prev) => !prev)}
              className="inline-flex shrink-0 items-center gap-1.5 rounded-lg bg-[#ECEEF2] px-3 py-1.5 text-xs font-semibold text-[#141518] transition hover:bg-white"
            >
              <Plus className="h-3.5 w-3.5" />
              <span>Add Hook</span>
            </button>
            <button
              type="button"
              disabled={refreshing || scanning}
              onClick={() => void handleRefreshAll()}
              className="inline-flex shrink-0 items-center gap-1.5 rounded-lg border border-white/[0.1] bg-[#141720] px-3 py-1.5 text-xs font-medium text-slate-200 transition hover:bg-[#1b1f2b] disabled:opacity-50"
            >
              <RefreshCw className={`h-3.5 w-3.5 ${refreshing || scanning ? "animate-spin" : ""}`} />
              <span>Refresh</span>
            </button>
          </div>
        </div>

        {addOpen && (
          <section className="w-full rounded-xl border border-indigo-400/30 bg-[#141720] p-4">
            <div className="mb-3 flex items-center justify-between">
              <span className="text-[13px] font-semibold text-[#ECEEF2]">New Custom Hook</span>
              <button
                type="button"
                onClick={() => setAddOpen(false)}
                className="rounded p-1 text-[#9AA2B1] hover:bg-[#262A32] hover:text-[#ECEEF2]"
              >
                <X className="h-4 w-4" />
              </button>
            </div>
            <div className="grid grid-cols-1 gap-3 md:grid-cols-3">
              <div>
                <label className="mb-1 block text-[11.5px] text-[#9AA2B1]">Name</label>
                <input
                  type="text"
                  value={draftName}
                  onChange={(e) => setDraftName(e.target.value)}
                  placeholder="e.g. Format on Edit"
                  className="w-full rounded-lg border border-[#2D313A] bg-[#0b0c10] px-3 py-1.5 text-[12.5px] text-[#ECEEF2] outline-none focus:border-indigo-400"
                />
              </div>
              <div>
                <label className="mb-1 block text-[11.5px] text-[#9AA2B1]">Event</label>
                <select
                  value={draftEvent}
                  onChange={(e) => setDraftEvent(e.target.value)}
                  className="w-full rounded-lg border border-[#2D313A] bg-[#0b0c10] px-3 py-1.5 text-[12.5px] text-[#ECEEF2] outline-none focus:border-indigo-400"
                >
                  {HOOK_EVENTS.map((ev) => (
                    <option key={ev} value={ev}>
                      {ev}
                    </option>
                  ))}
                </select>
              </div>
              <div>
                <label className="mb-1 block text-[11.5px] text-[#9AA2B1]">
                  Matcher <span className="text-[#687080]">(optional)</span>
                </label>
                <input
                  type="text"
                  value={draftMatcher}
                  onChange={(e) => setDraftMatcher(e.target.value)}
                  placeholder="e.g. Bash|Write or *"
                  className="w-full rounded-lg border border-[#2D313A] bg-[#0b0c10] px-3 py-1.5 font-mono text-[12px] text-[#ECEEF2] outline-none focus:border-indigo-400"
                />
              </div>
            </div>
            <div className="mt-3 grid grid-cols-1 gap-3 md:grid-cols-2">
              <div>
                <label className="mb-1 block text-[11.5px] text-[#9AA2B1]">Command</label>
                <input
                  type="text"
                  value={draftCommand}
                  onChange={(e) => setDraftCommand(e.target.value)}
                  placeholder="e.g. node ~/.agents/hooks/guard.mjs"
                  className="w-full rounded-lg border border-[#2D313A] bg-[#0b0c10] px-3 py-1.5 font-mono text-[12px] text-[#ECEEF2] outline-none focus:border-indigo-400"
                />
              </div>
              <div>
                <label className="mb-1 block text-[11.5px] text-[#9AA2B1]">
                  Description <span className="text-[#687080]">(optional)</span>
                </label>
                <input
                  type="text"
                  value={draftDescription}
                  onChange={(e) => setDraftDescription(e.target.value)}
                  placeholder="What this hook checks or automates"
                  className="w-full rounded-lg border border-[#2D313A] bg-[#0b0c10] px-3 py-1.5 text-[12.5px] text-[#ECEEF2] outline-none focus:border-indigo-400"
                />
              </div>
            </div>
            <div className="mt-3 flex justify-end gap-2">
              <button
                type="button"
                onClick={() => setAddOpen(false)}
                className="rounded-lg border border-[#2D313A] px-3 py-1.5 text-[12px] text-[#9AA2B1] hover:bg-[#262A32] hover:text-[#ECEEF2]"
              >
                Cancel
              </button>
              <button
                type="button"
                disabled={!draftCommand.trim() || savingDraft}
                onClick={() => void handleCreateCustom()}
                className="rounded-lg bg-indigo-500 px-3.5 py-1.5 text-[12px] font-semibold text-white hover:bg-indigo-400 disabled:opacity-45"
              >
                {savingDraft ? "Saving…" : "Save Hook"}
              </button>
            </div>
          </section>
        )}

        <section className="flex flex-col gap-3 lg:flex-row lg:items-center lg:justify-between">
          <div className="inline-flex shrink-0 items-center gap-1 rounded-lg border border-white/[0.08] bg-[#141720] p-1">
            <button
              type="button"
              onClick={() => setPageTab("configured")}
              className={`inline-flex items-center gap-1.5 rounded-md px-3 py-1.5 text-xs font-medium transition ${
                pageTab === "configured"
                  ? "bg-indigo-500/25 text-indigo-100"
                  : "text-slate-400 hover:text-slate-200"
              }`}
            >
              <span>Configured</span>
              <span className="rounded bg-white/[0.08] px-1.5 py-0.5 font-mono text-[10px]">
                {hooks.length}
              </span>
            </button>
            <button
              type="button"
              onClick={() => setPageTab("detected")}
              className={`inline-flex items-center gap-1.5 rounded-md px-3 py-1.5 text-xs font-medium transition ${
                pageTab === "detected"
                  ? "bg-indigo-500/25 text-indigo-100"
                  : "text-slate-400 hover:text-slate-200"
              }`}
            >
              <span>Import from Machine</span>
              <span className="rounded bg-white/[0.08] px-1.5 py-0.5 font-mono text-[10px]">
                {discovered.length}
              </span>
            </button>
          </div>

          <div className="flex min-w-0 flex-1 items-center gap-2 rounded-lg border border-white/[0.08] bg-[#141720] px-3 py-2">
            <Search className="h-4 w-4 shrink-0 text-slate-400" />
            <input
              type="text"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="Search hooks by name, event, matcher, command, or source…"
              className="w-full bg-transparent text-xs text-white outline-none placeholder:text-slate-500"
            />
          </div>
        </section>

        {pageTab === "configured" && (
          <section className="w-full space-y-3">
            {filteredHooks.length === 0 ? (
              <div className="w-full rounded-xl border border-dashed border-white/[0.08] bg-[#11131a] px-5 py-8 text-center text-xs text-slate-400">
                {hooks.length === 0 ? (
                  <div className="space-y-2">
                    <p>No hooks configured yet.</p>
                    {unimportedDiscovered.length > 0 && (
                      <button
                        type="button"
                        onClick={() => setPageTab("detected")}
                        className="inline-flex items-center gap-1.5 rounded-lg border border-indigo-400/40 bg-indigo-500/15 px-3 py-1.5 text-xs font-semibold text-indigo-200 hover:bg-indigo-500/25"
                      >
                        <Download className="h-3.5 w-3.5" />
                        <span>View {unimportedDiscovered.length} Detected Machine Hook(s)</span>
                      </button>
                    )}
                  </div>
                ) : (
                  `No hooks match "${query}".`
                )}
              </div>
            ) : (
              <div className="w-full divide-y divide-[#2D313A]/70 rounded-lg border border-[#2D313A] bg-[#141518]">
                {filteredHooks.map((hook) => {
                  const badge = SOURCE_BADGES[hook.source] ?? SOURCE_BADGES.custom;
                  const isBusy = busyId === hook.id;
                  return (
                    <div
                      key={hook.id}
                      className="flex items-center justify-between gap-4 px-3.5 py-2.5 transition hover:bg-[#202329]"
                    >
                      <div className="min-w-0 flex-1">
                        <div className="flex flex-wrap items-center gap-2">
                          <span className="truncate text-[13px] font-medium text-[#ECEEF2]">
                            {hook.name}
                          </span>
                          <span className="rounded border border-indigo-400/30 bg-indigo-500/15 px-1.5 py-0.5 font-mono text-[10px] font-medium text-indigo-200">
                            {hook.event}
                          </span>
                          {hook.matcher && (
                            <span className="rounded bg-[#262A32] px-1.5 py-0.5 font-mono text-[10px] text-[#9AA2B1]">
                              {hook.matcher}
                            </span>
                          )}
                          <span
                            className={`inline-flex items-center rounded border px-1.5 py-0.5 text-[10px] font-medium ${badge.cls}`}
                          >
                            {badge.label}
                          </span>
                          <span
                            className={`inline-flex items-center gap-1 text-[10.5px] font-medium ${
                              hook.enabled ? "text-emerald-300" : "text-[#9AA2B1]"
                            }`}
                          >
                            <span
                              className={`h-1.5 w-1.5 rounded-full ${
                                hook.enabled ? "bg-emerald-400" : "bg-slate-600"
                              }`}
                            />
                            {hook.enabled ? "Enabled" : "Disabled"}
                          </span>
                        </div>
                        <p
                          className="mt-0.5 truncate font-mono text-[11.5px] text-[#9AA2B1]"
                          title={hook.command}
                        >
                          {hook.command}
                        </p>
                      </div>
                      <div className="flex shrink-0 items-center gap-1.5">
                        <button
                          type="button"
                          disabled={isBusy}
                          onClick={() => void handleToggle(hook)}
                          className={`inline-flex items-center gap-1 whitespace-nowrap rounded-md border px-2.5 py-1 text-[11.5px] font-medium transition disabled:opacity-50 ${
                            hook.enabled
                              ? "border-amber-500/30 bg-amber-500/10 text-amber-200 hover:bg-amber-500/20"
                              : "border-emerald-500/30 bg-emerald-500/10 text-emerald-200 hover:bg-emerald-500/20"
                          }`}
                        >
                          <Power className="h-3 w-3 shrink-0" />
                          {isBusy ? "Working…" : hook.enabled ? "Disable" : "Enable"}
                        </button>
                        <button
                          type="button"
                          disabled={isBusy}
                          onClick={() => void handleDelete(hook)}
                          title="Delete hook"
                          className="inline-flex items-center justify-center rounded-md border border-rose-500/30 bg-rose-500/10 p-1.5 text-rose-200 transition hover:bg-rose-500/20 disabled:opacity-50"
                        >
                          <Trash2 className="h-3.5 w-3.5 shrink-0" />
                        </button>
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </section>
        )}

        {pageTab === "detected" && (
          <section className="w-full space-y-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <p className="text-xs text-slate-400">
                Scanned from Claude Code, Antigravity, Gemini CLI, Codex, and this workspace.
              </p>
              <div className="flex items-center gap-2">
                {unimportedDiscovered.length > 0 && (
                  <button
                    type="button"
                    disabled={importingAll}
                    onClick={() => void handleImportAll()}
                    className="inline-flex items-center gap-1.5 rounded-lg border border-emerald-500/35 bg-emerald-500/15 px-3 py-1.5 text-xs font-semibold text-emerald-200 transition hover:bg-emerald-500/25 disabled:opacity-50"
                  >
                    <Download className="h-3.5 w-3.5" />
                    <span>
                      {importingAll
                        ? "Importing…"
                        : `Import All New (${unimportedDiscovered.length})`}
                    </span>
                  </button>
                )}
                <button
                  type="button"
                  disabled={scanning}
                  onClick={() => void scanMachine()}
                  className="inline-flex items-center gap-1.5 rounded-lg border border-white/[0.1] bg-[#141720] px-3 py-1.5 text-xs font-medium text-slate-200 transition hover:bg-[#1b1f2b] disabled:opacity-50"
                >
                  <RefreshCw className={`h-3.5 w-3.5 ${scanning ? "animate-spin" : ""}`} />
                  <span>Rescan Machine</span>
                </button>
              </div>
            </div>

            {scanning && discovered.length === 0 ? (
              <div className="w-full rounded-xl border border-dashed border-white/[0.08] bg-[#11131a] px-5 py-8 text-center text-xs text-slate-400">
                Scanning local hook configurations…
              </div>
            ) : filteredDiscovered.length === 0 ? (
              <div className="w-full rounded-xl border border-dashed border-white/[0.08] bg-[#11131a] px-5 py-8 text-center text-xs text-slate-400">
                {discovered.length === 0
                  ? "No existing hooks found in local Claude, Antigravity, Gemini, Codex, or workspace configs."
                  : `No detected hooks match "${query}".`}
              </div>
            ) : (
              <div className="w-full divide-y divide-[#2D313A]/70 rounded-lg border border-[#2D313A] bg-[#141518]">
                {filteredDiscovered.map((item) => {
                  const alreadyImported = installedKeys.has(hookDedupKey(item));
                  const badge = SOURCE_BADGES[item.source] ?? SOURCE_BADGES.custom;
                  const isBusy = busyId === item.id;
                  return (
                    <div
                      key={item.id}
                      className="flex items-center justify-between gap-4 px-3.5 py-2.5 transition hover:bg-[#202329]"
                    >
                      <div className="min-w-0 flex-1">
                        <div className="flex flex-wrap items-center gap-2">
                          <span className="truncate text-[13px] font-medium text-[#ECEEF2]">
                            {item.name}
                          </span>
                          <span className="rounded border border-indigo-400/30 bg-indigo-500/15 px-1.5 py-0.5 font-mono text-[10px] font-medium text-indigo-200">
                            {item.event}
                          </span>
                          {item.matcher && (
                            <span className="rounded bg-[#262A32] px-1.5 py-0.5 font-mono text-[10px] text-[#9AA2B1]">
                              {item.matcher}
                            </span>
                          )}
                          <span
                            className={`inline-flex items-center rounded border px-1.5 py-0.5 text-[10px] font-medium ${badge.cls}`}
                          >
                            {badge.label}
                          </span>
                        </div>
                        <p
                          className="mt-0.5 truncate font-mono text-[11.5px] text-[#9AA2B1]"
                          title={item.command}
                        >
                          {item.command}
                        </p>
                        {item.source_path && (
                          <p
                            className="truncate font-mono text-[10.5px] text-[#687080]"
                            title={item.source_path}
                          >
                            {item.source_path}
                          </p>
                        )}
                      </div>

                      <div className="flex shrink-0 items-center gap-1.5">
                        {alreadyImported ? (
                          <span className="inline-flex items-center gap-1 rounded-md border border-emerald-500/30 bg-emerald-500/10 px-2.5 py-1 text-[11.5px] font-medium text-emerald-300">
                            <Check className="h-3 w-3" />
                            Imported
                          </span>
                        ) : (
                          <button
                            type="button"
                            disabled={isBusy || importingAll}
                            onClick={() => void handleImportOne(item)}
                            className="inline-flex items-center gap-1 rounded-md border border-indigo-400/40 bg-indigo-500/15 px-2.5 py-1 text-[11.5px] font-semibold text-indigo-200 transition hover:bg-indigo-500/25 disabled:opacity-45"
                          >
                            <Download className="h-3 w-3" />
                            <span>{isBusy ? "Importing…" : "Import"}</span>
                          </button>
                        )}
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </section>
        )}
      </div>
    </div>
  );
}
