import { Folder } from "lucide-react";
import { ComposerCard, type ComposerMode } from "../../components/ComposerCard";
import { STARTER_PROMPTS } from "./ChatTypes";

interface ChatEmptyStateProps {
  workspacePath?: string | null;
  draftText: string;
  draftKey: string;
  mode: ComposerMode;
  onModeChange: (mode: ComposerMode) => void;
  activeModel: string;
  availableModels: string[];
  pendingModel: string | null;
  onModelChange: (model: string) => void;
  isStreaming: boolean;
  busy: boolean;
  contextTokens: number;
  maxContextTokens: number;
  onDraftChange: (threadKey: string, text: string) => void;
  onSend: () => void;
  onStop?: () => void;
  onStarter: (starter: string) => void;
  onOpenProjectPicker: () => void;
  heading: string;
  showReadyBanner: boolean;
}

export function ChatEmptyState(props: ChatEmptyStateProps) {
  const {
    workspacePath,
    draftText,
    draftKey,
    mode,
    onModeChange,
    activeModel,
    availableModels,
    pendingModel,
    onModelChange,
    isStreaming,
    busy,
    contextTokens,
    maxContextTokens,
    onDraftChange,
    onSend,
    onStop,
    onStarter,
    onOpenProjectPicker,
    heading,
    showReadyBanner,
  } = props;

  return (
    <div className="flex min-h-0 w-full flex-1 flex-col items-center justify-center overflow-y-auto px-6 py-10">
      <div className="flex w-full max-w-[780px] flex-col items-center">
        <button
          type="button"
          onClick={onOpenProjectPicker}
          className="mb-4 inline-flex items-center gap-1.5 rounded-full border border-[#2D313A] bg-[#202329] px-3 py-1 text-[13px] text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
        >
          <Folder className="h-3.5 w-3.5" />
          <span>{workspacePath ? workspacePath : "Select workspace"}</span>
        </button>
        <h1 className="mb-6 text-center text-[28px] font-semibold tracking-tight text-[#ECEEF2]">
          {heading}
        </h1>
        {showReadyBanner && (
          <div className="mb-6 w-full rounded-xl border border-dashed border-[#2D313A] p-8 text-center text-xs text-[#9AA2B1]">
            Thread is ready. Enter a prompt below to send{" "}
            <span className="font-mono">turn/start</span> or{" "}
            <span className="font-mono">control/plan</span>.
          </div>
        )}
        <ComposerCard
          value={draftText}
          onChange={(value) => onDraftChange(draftKey, value)}
          mode={mode}
          onModeChange={onModeChange}
          model={activeModel}
          availableModels={availableModels}
          pendingModel={pendingModel}
          onModelChange={onModelChange}
          isStreaming={isStreaming}
          busy={busy}
          contextTokens={contextTokens}
          maxTokens={maxContextTokens}
          onSubmit={onSend}
          onStop={onStop}
          onAttachContext={(fileName) =>
            onDraftChange(
              draftKey,
              draftText ? `${draftText}\n@${fileName} ` : `@${fileName} `,
            )
          }
        />
        <div className="mt-4 flex w-full flex-wrap items-center justify-center gap-2">
          {STARTER_PROMPTS.map((starter) => (
            <button
              key={starter}
              type="button"
              onClick={() => onStarter(starter)}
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
