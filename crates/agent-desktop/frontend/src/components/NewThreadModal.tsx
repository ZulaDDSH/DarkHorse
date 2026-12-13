import { useEffect, useState } from "react";
import { Check, Folder, FolderOpen, Globe, Plus, X } from "lucide-react";
import { isTauriRuntime, pickFolder } from "../lib/tauri";
import type { ProjectView } from "../lib/types";

export type NewThreadSelection =
  | { mode: "project"; projectId: string; title: string }
  | { mode: "folder"; folderPath: string; title: string }
  | { mode: "standalone"; title: string };

interface NewThreadModalProps {
  open: boolean;
  intent: "thread" | "project";
  projects: ProjectView[];
  defaultProjectId: string | null;
  defaultWorkspace?: string | null;
  onClose: () => void;
  onSubmit: (selection: NewThreadSelection) => Promise<void>;
}

export function folderBasename(path: string): string {
  const cleaned = path.replace(/[\\/]+$/, "");
  const parts = cleaned.split(/[\\/]/);
  return parts[parts.length - 1] || "Workspace";
}

export function normalizeProjectPath(path: string): string {
  return path.trim().replace(/[\\/]+$/, "").replace(/\\/g, "/").toLowerCase();
}

export function deduplicateProjects(projects: ProjectView[]): ProjectView[] {
  const seen = new Set<string>();
  const unique: ProjectView[] = [];
  for (const pv of projects) {
    const key = normalizeProjectPath(pv.project.workspace_root || pv.project.id);
    if (!seen.has(key)) {
      seen.add(key);
      unique.push(pv);
    }
  }
  return unique;
}

export function NewThreadModal({
  open,
  intent,
  projects,
  defaultProjectId,
  defaultWorkspace,
  onClose,
  onSubmit,
}: NewThreadModalProps) {
  const uniqueProjects = deduplicateProjects(projects);
  const [mode, setMode] = useState<"project" | "folder" | "standalone">(
    intent === "project" ? "folder" : defaultProjectId ? "project" : "standalone",
  );
  const [selectedProjectId, setSelectedProjectId] = useState<string>(
    defaultProjectId ?? uniqueProjects[0]?.project.id ?? "",
  );
  const [folderPath, setFolderPath] = useState("");
  const [title, setTitle] = useState("");
  const [browsing, setBrowsing] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [browseError, setBrowseError] = useState<string | null>(null);
  const [submitError, setSubmitError] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    setBrowseError(null);
    setSubmitError(null);
    setTitle("");
    setFolderPath("");
    if (intent === "project") {
      setMode("folder");
      return;
    }
    if (defaultProjectId && projects.some((p) => p.project.id === defaultProjectId)) {
      setMode("project");
      setSelectedProjectId(defaultProjectId);
    } else if (defaultProjectId && uniqueProjects.some((p) => p.project.id === defaultProjectId)) {
      setMode("project");
      setSelectedProjectId(defaultProjectId);
    } else if (uniqueProjects.length > 0) {
      setMode("project");
      setSelectedProjectId(uniqueProjects[0].project.id);
    } else {
      setMode("standalone");
      setSelectedProjectId("");
    }
  }, [open, intent, defaultProjectId, projects]);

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
      setBrowseError("Native folder picker requires the desktop app; paste a path below.");
      return;
    }
    setBrowsing(true);
    try {
      const picked = await pickFolder();
      if (picked) {
        setMode("folder");
        setFolderPath(picked);
      }
    } catch (err) {
      setBrowseError(err instanceof Error ? err.message : String(err));
    } finally {
      setBrowsing(false);
    }
  };

  const handleConfirm = async () => {
    if (!canSubmit) return;
    setSubmitting(true);
    setSubmitError(null);
    try {
      const finalTitle = title.trim() || "Untitled";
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
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4"
      onClick={onClose}
      role="dialog"
      aria-modal="true"
      aria-label={intent === "project" ? "Open or Create Project" : "New Thread"}
    >
      <div
        className="w-full max-w-lg overflow-hidden rounded-xl border border-[#2D313A] bg-[#202329]"
        onClick={(e) => e.stopPropagation()}
        onKeyDown={(e) => {
          if (e.key === "Escape") onClose();
          if (e.key === "Enter" && canSubmit) {
            e.preventDefault();
            void handleConfirm();
          }
        }}
      >
        <div className="flex items-center justify-between border-b border-[#2D313A] px-4 py-3">
          <div className="flex items-center gap-2 text-sm font-semibold text-[#ECEEF2]">
            {intent === "project" ? (
              <FolderOpen className="h-4 w-4 text-[#9AA2B1]" />
            ) : (
              <Plus className="h-4 w-4 text-[#9AA2B1]" />
            )}
            <span>{intent === "project" ? "Open / Create Project" : "New Thread"}</span>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="rounded p-1 text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="space-y-4 p-4 text-[13px]">
          {submitError && (
            <p role="alert" className="rounded-lg border border-rose-500/40 bg-rose-500/10 px-3 py-2 text-[12px] text-rose-200">
              {submitError}
            </p>
          )}
          {intent === "thread" && uniqueProjects.length > 0 && (
            <div>
              <div className="mb-1.5 text-[12px] font-medium text-[#9AA2B1]">Projects</div>
              <div className="max-h-40 space-y-1 overflow-y-auto pr-1">
                {uniqueProjects.map((pv) => {
                  const active = mode === "project" && selectedProjectId === pv.project.id;
                  const displayName = folderBasename(pv.project.workspace_root || pv.project.name);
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
                          ? "border-[#4B5565] bg-[#262A32] text-[#ECEEF2]"
                          : "border-[#2D313A] bg-[#191B1F] text-[#9AA2B1] hover:bg-[#262A32] hover:text-[#ECEEF2]"
                      }`}
                    >
                      <div className="flex min-w-0 items-center gap-2.5">
                        <Folder className="h-4 w-4 shrink-0 text-[#9AA2B1]" />
                        <div className="min-w-0">
                          <div className="truncate font-medium text-[#ECEEF2]">{displayName}</div>
                          <div className="truncate font-mono text-[11px] text-[#687080]">
                            {pv.project.workspace_root}
                          </div>
                        </div>
                      </div>
                      {active && <Check className="h-4 w-4 shrink-0 text-[#ECEEF2]" />}
                    </button>
                  );
                })}
              </div>
            </div>
          )}

          <div>
            <div className="mb-1.5 text-[12px] font-medium text-[#9AA2B1]">Folder Location</div>
            <div className="flex gap-2">
              <input
                autoFocus={intent === "project" || intent === "thread"}
                type="text"
                value={folderPath}
                onFocus={() => setMode("folder")}
                onChange={(e) => {
                  setMode("folder");
                  setFolderPath(e.target.value);
                }}
                placeholder="Paste or browse a folder path (e.g. E:\Projects\App)..."
                className={`flex-1 rounded-lg border bg-[#141518] px-3 py-2 font-mono text-[13px] text-[#ECEEF2] outline-none placeholder:text-[#687080] ${
                  mode === "folder" ? "border-[#687080]" : "border-[#2D313A]"
                }`}
              />
              <button
                type="button"
                disabled={browsing}
                onClick={() => void handleBrowse()}
                className="inline-flex shrink-0 items-center gap-1.5 rounded-lg border border-[#2D313A] bg-[#262A32] px-3 py-2 text-[13px] font-medium text-[#ECEEF2] transition hover:border-[#4B5565] disabled:opacity-50"
              >
                <FolderOpen className="h-3.5 w-3.5 text-[#9AA2B1]" />
                {browsing ? "Picking..." : "Browse Folder..."}
              </button>
            </div>
            {browseError && <p className="mt-1.5 text-[12px] text-amber-300">{browseError}</p>}
          </div>

          {intent === "thread" && (
            <button
              type="button"
              onClick={() => setMode("standalone")}
              className={`flex w-full items-center justify-between gap-2 rounded-lg border px-3 py-2 text-left transition ${
                mode === "standalone"
                  ? "border-[#4B5565] bg-[#262A32] text-[#ECEEF2]"
                  : "border-[#2D313A] bg-[#191B1F] text-[#9AA2B1] hover:bg-[#262A32] hover:text-[#ECEEF2]"
              }`}
            >
              <div className="flex min-w-0 items-center gap-2.5">
                <Globe className="h-4 w-4 shrink-0 text-[#9AA2B1]" />
                <div className="min-w-0">
                  <div className="font-medium text-[#ECEEF2]">Standalone</div>
                  <div className="truncate font-mono text-[11px] text-[#687080]">
                    {defaultWorkspace || "Default workspace"}
                  </div>
                </div>
              </div>
              {mode === "standalone" && <Check className="h-4 w-4 shrink-0 text-[#ECEEF2]" />}
            </button>
          )}

          {intent === "thread" && (
            <div>
              <label className="mb-1.5 block text-[12px] font-medium text-[#9AA2B1]">
                Thread Title <span className="text-[#687080]">(optional)</span>
              </label>
              <input
                type="text"
                value={title}
                onChange={(e) => setTitle(e.target.value)}
                placeholder="Untitled"
                className="w-full rounded-lg border border-[#2D313A] bg-[#141518] px-3 py-2 text-[13px] text-[#ECEEF2] outline-none placeholder:text-[#687080] focus:border-[#687080]"
              />
            </div>
          )}
        </div>

        <div className="flex items-center justify-end gap-2 border-t border-[#2D313A] bg-[#191B1F] px-4 py-3">
          <button
            type="button"
            onClick={onClose}
            className="rounded-lg border border-[#2D313A] px-3 py-1.5 text-[13px] text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
          >
            Cancel
          </button>
          <button
            type="button"
            disabled={!canSubmit}
            onClick={() => void handleConfirm()}
            className="rounded-lg bg-[#ECEEF2] px-3.5 py-1.5 text-[13px] font-semibold text-[#141518] transition hover:bg-white disabled:opacity-40"
          >
            {submitting
              ? "Opening..."
              : intent === "project"
                ? "Open Project"
                : "Create Thread"}
          </button>
        </div>
      </div>
    </div>
  );
}
