import { useState } from "react";
import { ChevronDown, ChevronRight, Folder, Terminal } from "lucide-react";
import { ComposerCard, type ComposerMode } from "../components/ComposerCard";
import { MarkdownBlock } from "../components/MarkdownBlock";
import { folderBasename } from "../components/NewThreadModal";
import type { SessionView, ThreadItem, ThreadView } from "../lib/types";

interface ChatViewProps {
  thread: ThreadView | null;
  activeSession: SessionView | null;
  workspaceLabel: string | null;
  availableModels: string[];
  selectedModel: string;
  pendingModel: string | null;
  onModelChange: (model: string) => void;
  onOpenProjectPicker: () => void;
  onSendMessage: (prompt: string, mode: ComposerMode) => Promise<void>;
  onCancelTurn: (threadId: string, turnId: string) => Promise<void>;
}

const STARTER_PROMPTS = [
  "Audit this repository and summarize the architecture",
  "Find and fix failing tests in this workspace",
  "Plan a safe refactor for the main entry module",
  "Review recent git changes for bugs and edge cases",
];

function ToolExecutionCard({
  item,
}: {
  item: Extract<ThreadItem, { kind: "tool_call" }>;
}) {
  const [open, setOpen] = useState(false);
  const out = item.output;
  const statusColor = !item.completed
    ? "border-[#2D313A] bg-[#262A32] text-[#ECEEF2]"
    : item.is_error
      ? "border-rose-500/35 bg-rose-500/15 text-rose-300"
      : "border-emerald-500/35 bg-emerald-500/15 text-emerald-300";

  return (
    <div className="overflow-hidden rounded-xl border border-[#2D313A] bg-[#191B1F]">
      <button
        type="button"
        onClick={() => setOpen((v) => !v)}
        className="flex w-full items-center justify-between gap-3 px-3.5 py-2.5 text-left transition hover:bg-[#262A32]"
      >
        <div className="flex min-w-0 items-center gap-2">
          {open ? (
            <ChevronDown className="h-3.5 w-3.5 text-[#9AA2B1]" />
          ) : (
            <ChevronRight className="h-3.5 w-3.5 text-[#9AA2B1]" />
          )}
          <Terminal className="h-3.5 w-3.5 text-[#9AA2B1]" />
          <span className="truncate font-mono text-[13px] font-medium text-[#ECEEF2]">
            {item.tool_name}
          </span>
        </div>

        <div className="flex shrink-0 items-center gap-2 font-mono text-[12px]">
          {out ? (
            <>
              <span className={`rounded-full border px-2 py-0.5 ${statusColor}`}>
                exit {out.exit_code ?? "n/a"}
              </span>
              <span className="text-[#9AA2B1]">{out.duration_ms}ms</span>
              {out.truncated && (
                <span className="rounded bg-amber-500/15 px-1.5 py-0.5 text-amber-300">
                  truncated
                </span>
              )}
            </>
          ) : (
            <span className="flex items-center gap-1.5 text-[#9AA2B1]">
              <span className="spinner-ring h-3 w-3" /> running
            </span>
          )}
        </div>
      </button>

      {open && (
        <div className="space-y-2 border-t border-[#2D313A] bg-[#141518] p-3 font-mono text-[12px]">
          <div>
            <div className="mb-1 text-[11px] uppercase tracking-wider text-[#687080]">
              Arguments
            </div>
            <pre className="max-h-40 overflow-auto rounded border border-[#2D313A] bg-[#191B1F] p-2 text-[#ECEEF2]">
              {JSON.stringify(item.arguments, null, 2)}
            </pre>
          </div>
          {out?.stdout && (
            <div>
              <div className="mb-1 flex justify-between text-[11px] uppercase tracking-wider text-[#687080]">
                <span>stdout</span>
                <span>
                  {out.total_lines} lines · {out.total_bytes} B
                </span>
              </div>
              <pre className="max-h-60 overflow-auto rounded border border-[#2D313A] bg-[#191B1F] p-2 text-[#ECEEF2]">
                {out.stdout}
              </pre>
            </div>
          )}
          {out?.stderr && (
            <div>
              <div className="mb-1 text-[11px] uppercase tracking-wider text-rose-400">
                stderr
              </div>
              <pre className="max-h-48 overflow-auto rounded border border-rose-500/25 bg-rose-950/20 p-2 text-rose-200">
                {out.stderr}
              </pre>
            </div>
          )}
        </div>
      )}
    </div>
  );
}

export function ChatView({
  thread,
  activeSession,
  workspaceLabel,
  availableModels,
  selectedModel,
  pendingModel,
  onModelChange,
  onOpenProjectPicker,
  onSendMessage,
  onCancelTurn,
}: ChatViewProps) {
  const [draft, setDraft] = useState("");
  const [mode, setMode] = useState<ComposerMode>("chat");
  const [busy, setBusy] = useState(false);

  const items = thread?.items ?? [];
  const isEmpty = items.length === 0;
  const isStreaming = Boolean(thread?.active_turn_id);
  const contextTokens = activeSession?.session.budget.tokens_used ?? 0;
  const maxTokens = activeSession?.session.budget.max_total_tokens ?? 0;

  const submitPrompt = async (textOverride?: string) => {
    const text = (textOverride ?? draft).trim();
    if (!text) return;
    setBusy(true);
    try {
      await onSendMessage(text, mode);
      setDraft("");
    } finally {
      setBusy(false);
    }
  };

  const handleAttachContext = (fileName: string) => {
    setDraft((prev) => (prev ? `${prev}\n@${fileName} ` : `@${fileName} `));
  };

  if (isEmpty) {
    return (
      <div className="flex h-full w-full flex-col items-center justify-center overflow-y-auto px-6 py-10">
        <div className="flex w-full max-w-[780px] flex-col items-center">
          <button
            type="button"
            onClick={onOpenProjectPicker}
            className="mb-4 inline-flex items-center gap-1.5 rounded-full border border-[#2D313A] bg-[#202329] px-3 py-1 text-[13px] text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
          >
            <Folder className="h-3.5 w-3.5 text-[#9AA2B1]" />
            <span>{workspaceLabel ? folderBasename(workspaceLabel) : "Select workspace"}</span>
          </button>

          <h1 className="mb-6 text-center text-[28px] font-semibold tracking-tight text-[#ECEEF2]">
            What are we building?
          </h1>

          <ComposerCard
            value={draft}
            onChange={setDraft}
            mode={mode}
            onModeChange={setMode}
            model={selectedModel}
            availableModels={availableModels}
            pendingModel={pendingModel}
            onModelChange={onModelChange}
            isStreaming={isStreaming}
            busy={busy}
            contextTokens={contextTokens}
            maxTokens={maxTokens}
            onSubmit={() => void submitPrompt()}
            onStop={
              thread?.active_turn_id
                ? () => void onCancelTurn(thread.summary.thread_id, thread.active_turn_id!)
                : undefined
            }
            onAttachContext={handleAttachContext}
          />

          <div className="mt-4 flex w-full flex-wrap items-center justify-center gap-2">
            {STARTER_PROMPTS.map((starter) => (
              <button
                key={starter}
                type="button"
                onClick={() => void submitPrompt(starter)}
                className="rounded-full border border-[#2D313A] bg-[#191B1F] px-3.5 py-1.5 text-[13px] text-[#9AA2B1] transition hover:border-[#4B5565] hover:bg-[#202329] hover:text-[#ECEEF2]"
              >
                {starter}
              </button>
            ))}
          </div>
        </div>
      </div>
    );
  }

  return (
    <div className="flex h-full w-full flex-col">
      <div className="flex-1 overflow-y-auto px-6 py-6">
        <div className="mx-auto max-w-[780px] space-y-4">
          {items.map((item) => {
            if (item.kind === "user_message") {
              return (
                <div key={item.item_id} className="flex justify-end">
                  <div className="max-w-[85%] rounded-2xl border border-[#2D313A] bg-[#262A32] px-4 py-2.5 text-[14px] text-[#ECEEF2]">
                    {item.text}
                  </div>
                </div>
              );
            }
            if (item.kind === "assistant_text") {
              return (
                <div key={item.item_id} className="studio-card px-4 py-3.5">
                  <MarkdownBlock text={item.text} />
                </div>
              );
            }
            if (item.kind === "tool_call") {
              return <ToolExecutionCard key={item.item_id} item={item} />;
            }
            return (
              <div
                key={item.item_id}
                className="px-2 text-center font-mono text-[12px] text-[#687080]"
              >
                {item.text}
              </div>
            );
          })}
        </div>
      </div>

      <div className="border-t border-[#2D313A] bg-[#141518] px-6 py-4">
        <ComposerCard
          value={draft}
          onChange={setDraft}
          mode={mode}
          onModeChange={setMode}
          model={selectedModel}
          availableModels={availableModels}
          pendingModel={pendingModel}
          onModelChange={onModelChange}
          isStreaming={isStreaming}
          busy={busy}
          contextTokens={contextTokens}
          maxTokens={maxTokens}
          onSubmit={() => void submitPrompt()}
          onStop={
            thread?.active_turn_id
              ? () => void onCancelTurn(thread.summary.thread_id, thread.active_turn_id!)
              : undefined
          }
          onAttachContext={handleAttachContext}
        />
      </div>
    </div>
  );
}
