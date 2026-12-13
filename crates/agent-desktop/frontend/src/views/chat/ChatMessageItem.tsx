import { GitBranch, History } from "lucide-react";
import { MarkdownBlock } from "../../components/MarkdownBlock";
import type { ThreadItem } from "../../lib/types";
import { RecoveryBadge, ToolExecutionCard } from "./ToolExecutionCard";

export function resolveFrameId(item: ThreadItem): number | null {
  const fid = item.frame_id;
  if (typeof fid === "number" && Number.isSafeInteger(fid) && fid >= 0) {
    return fid;
  }
  return null;
}

export function estimateThreadItemHeight(item: ThreadItem): number {
  if (item.kind === "user_message") {
    return Math.min(260, 68 + Math.ceil(item.text.length / 100) * 20);
  }
  if (item.kind === "assistant_text") {
    return Math.min(480, 96 + Math.ceil(item.text.length / 95) * 22);
  }
  if (item.kind === "tool_call") {
    return item.status === "interrupted_by_restart" ? 92 : 52;
  }
  return 34;
}

interface ChatMessageItemProps {
  item: ThreadItem;
  onFork: () => void;
  onRewind: () => void;
}

export function ChatMessageItem({ item, onFork, onRewind }: ChatMessageItemProps) {
  const frameId = resolveFrameId(item);

  if (item.kind === "user_message") {
    return (
      <div className="group flex items-start justify-end gap-1.5">
        <div className="mt-2 flex items-center gap-0.5">
          <button
            type="button"
            onClick={onFork}
            title="Fork thread from this message"
            className="rounded-md p-1.5 text-[#9AA2B1] opacity-0 transition hover:bg-[#262A32] hover:text-indigo-300 focus:opacity-100 group-hover:opacity-100"
          >
            <GitBranch className="h-3.5 w-3.5" />
          </button>
          <button
            type="button"
            onClick={onRewind}
            disabled={frameId === null}
            title={
              frameId === null
                ? "No persisted frame yet — rewind unavailable"
                : "Rewind workspace and transcript to this message"
            }
            className="rounded-md p-1.5 text-[#9AA2B1] opacity-0 transition hover:bg-[#262A32] hover:text-amber-300 focus:opacity-100 group-hover:opacity-100 disabled:cursor-not-allowed disabled:opacity-30"
          >
            <History className="h-3.5 w-3.5" />
          </button>
        </div>
        <div className="max-w-[82%] rounded-2xl border border-indigo-500/30 bg-[#262A32] px-4 py-2.5 text-sm text-[#ECEEF2]">
          {item.text}
        </div>
      </div>
    );
  }

  if (item.kind === "assistant_text") {
    const isInterrupted =
      item.status === "interrupted" || item.status === "interrupted_by_restart";
    return (
      <div
        className={`group studio-card relative px-4 py-3.5 ${
          isInterrupted ? "border-amber-500/35" : ""
        }`}
      >
        <div className="mb-1.5 flex items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <span className="font-mono text-[10px] uppercase tracking-wider text-[#9AA2B1]">
              Assistant
            </span>
            <RecoveryBadge status={item.status} />
          </div>
          <div className="flex items-center gap-1">
            <button
              type="button"
              onClick={onFork}
              title="Fork thread from this message"
              className="inline-flex items-center gap-1 rounded-md px-2 py-1 text-[11px] text-[#9AA2B1] opacity-0 transition hover:bg-[#262A32] hover:text-indigo-300 focus:opacity-100 group-hover:opacity-100"
            >
              <GitBranch className="h-3 w-3" />
              <span>Fork</span>
            </button>
            <button
              type="button"
              onClick={onRewind}
              disabled={frameId === null}
              title={
                frameId === null
                  ? "No persisted frame yet — rewind unavailable"
                  : "Rewind workspace and transcript to this message"
              }
              className="inline-flex items-center gap-1 rounded-md px-2 py-1 text-[11px] text-[#9AA2B1] opacity-0 transition hover:bg-[#262A32] hover:text-amber-300 focus:opacity-100 group-hover:opacity-100 disabled:cursor-not-allowed disabled:opacity-30"
            >
              <History className="h-3 w-3" />
              <span>Rewind</span>
            </button>
          </div>
        </div>
        <MarkdownBlock text={item.text} />
      </div>
    );
  }

  if (item.kind === "tool_call") {
    return (
      <ToolExecutionCard
        item={item}
        onFork={onFork}
        onRewind={onRewind}
        canRewind={frameId !== null}
      />
    );
  }

  return (
    <div className="group flex items-center justify-center gap-2 px-2 text-center font-mono text-[11px] text-[#9AA2B1]">
      <RecoveryBadge status={item.status} />
      <span>{item.text}</span>
      <button
        type="button"
        onClick={onFork}
        title="Fork thread from this frame"
        className="rounded p-1 text-[#9AA2B1] opacity-0 transition hover:bg-[#262A32] hover:text-indigo-300 focus:opacity-100 group-hover:opacity-100"
      >
        <GitBranch className="h-3 w-3" />
      </button>
      <button
        type="button"
        onClick={onRewind}
        disabled={frameId === null}
        title={
          frameId === null
            ? "No persisted frame yet — rewind unavailable"
            : "Rewind workspace and transcript to this frame"
        }
        className="rounded p-1 text-[#9AA2B1] opacity-0 transition hover:bg-[#262A32] hover:text-amber-300 focus:opacity-100 group-hover:opacity-100 disabled:cursor-not-allowed disabled:opacity-30"
      >
        <History className="h-3 w-3" />
      </button>
    </div>
  );
}
