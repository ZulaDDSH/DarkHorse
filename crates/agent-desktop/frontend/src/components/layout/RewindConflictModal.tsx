import { RotateCcw, X } from "lucide-react";
import type { RewindConflictState } from "../../hooks/useStudioActions";

interface RewindConflictModalProps {
  conflict: RewindConflictState;
  onClose: () => void;
  onForceRewind: (threadId: string, frameId: number, force: boolean) => void;
}

export function RewindConflictModal({ conflict, onClose, onForceRewind }: RewindConflictModalProps) {
  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-sm"
      onClick={onClose}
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
            onClick={onClose}
            className="rounded p-1 text-slate-400 hover:bg-white/[0.08] hover:text-white"
          >
            <X className="h-4 w-4" />
          </button>
        </div>
        <div className="space-y-3 p-4 text-xs">
          <p className="text-slate-300">{conflict.message}</p>
          {conflict.conflictingFiles.length > 0 && (
            <div className="max-h-40 overflow-y-auto rounded-lg border border-white/[0.08] bg-[#0b0c10] p-2.5 font-mono text-[11px] text-amber-200">
              {conflict.conflictingFiles.map((file) => (
                <div key={file} className="truncate">
                  {file}
                </div>
              ))}
            </div>
          )}
          <p className="text-slate-400">
            Retrying with <span className="font-mono text-amber-200">force: true</span> will
            overwrite these local workspace changes to restore frame #{conflict.frameId}.
          </p>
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
            onClick={() => onForceRewind(conflict.threadId, conflict.frameId, true)}
            className="rounded-lg bg-amber-500 px-3.5 py-1.5 text-xs font-semibold text-slate-950 hover:bg-amber-400"
          >
            Force Rewind (Overwrite)
          </button>
        </div>
      </div>
    </div>
  );
}
