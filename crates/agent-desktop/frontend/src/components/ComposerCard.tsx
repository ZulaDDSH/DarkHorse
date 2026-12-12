import { useRef } from "react";
import { ArrowUp, Cpu, Paperclip, Square } from "lucide-react";

export type ComposerMode = "chat" | "plan" | "auto";

interface ComposerCardProps {
  value: string;
  onChange: (value: string) => void;
  mode: ComposerMode;
  onModeChange: (mode: ComposerMode) => void;
  model: string;
  availableModels: string[];
  pendingModel: string | null;
  onModelChange: (model: string) => void;
  isStreaming: boolean;
  busy: boolean;
  contextTokens?: number;
  maxTokens?: number;
  onSubmit: () => void;
  onStop?: () => void;
  onAttachContext: (fileName: string) => void;
}

const DEFAULT_MODELS = [
  "claude-sonnet-4-5",
  "claude-opus-4-1",
  "gpt-5.2",
  "o3",
  "deepseek-reasoner",
];

export function ComposerCard({
  value,
  onChange,
  mode,
  onModeChange,
  model,
  availableModels,
  pendingModel,
  onModelChange,
  isStreaming,
  busy,
  contextTokens = 0,
  maxTokens = 0,
  onSubmit,
  onStop,
  onAttachContext,
}: ComposerCardProps) {
  const fileInputRef = useRef<HTMLInputElement | null>(null);

  const modelList = Array.from(
    new Set([model, ...availableModels, ...DEFAULT_MODELS].filter(Boolean)),
  );
  const hasPendingSwitch = Boolean(pendingModel && pendingModel !== model);
  const canSend = !busy && value.trim().length > 0;

  return (
    <div className="mx-auto w-full max-w-[780px] rounded-[16px] border border-[#2D313A] bg-[#202329] p-4 transition-colors focus-within:border-[#4B5565]">
      <textarea
        rows={3}
        value={value}
        onChange={(e) => onChange(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter" && !e.shiftKey) {
            e.preventDefault();
            if (canSend) onSubmit();
          }
        }}
        placeholder="Ask DarkHorse to inspect, edit, or build..."
        className="w-full resize-none bg-transparent text-[15px] leading-[1.45] text-[#ECEEF2] outline-none placeholder:text-[#687080]"
      />

      <input
        ref={fileInputRef}
        type="file"
        className="hidden"
        onChange={(e) => {
          const file = e.target.files?.[0];
          if (file) {
            onAttachContext(file.name);
            e.target.value = "";
          }
        }}
      />

      <div className="mt-3 flex flex-wrap items-center justify-between gap-2 border-t border-[#2D313A] pt-3">
        <div className="flex flex-wrap items-center gap-2">
          <div
            title={
              hasPendingSwitch
                ? `Current turn finishes on ${model}. Switches to ${pendingModel} on your next turn.`
                : "Select model (can be changed mid-turn)"
            }
            className="inline-flex items-center gap-1.5 rounded-lg border border-[#2D313A] bg-[#191B1F] px-2 py-1 text-[13px] text-[#ECEEF2]"
          >
            <Cpu className="h-3.5 w-3.5 shrink-0 text-[#9AA2B1]" />
            <select
              aria-label="Model"
              value={pendingModel || model}
              onChange={(e) => onModelChange(e.target.value)}
              className="bg-transparent pr-1 text-[13px] text-[#ECEEF2] outline-none"
            >
              {modelList.map((m) => (
                <option key={m} value={m} className="bg-[#191B1F] text-[#ECEEF2]">
                  {m}
                </option>
              ))}
            </select>
            {hasPendingSwitch && (
              <span className="rounded bg-[#262A32] px-1.5 py-0.5 text-[11px] font-medium text-amber-300">
                Next turn
              </span>
            )}
          </div>

          <div
            role="group"
            aria-label="Execution mode"
            className="inline-flex items-center rounded-lg border border-[#2D313A] bg-[#191B1F] p-0.5 text-[13px]"
          >
            {(
              [
                ["chat", "Chat"],
                ["plan", "Plan"],
                ["auto", "Auto"],
              ] as [ComposerMode, string][]
            ).map(([id, label]) => (
              <button
                key={id}
                type="button"
                onClick={() => onModeChange(id)}
                className={`rounded-md px-2.5 py-0.5 text-[13px] font-medium transition ${
                  mode === id
                    ? "bg-[#262A32] text-[#ECEEF2]"
                    : "text-[#9AA2B1] hover:text-[#ECEEF2]"
                }`}
              >
                {label}
              </button>
            ))}
          </div>

          <button
            type="button"
            onClick={() => fileInputRef.current?.click()}
            title="Attach file or context"
            className="inline-flex items-center justify-center rounded-lg border border-[#2D313A] bg-[#191B1F] p-1.5 text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
          >
            <Paperclip className="h-4 w-4" />
          </button>
        </div>

        <div className="flex items-center gap-2">
          {contextTokens > 0 && (
            <span className="rounded-md border border-[#2D313A] bg-[#191B1F] px-2 py-1 font-mono text-[12px] text-[#9AA2B1]">
              {contextTokens.toLocaleString()}
              {maxTokens > 0 ? ` / ${Math.round(maxTokens / 1000)}k` : ""} tok
            </span>
          )}

          {isStreaming && onStop ? (
            <button
              type="button"
              onClick={onStop}
              title="Stop current turn"
              className="inline-flex h-8 items-center gap-1.5 rounded-lg border border-rose-500/40 bg-rose-500/15 px-3 text-[13px] font-medium text-rose-200 transition hover:bg-rose-500/25"
            >
              <Square className="h-3.5 w-3.5" />
              <span>Stop</span>
            </button>
          ) : (
            <button
              type="button"
              disabled={!canSend}
              onClick={onSubmit}
              title="Send"
              className="inline-flex h-8 w-8 items-center justify-center rounded-lg bg-[#ECEEF2] text-[#141518] transition hover:bg-white disabled:opacity-35"
            >
              <ArrowUp className="h-4 w-4" />
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
