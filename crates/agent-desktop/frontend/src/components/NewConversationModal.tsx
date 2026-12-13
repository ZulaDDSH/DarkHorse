import { useEffect, useState } from "react";
import { Check, Folder, FolderOpen, Globe, Plus, X } from "lucide-react";
import { isTauriRuntime, pickFolder } from "../lib/tauri";
import { deduplicateProjects } from "./NewThreadModal";
import type { ProjectView } from "../lib/types";

export type NewConversationSelection =
  | { mode: "project"; projectId: string; title: string }
  | { mode: "folder"; folderPath: string; title: string }
  | { mode: "standalone"; title: string };

interface NewConversationModalProps {
  open: boolean;
  projects: ProjectView[];
  defaultProjectId: string | null;
  defaultWorkspace?: string | null;
  onClose: () => void;
  onSubmit: (selection: NewConversationSelection) => Promise<void>;
}

function basename(path: string): string {
  const cleaned = path.replace(/[\\/]+$/, "");
  const parts = cleaned.split(/[\\/]/);
  return parts[parts.length - 1] || "Project";
}

export function NewConversationModal({
  open,
  projects,
  defaultProjectId,
  defaultWorkspace,
  onClose,
  onSubmit,
}: NewConversationModalProps) {
  const [mode, setMode] = useState<"project" | "folder" | "standalone">(
    defaultProjectId ? "project" : "standalone",
  );
  const [selectedProjectId, setSelectedProjectId] = useState<string>(
    defaultProjectId ?? projects[0]?.project.id ?? "",
  );
  const [folderPath, setFolderPath] = useState("");
  const [title, setTitle] = useState("");
  const [browsing, setBrowsing] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [browseError, setBrowseError] = useState<string | null>(null);
  const [submitError, setSubmitError] = useState<string | null>(null);
  const uniqueProjects = deduplicateProjects(projects);

  useEffect(() => {
    if (!open) return;
    setBrowseError(null);
    setSubmitError(null);
    setTitle("");
    const deduped = deduplicateProjects(projects);
    if (defaultProjectId && projects.some((p) => p.project.id === defaultProjectId)) {
      setMode("project");
      setSelectedProjectId(defaultProjectId);
    } else if (defaultProjectId && deduped.some((p) => p.project.id === defaultProjectId)) {
      setMode("project");
      setSelectedProjectId(defaultProjectId);
    } else if (deduped.length > 0) {
      setMode("project");
      setSelectedProjectId(deduped[0].project.id);
    } else {
      setMode("standalone");
      setSelectedProjectId("");
    }
    setFolderPath("");
  }, [open, defaultProjectId, projects]);

  if (!open) return null;

  const canSubmit =
    !submitting &&
    (mode === "standalone" ||
      (mode === "project" && Boolean(selectedProjectId)) ||
      (mode === "folder" && folderPath.trim().length > 0));

  const handleBrowse = async () => {
    setBrowseError(null);
    if (!isTauriRuntime()) {
      setMode("folder");
      setBrowseError("Native folder dialog is available in the desktop app; type or paste a path below.");
      return;
    }
    setBrowsing(true);
    try {
      const picked = await pickFolder();
      if (picked) {
        setMode("folder");
        setFolderPath(picked);
        if (!title.trim()) {
          setTitle(`${basename(picked)} Chat`);
        }
      }
    } catch (err) {
      setBrowseError(err instanceof Error ? err.message : String(err));
    } finally {
      setBrowsing(false);
    }
  };

  const resolvedTitle = (): string => {
    const trimmed = title.trim();
    if (trimmed) return trimmed;
    if (mode === "project") {
      const proj =
        projects.find((p) => p.project.id === selectedProjectId) ??
        uniqueProjects.find((p) => p.project.id === selectedProjectId);
      return proj ? `${proj.project.name} Chat` : "New Conversation";
    }
    if (mode === "folder" && folderPath.trim()) {
      return `${basename(folderPath.trim())} Chat`;
    }
    return "New Conversation";
  };

  const handleConfirm = async () => {
    if (!canSubmit) return;
    setSubmitting(true);
    setSubmitError(null);
    try {
      const finalTitle = resolvedTitle();
      if (mode === "project") {
        await onSubmit({ mode: "project", projectId: selectedProjectId, title: finalTitle });
      } else if (mode === "folder") {
        await onSubmit({ mode: "folder", folderPath: folderPath.trim(), title: finalTitle });
      } else {
        await onSubmit({ mode: "standalone", title: finalTitle });
      }
      onClose();
    } catch (err) {
      setSubmitError(err instanceof Error ? err.message : String(err));
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-sm"
      onClick={onClose}
      role="dialog"
      aria-modal="true"
      aria-label="New Conversation"
    >
      <div
        className="w-full max-w-lg overflow-hidden rounded-xl border border-white/10 bg-[#141720] shadow-2xl"
        onClick={(e) => e.stopPropagation()}
        onKeyDown={(e) => {
          if (e.key === "Escape") onClose();
          if (e.key === "Enter" && canSubmit) {
            e.preventDefault();
            void handleConfirm();
          }
        }}
      >
        {/* Header */}
        <div className="flex items-center justify-between border-b border-white/[0.07] px-4 py-3">
          <div className="flex items-center gap-2 text-sm font-semibold text-white">
            <Plus className="h-4 w-4 text-indigo-400" />
            <span>New Conversation</span>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="rounded p-1 text-slate-400 transition hover:bg-white/[0.08] hover:text-white"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        {/* Body */}
        <div className="space-y-4 p-4 text-xs">
          {/* Existing Projects */}
          {projects.length > 0 && (
            <div>
              <div className="mb-1.5 text-[11px] font-medium text-slate-400">
                Existing Projects
              </div>
              <div className="max-h-40 space-y-1 overflow-y-auto pr-1">
                {projects.map((pv) => {
                  const active = mode === "project" && selectedProjectId === pv.project.id;
                  return (
                    <button
                      key={pv.project.id}
                      type="button"
                      onClick={() => {
                        setMode("project");
                        setSelectedProjectId(pv.project.id);
                      }}
                      className={`flex w-full items-center justify-between gap-2 rounded-lg border px-3 py-2 text-left transition ${
                        active
                          ? "border-indigo-500/50 bg-indigo-500/15 text-white"
                          : "border-white/[0.07] bg-[#101218] text-slate-300 hover:bg-[#1b1f2b]"
                      }`}
                    >
                      <div className="flex min-w-0 items-center gap-2.5">
                        <Folder className="h-4 w-4 shrink-0 text-indigo-400" />
                        <div className="min-w-0">
                          <div className="truncate font-medium">{pv.project.name}</div>
                          <div className="truncate font-mono text-[10.5px] text-slate-500">
                            {pv.project.workspace_root}
                          </div>
                        </div>
                      </div>
                      {active && <Check className="h-4 w-4 shrink-0 text-indigo-300" />}
                    </button>
                  );
                })}
              </div>
            </div>
          )}

          {/* Custom Folder / Browse */}
          <div>
            <div className="mb-1.5 text-[11px] font-medium text-slate-400">
              Open Folder Location
            </div>
            <div className="flex gap-2">
              <input
                type="text"
                value={folderPath}
                onFocus={() => setMode("folder")}
                onChange={(e) => {
                  setMode("folder");
                  setFolderPath(e.target.value);
                }}
                placeholder="Paste or browse a folder path (e.g. E:\Projects\MyApp)..."
                className={`flex-1 rounded-lg border bg-[#0b0c10] px-3 py-2 font-mono text-xs text-white outline-none transition ${
                  mode === "folder"
                    ? "border-indigo-500"
                    : "border-white/[0.08] focus:border-indigo-500"
                }`}
              />
              <button
                type="button"
                disabled={browsing}
                onClick={() => void handleBrowse()}
                className="inline-flex shrink-0 items-center gap-1.5 rounded-lg border border-white/10 bg-[#1b1f2b] px-3 py-2 text-xs font-medium text-slate-100 transition hover:bg-[#222738] disabled:opacity-50"
              >
                <FolderOpen className="h-3.5 w-3.5 text-sky-400" />
                {browsing ? "Picking..." : "Browse Folder..."}
              </button>
            </div>
            {browseError && <p className="mt-1.5 text-[11px] text-amber-300">{browseError}</p>}
          </div>

          {/* Standalone Option */}
          <div>
            <button
              type="button"
              onClick={() => setMode("standalone")}
              className={`flex w-full items-center justify-between gap-2 rounded-lg border px-3 py-2 text-left transition ${
                mode === "standalone"
                  ? "border-indigo-500/50 bg-indigo-500/15 text-white"
                  : "border-white/[0.07] bg-[#101218] text-slate-300 hover:bg-[#1b1f2b]"
              }`}
            >
              <div className="flex min-w-0 items-center gap-2.5">
                <Globe className="h-4 w-4 shrink-0 text-slate-400" />
                <div className="min-w-0">
                  <div className="font-medium">Standalone (Default Workspace)</div>
                  <div className="truncate font-mono text-[10.5px] text-slate-500">
                    {defaultWorkspace || "Default harness workspace"}
                  </div>
                </div>
              </div>
              {mode === "standalone" && <Check className="h-4 w-4 shrink-0 text-indigo-300" />}
            </button>
          </div>

          {/* Optional Conversation Title */}
          <div>
            <label className="mb-1.5 block text-[11px] font-medium text-slate-400">
              Conversation Title <span className="text-slate-500">(optional)</span>
            </label>
            <input
              type="text"
              value={title}
              onChange={(e) => setTitle(e.target.value)}
              placeholder={resolvedTitle()}
              className="w-full rounded-lg border border-white/[0.08] bg-[#0b0c10] px-3 py-2 text-xs text-white outline-none focus:border-indigo-500"
            />
          </div>
          {submitError && (
            <div className="rounded-lg border border-rose-500/35 bg-rose-500/15 px-3 py-2 text-xs text-rose-200">
              {submitError}
            </div>
          )}
        </div>

        {/* Footer */}
        <div className="flex items-center justify-end gap-2 border-t border-white/[0.07] bg-[#101218] px-4 py-3">
          <button
            type="button"
            onClick={onClose}
            className="rounded-lg border border-white/10 px-3 py-1.5 text-xs text-slate-300 transition hover:bg-[#1b1f2b]"
          >
            Cancel
          </button>
          <button
            type="button"
            disabled={!canSubmit}
            onClick={() => void handleConfirm()}
            className="rounded-lg bg-indigo-500 px-3.5 py-1.5 text-xs font-semibold text-white transition hover:bg-indigo-400 disabled:opacity-40"
          >
            {submitting ? "Starting..." : "Start Conversation"}
          </button>
        </div>
      </div>
    </div>
  );
}
