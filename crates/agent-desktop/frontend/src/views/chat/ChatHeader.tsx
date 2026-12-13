import { Folder, GitBranch, Plus, Square } from "lucide-react";
import type { ThreadView } from "../../lib/types";
import { ModelPicker } from "./ModelPicker";

interface ChatHeaderProps {
  activeThread: ThreadView | null;
  threads: ThreadView[];
  workspacePath?: string | null;
  activeModel: string;
  pendingModel: string | null;
  availableModels: string[];
  allowMidTurnModelSwitch: boolean;
  isStreaming: boolean;
  onModelChange: (model: string) => void;
  onOpenProjectPicker: () => void;
  onCreateThread: () => void;
  onSelectThread: (threadId: string) => void;
  onCancelTurn: (threadId: string, turnId: string) => void;
}

export function ChatHeader({
  activeThread,
  threads,
  workspacePath,
  activeModel,
  pendingModel,
  availableModels,
  allowMidTurnModelSwitch,
  isStreaming,
  onModelChange,
  onOpenProjectPicker,
  onCreateThread,
  onSelectThread,
  onCancelTurn,
}: ChatHeaderProps) {
  return (
    <div className="flex w-full flex-wrap items-center justify-between gap-3 border-b border-[#2D313A] bg-[#141518] px-6 py-3">
      <div className="flex min-w-0 items-center gap-3">
        <h2 className="truncate text-sm font-semibold text-[#ECEEF2]">
          {activeThread
            ? activeThread.summary.title || activeThread.summary.thread_id
            : "No Thread Selected"}
        </h2>
        {activeThread && (
          <span className="rounded-full border border-[#2D313A] bg-[#191B1F] px-2.5 py-0.5 text-[11px] text-[#9AA2B1]">
            {activeThread.status_label}
          </span>
        )}
        <button
          type="button"
          onClick={onOpenProjectPicker}
          title="Pick or change thread workspace folder"
          className="inline-flex max-w-[280px] items-center gap-1.5 rounded-full border border-[#2D313A] bg-[#191B1F] px-2.5 py-0.5 font-mono text-[11px] text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
        >
          <Folder className="h-3 w-3 shrink-0" />
          <span className="truncate">{workspacePath || "Default workspace"}</span>
        </button>
        {activeThread?.summary.parent_thread_id && (
          <button
            type="button"
            onClick={() => onSelectThread(activeThread.summary.parent_thread_id!)}
            title={`Branched from ${activeThread.summary.parent_thread_id}`}
            className="inline-flex items-center gap-1 rounded-full border border-indigo-500/30 bg-indigo-500/10 px-2 py-0.5 text-[11px] text-indigo-300 transition hover:bg-indigo-500/20"
          >
            <GitBranch className="h-3 w-3" />
            <span>Fork</span>
          </button>
        )}
        {threads.length > 1 && (
          <select
            value={activeThread?.summary.thread_id ?? ""}
            onChange={(e) => onSelectThread(e.target.value)}
            className="rounded-md border border-[#2D313A] bg-[#191B1F] px-2 py-1 text-xs text-[#9AA2B1] outline-none"
          >
            {threads.map((t) => (
              <option key={t.summary.thread_id} value={t.summary.thread_id}>
                {t.summary.title || t.summary.thread_id}
              </option>
            ))}
          </select>
        )}
      </div>

      <div className="flex flex-wrap items-center gap-2">
        {activeThread && (
          <ModelPicker
            activeModel={activeModel}
            pendingModel={pendingModel}
            availableModels={availableModels}
            allowMidTurnModelSwitch={allowMidTurnModelSwitch}
            isStreaming={isStreaming}
            onModelChange={onModelChange}
          />
        )}

        {activeThread?.active_turn_id && (
          <button
            type="button"
            onClick={() =>
              onCancelTurn(activeThread.summary.thread_id, activeThread.active_turn_id!)
            }
            className="inline-flex items-center gap-1.5 rounded-lg border border-rose-500/35 bg-rose-500/15 px-2.5 py-1.5 text-xs font-medium text-rose-300 transition hover:bg-rose-500/25"
          >
            <Square className="h-3 w-3" /> Cancel Turn
          </button>
        )}
        <button
          type="button"
          onClick={() => onCreateThread()}
          className="inline-flex items-center gap-1.5 rounded-lg border border-[#2D313A] bg-[#191B1F] px-2.5 py-1.5 text-xs font-medium text-[#ECEEF2] transition hover:bg-[#262A32]"
        >
          <Plus className="h-3.5 w-3.5" />
          <span>New Thread</span>
        </button>
      </div>
    </div>
  );
}
