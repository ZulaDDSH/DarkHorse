import { FolderOpen, X } from "lucide-react";

interface OpenFolderModalProps {
  folderPathInput: string;
  onFolderPathInputChange: (value: string) => void;
  onClose: () => void;
  onOpenProject: (path: string) => void;
}

export function OpenFolderModal({
  folderPathInput,
  onFolderPathInputChange,
  onClose,
  onOpenProject,
}: OpenFolderModalProps) {
  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-sm"
      onClick={onClose}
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
            onClick={onClose}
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
            onChange={(e) => onFolderPathInputChange(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && folderPathInput.trim()) {
                onClose();
                onOpenProject(folderPathInput);
              }
            }}
            placeholder="e.g. E:\\Projects\\MyApp"
            className="w-full rounded-lg border border-white/[0.08] bg-[#0b0c10] px-3 py-2 font-mono text-white outline-none focus:border-indigo-500"
          />
        </div>
        <div className="flex justify-end gap-2 border-t border-white/[0.07] bg-[#101218] px-4 py-3">
          <button
            type="button"
            onClick={onClose}
            className="rounded-lg border border-white/[0.1] px-3 py-1.5 text-xs text-slate-300 hover:bg-[#1b1f2b]"
          >
            Cancel
          </button>
          <button
            type="button"
            disabled={!folderPathInput.trim()}
            onClick={() => {
              onClose();
              onOpenProject(folderPathInput);
            }}
            className="rounded-lg bg-indigo-500 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-indigo-400 disabled:opacity-40"
          >
            Open Project
          </button>
        </div>
      </div>
    </div>
  );
}
