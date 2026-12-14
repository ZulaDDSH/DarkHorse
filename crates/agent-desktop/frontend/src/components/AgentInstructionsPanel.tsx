import { useCallback, useEffect, useMemo, useState } from "react";
import {
  Check,
  Edit3,
  Eye,
  FileCode2,
  FilePlus2,
  Folder,
  Globe,
  Loader2,
  MessageSquare,
  RefreshCw,
  RotateCcw,
  Save,
  Sparkles,
  Trash2,
} from "lucide-react";
import { MarkdownBlock } from "./MarkdownBlock";
import {
  agentInstructionsDelete,
  agentInstructionsList,
  agentInstructionsSave,
  type AgentInstructionFile,
} from "../lib/tauri";

type ScopeFilter = "all" | "project" | "global";

interface AgentInstructionsPanelProps {
  workspace?: string | null;
  onNotify?: (message: string, isError?: boolean) => void;
  onAskInChat?: (prompt: string) => Promise<void> | void;
  onAskSparky?: (prompt: string) => Promise<void> | void;
}

const STARTER_TEMPLATES: Record<string, string> = {
  project: `# Project Agent Instructions\n\n## Coding Standards\n- Keep changes minimal and focused.\n- Run tests and linters before finishing.\n\n## Architecture Notes\n- Document key folders and entry points here.\n`,
  global: `# Global Agent Instructions\n\n## Communication\n- Keep replies concise and in plain English.\n\n## Workflow\n- Verify changes before reporting done.\n`,
};

const QUICK_ASK_CHIPS = [
  {
    label: "Explain these rules",
    prompt: "Summarize these agent instructions in plain English and highlight the most important rules.",
  },
  {
    label: "Find conflicts or bloat",
    prompt: "Audit these agent instructions for contradictions, outdated rules, or unnecessary bloat.",
  },
  {
    label: "Suggest improvements",
    prompt: "Suggest concrete, minimal improvements to make these agent instructions clearer and more effective.",
  },
] as const;

function buildInstructionAskPrompt(file: AgentInstructionFile, draft: string, question: string): string {
  const trimmed = draft.trim();
  const excerpt = trimmed.length > 16_000 ? `${trimmed.slice(0, 16_000)}\n\n...[truncated]` : trimmed;
  return [
    `I am looking at the ${file.scope} instruction file \`${file.label}\` (\`${file.path}\`).`,
    "",
    question.trim(),
    "",
    "Current file contents:",
    "```markdown",
    excerpt || "(file is currently empty)",
    "```",
  ].join("\n");
}

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  return `${(bytes / 1024).toFixed(1)} KB`;
}

export function AgentInstructionsPanel({
  workspace,
  onNotify,
  onAskInChat,
  onAskSparky,
}: AgentInstructionsPanelProps) {
  const [files, setFiles] = useState<AgentInstructionFile[]>([]);
  const [loading, setLoading] = useState(false);
  const [scopeFilter, setScopeFilter] = useState<ScopeFilter>("all");
  const [showMissing, setShowMissing] = useState(true);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [draft, setDraft] = useState("");
  const [mode, setMode] = useState<"edit" | "preview">("edit");
  const [saving, setSaving] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [askInput, setAskInput] = useState("");
  const [asking, setAsking] = useState<"chat" | "sparky" | null>(null);

  const loadFiles = useCallback(async () => {
    setLoading(true);
    try {
      const list = await agentInstructionsList(workspace);
      setFiles(list);
      setSelectedId((prev) => {
        if (prev && list.some((f) => f.id === prev)) return prev;
        const firstExisting = list.find((f) => f.exists);
        return firstExisting?.id ?? list[0]?.id ?? null;
      });
    } catch (err) {
      onNotify?.(err instanceof Error ? err.message : String(err), true);
    } finally {
      setLoading(false);
    }
  }, [workspace, onNotify]);

  useEffect(() => {
    void loadFiles();
  }, [loadFiles]);

  const selectedFile = useMemo(
    () => files.find((f) => f.id === selectedId) ?? null,
    [files, selectedId],
  );

  useEffect(() => {
    setDraft(selectedFile?.content ?? "");
    setConfirmDelete(false);
  }, [selectedFile?.id, selectedFile?.content]);

  const visibleFiles = useMemo(() => {
    return files.filter((f) => {
      if (scopeFilter !== "all" && f.scope !== scopeFilter) return false;
      if (!showMissing && !f.exists) return false;
      return true;
    });
  }, [files, scopeFilter, showMissing]);

  const projectFiles = useMemo(
    () => visibleFiles.filter((f) => f.scope === "project"),
    [visibleFiles],
  );
  const globalFiles = useMemo(
    () => visibleFiles.filter((f) => f.scope === "global"),
    [visibleFiles],
  );

  const isDirty = selectedFile ? draft !== selectedFile.content : false;

  const handleSave = useCallback(async () => {
    if (!selectedFile || saving || selectedFile.read_only) return;
    setSaving(true);
    try {
      const updated = await agentInstructionsSave(selectedFile.id, draft, workspace);
      setFiles((prev) => prev.map((f) => (f.id === updated.id ? updated : f)));
      onNotify?.(`Saved ${updated.label}`);
    } catch (err) {
      onNotify?.(err instanceof Error ? err.message : String(err), true);
    } finally {
      setSaving(false);
    }
  }, [selectedFile, saving, draft, workspace, onNotify]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "s" && selectedFile && isDirty) {
        e.preventDefault();
        void handleSave();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [selectedFile, isDirty, handleSave]);

  const handleDelete = async () => {
    if (!selectedFile || deleting) return;
    setDeleting(true);
    try {
      const msg = await agentInstructionsDelete(selectedFile.id, workspace);
      setConfirmDelete(false);
      onNotify?.(msg);
      await loadFiles();
    } catch (err) {
      onNotify?.(err instanceof Error ? err.message : String(err), true);
    } finally {
      setDeleting(false);
    }
  };

  const handleCreateStarter = () => {
    if (!selectedFile) return;
    const starter =
      selectedFile.scope === "global" ? STARTER_TEMPLATES.global : STARTER_TEMPLATES.project;
    setDraft(starter);
    setMode("edit");
  };

  const handleAsk = async (target: "chat" | "sparky", questionOverride?: string) => {
    if (!selectedFile || asking) return;
    const question = (questionOverride ?? askInput).trim();
    if (!question) return;
    const fullPrompt = buildInstructionAskPrompt(selectedFile, draft, question);
    setAsking(target);
    try {
      if (target === "chat" && onAskInChat) {
        await onAskInChat(fullPrompt);
      } else if (target === "sparky" && onAskSparky) {
        await onAskSparky(fullPrompt);
      }
      if (!questionOverride) setAskInput("");
    } finally {
      setAsking(null);
    }
  };

  const renderGroup = (title: string, icon: React.ReactNode, items: AgentInstructionFile[]) => {
    if (items.length === 0) return null;
    return (
      <div className="space-y-1">
        <div className="flex items-center gap-1.5 px-2 py-1 text-[11px] font-semibold uppercase tracking-wider text-[#687080]">
          {icon}
          <span>{title}</span>
          <span className="ml-auto font-mono text-[10px]">
            {items.filter((i) => i.exists).length}/{items.length}
          </span>
        </div>
        {items.map((item) => {
          const active = item.id === selectedFile?.id;
          return (
            <button
              key={item.id}
              type="button"
              onClick={() => setSelectedId(item.id)}
              className={`flex w-full items-center justify-between gap-2 rounded-lg border px-2.5 py-2 text-left transition ${
                active
                  ? "border-indigo-400/50 bg-indigo-500/15 text-[#ECEEF2]"
                  : "border-transparent bg-transparent text-[#9AA2B1] hover:bg-[#202329] hover:text-[#ECEEF2]"
              }`}
            >
              <div className="min-w-0 flex-1">
                <div className="flex items-center gap-1.5">
                  <FileCode2
                    className={`h-3.5 w-3.5 shrink-0 ${
                      item.exists ? "text-emerald-400" : "text-[#687080]"
                    }`}
                  />
                  <span className="truncate font-mono text-[12px] font-medium">{item.label}</span>
                </div>
                <div className="mt-0.5 flex items-center gap-1.5 text-[10.5px] text-[#687080]">
                  <span>{item.tool}</span>
                  {item.exists ? (
                    <span>
                      · {item.line_count} lines · {formatBytes(item.size_bytes)}
                    </span>
                  ) : (
                    <span>· not created</span>
                  )}
                </div>
              </div>
              {item.exists && (
                <span className="h-2 w-2 shrink-0 rounded-full bg-emerald-400" title="File exists" />
              )}
            </button>
          );
        })}
      </div>
    );
  };

  return (
    <div className="flex h-full min-h-[560px] w-full flex-col gap-4">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div>
          <h2 className="text-[15px] font-semibold text-[#ECEEF2]">
            Agent Instructions (.md Files)
          </h2>
          <p className="mt-0.5 text-[12.5px] text-[#9AA2B1]">
            View, edit, and ask your AI or Sparky about Project and Global instruction files
            (AGENTS.md, CLAUDE.md, GEMINI.md, CODEX.md, Cursor, and Copilot).
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <div className="inline-flex rounded-lg border border-[#2D313A] bg-[#191B1F] p-0.5">
            {(["all", "project", "global"] as ScopeFilter[]).map((s) => (
              <button
                key={s}
                type="button"
                onClick={() => setScopeFilter(s)}
                className={`rounded-md px-2.5 py-1 text-[11.5px] font-medium capitalize transition ${
                  scopeFilter === s
                    ? "bg-[#262A32] text-[#ECEEF2]"
                    : "text-[#9AA2B1] hover:text-[#ECEEF2]"
                }`}
              >
                {s}
              </button>
            ))}
          </div>
          <label className="inline-flex cursor-pointer items-center gap-1.5 rounded-lg border border-[#2D313A] bg-[#191B1F] px-2.5 py-1.5 text-[11.5px] text-[#9AA2B1]">
            <input
              type="checkbox"
              checked={showMissing}
              onChange={(e) => setShowMissing(e.target.checked)}
              className="h-3.5 w-3.5 accent-indigo-500"
            />
            <span>Show templates</span>
          </label>
          <button
            type="button"
            disabled={loading}
            onClick={() => void loadFiles()}
            className="inline-flex items-center gap-1.5 rounded-lg border border-[#2D313A] bg-[#191B1F] px-3 py-1.5 text-[12px] font-medium text-[#ECEEF2] transition hover:bg-[#262A32] disabled:opacity-50"
          >
            <RefreshCw className={`h-3.5 w-3.5 ${loading ? "animate-spin" : ""}`} />
            <span>Refresh</span>
          </button>
        </div>
      </div>

      <div className="grid min-h-0 w-full flex-1 grid-cols-1 gap-4 lg:grid-cols-[270px_1fr]">
        <div className="flex max-h-[640px] flex-col gap-3 overflow-y-auto rounded-xl border border-[#2D313A] bg-[#191B1F] p-2.5">
          {renderGroup("Project Files", <Folder className="h-3.5 w-3.5" />, projectFiles)}
          {renderGroup("Global Files", <Globe className="h-3.5 w-3.5" />, globalFiles)}
          {visibleFiles.length === 0 && (
            <div className="p-4 text-center text-[12px] text-[#687080]">
              No instruction files match this filter.
            </div>
          )}
        </div>

        <div className="flex min-h-[540px] flex-col overflow-hidden rounded-xl border border-[#2D313A] bg-[#191B1F]">
          {selectedFile ? (
            <>
              <div className="flex flex-wrap items-center justify-between gap-2 border-b border-[#2D313A] bg-[#141518] px-4 py-3">
                <div className="min-w-0 flex-1">
                  <div className="flex flex-wrap items-center gap-2">
                    <span className="font-mono text-[13px] font-semibold text-[#ECEEF2]">
                      {selectedFile.label}
                    </span>
                    <span className="rounded bg-[#262A32] px-1.5 py-0.5 text-[10.5px] font-medium capitalize text-[#9AA2B1]">
                      {selectedFile.scope} · {selectedFile.tool}
                    </span>
                    {!selectedFile.exists && (
                      <span className="rounded bg-amber-500/15 px-1.5 py-0.5 text-[10.5px] font-medium text-amber-300">
                        Not created yet
                      </span>
                    )}
                    {isDirty && (
                      <span className="rounded bg-indigo-500/20 px-1.5 py-0.5 text-[10.5px] font-medium text-indigo-200">
                        Unsaved changes
                      </span>
                    )}
                  </div>
                  <div className="mt-0.5 truncate font-mono text-[11px] text-[#687080]">
                    {selectedFile.path}
                  </div>
                </div>

                <div className="flex flex-wrap items-center gap-1.5">
                  <div className="inline-flex rounded-lg border border-[#2D313A] bg-[#191B1F] p-0.5">
                    <button
                      type="button"
                      onClick={() => setMode("edit")}
                      className={`inline-flex items-center gap-1 rounded-md px-2 py-1 text-[11.5px] font-medium transition ${
                        mode === "edit"
                          ? "bg-[#262A32] text-[#ECEEF2]"
                          : "text-[#9AA2B1] hover:text-[#ECEEF2]"
                      }`}
                    >
                      <Edit3 className="h-3 w-3" />
                      Edit
                    </button>
                    <button
                      type="button"
                      onClick={() => setMode("preview")}
                      className={`inline-flex items-center gap-1 rounded-md px-2 py-1 text-[11.5px] font-medium transition ${
                        mode === "preview"
                          ? "bg-[#262A32] text-[#ECEEF2]"
                          : "text-[#9AA2B1] hover:text-[#ECEEF2]"
                      }`}
                    >
                      <Eye className="h-3 w-3" />
                      Preview
                    </button>
                  </div>

                  {!selectedFile.exists && draft.length === 0 && (
                    <button
                      type="button"
                      onClick={handleCreateStarter}
                      className="inline-flex items-center gap-1.5 rounded-lg border border-indigo-500/40 bg-indigo-500/15 px-2.5 py-1.5 text-[11.5px] font-medium text-indigo-200 transition hover:bg-indigo-500/25"
                    >
                      <FilePlus2 className="h-3.5 w-3.5" />
                      Starter Template
                    </button>
                  )}

                  {isDirty && (
                    <button
                      type="button"
                      onClick={() => setDraft(selectedFile.content)}
                      className="inline-flex items-center gap-1 rounded-lg border border-[#2D313A] bg-[#191B1F] px-2.5 py-1.5 text-[11.5px] text-[#9AA2B1] transition hover:text-[#ECEEF2]"
                    >
                      <RotateCcw className="h-3.5 w-3.5" />
                      Revert
                    </button>
                  )}

                  <button
                    type="button"
                    disabled={saving || selectedFile.read_only || (!isDirty && selectedFile.exists)}
                    onClick={() => void handleSave()}
                    className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-500 px-3 py-1.5 text-[12px] font-semibold text-white transition hover:bg-indigo-400 disabled:opacity-40"
                  >
                    {saving ? (
                      <Loader2 className="h-3.5 w-3.5 animate-spin" />
                    ) : isDirty || !selectedFile.exists ? (
                      <Save className="h-3.5 w-3.5" />
                    ) : (
                      <Check className="h-3.5 w-3.5" />
                    )}
                    <span>{selectedFile.exists ? "Save" : "Create & Save"}</span>
                  </button>

                  {selectedFile.exists &&
                    (confirmDelete ? (
                      <button
                        type="button"
                        disabled={deleting}
                        onClick={() => void handleDelete()}
                        className="inline-flex items-center gap-1 rounded-lg bg-rose-500 px-2.5 py-1.5 text-[11.5px] font-semibold text-white hover:bg-rose-400 disabled:opacity-50"
                      >
                        {deleting ? (
                          <Loader2 className="h-3.5 w-3.5 animate-spin" />
                        ) : (
                          <Trash2 className="h-3.5 w-3.5" />
                        )}
                        Confirm Delete
                      </button>
                    ) : (
                      <button
                        type="button"
                        onClick={() => setConfirmDelete(true)}
                        title={`Delete ${selectedFile.label}`}
                        className="rounded-lg border border-[#2D313A] bg-[#191B1F] p-1.5 text-[#9AA2B1] transition hover:border-rose-500/40 hover:text-rose-300"
                      >
                        <Trash2 className="h-3.5 w-3.5" />
                      </button>
                    ))}
                </div>
              </div>

              <div className="min-h-0 flex-1 overflow-hidden">
                {selectedFile.read_only && selectedFile.read_error && (
                  <div className="border-b border-amber-500/35 bg-amber-950/30 px-4 py-2 text-[12px] text-amber-200">
                    Read-only: {selectedFile.read_error}
                  </div>
                )}
                {mode === "edit" ? (
                  <textarea
                    value={draft}
                    readOnly={selectedFile.read_only}
                    onChange={(e) => {
                      if (!selectedFile.read_only) setDraft(e.target.value);
                    }}
                    spellCheck={false}
                    placeholder={`Write ${selectedFile.label} instructions here, or click "Starter Template"...`}
                    className="h-full min-h-[300px] w-full resize-none bg-[#101216] p-4 font-mono text-[12.5px] leading-relaxed text-[#ECEEF2] outline-none placeholder:text-[#687080]"
                  />
                ) : (
                  <div className="h-full min-h-[300px] overflow-y-auto bg-[#101216] p-5">
                    {draft.trim() ? (
                      <MarkdownBlock text={draft} />
                    ) : (
                      <p className="text-[12.5px] text-[#687080]">Nothing to preview yet.</p>
                    )}
                  </div>
                )}
              </div>

              <div className="space-y-2.5 border-t border-[#2D313A] bg-[#141518] p-3.5">
                <div className="flex flex-wrap items-center gap-1.5">
                  <span className="text-[11px] font-medium text-[#9AA2B1]">
                    Ask AI about this file:
                  </span>
                  {QUICK_ASK_CHIPS.map((chip) => (
                    <button
                      key={chip.label}
                      type="button"
                      disabled={asking !== null}
                      onClick={() => void handleAsk("chat", chip.prompt)}
                      className="rounded-full border border-[#2D313A] bg-[#191B1F] px-2.5 py-0.5 text-[11px] text-[#D0D5DF] transition hover:border-indigo-400/50 hover:bg-indigo-500/15 hover:text-white disabled:opacity-40"
                    >
                      {chip.label}
                    </button>
                  ))}
                </div>

                <div className="flex flex-wrap items-center gap-2">
                  <input
                    type="text"
                    value={askInput}
                    onChange={(e) => setAskInput(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter" && askInput.trim()) {
                        void handleAsk("chat");
                      }
                    }}
                    placeholder={`Ask a question or request an edit to ${selectedFile.label}...`}
                    className="min-w-[220px] flex-1 rounded-lg border border-[#2D313A] bg-[#0e1014] px-3 py-1.5 text-[12.5px] text-[#ECEEF2] outline-none placeholder:text-[#687080] focus:border-indigo-400"
                  />
                  {onAskInChat && (
                    <button
                      type="button"
                      disabled={asking !== null || !askInput.trim()}
                      onClick={() => void handleAsk("chat")}
                      className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-500 px-3 py-1.5 text-[12px] font-medium text-white transition hover:bg-indigo-400 disabled:opacity-40"
                    >
                      {asking === "chat" ? (
                        <Loader2 className="h-3.5 w-3.5 animate-spin" />
                      ) : (
                        <MessageSquare className="h-3.5 w-3.5" />
                      )}
                      <span>Ask in Chat</span>
                    </button>
                  )}
                  {onAskSparky && (
                    <button
                      type="button"
                      disabled={asking !== null || !askInput.trim()}
                      onClick={() => void handleAsk("sparky")}
                      className="inline-flex items-center gap-1.5 rounded-lg border border-sky-500/40 bg-sky-500/15 px-3 py-1.5 text-[12px] font-medium text-sky-200 transition hover:bg-sky-500/25 disabled:opacity-40"
                    >
                      {asking === "sparky" ? (
                        <Loader2 className="h-3.5 w-3.5 animate-spin" />
                      ) : (
                        <Sparkles className="h-3.5 w-3.5" />
                      )}
                      <span>Ask Sparky</span>
                    </button>
                  )}
                </div>
              </div>
            </>
          ) : (
            <div className="flex flex-1 items-center justify-center p-8 text-[13px] text-[#9AA2B1]">
              Select an instruction file on the left to view or edit it.
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
