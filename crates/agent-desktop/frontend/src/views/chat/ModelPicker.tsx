import { Cpu } from "lucide-react";
import { MODEL_OPTIONS } from "../../lib/settingsRegistry";
import {
  hasPendingModelSwitch,
  pendingModelTooltip,
  resolveModelChoices,
} from "../../lib/pendingModel";

interface ModelPickerProps {
  activeModel: string;
  pendingModel: string | null;
  availableModels: string[];
  allowMidTurnModelSwitch: boolean;
  isStreaming: boolean;
  onModelChange: (model: string) => void;
}

export function ModelPicker({
  activeModel,
  pendingModel,
  availableModels,
  allowMidTurnModelSwitch,
  isStreaming,
  onModelChange,
}: ModelPickerProps) {
  const modelChoices = resolveModelChoices(
    MODEL_OPTIONS,
    availableModels,
    activeModel,
    pendingModel,
  );
  const modelLabel = (modelId: string) =>
    modelChoices.find((m) => m.value === modelId)?.label ?? modelId;
  const hasPending = hasPendingModelSwitch(activeModel, pendingModel);
  const pendingTooltip = pendingModelTooltip(activeModel, pendingModel, modelLabel);

  return (
    <div
      title={pendingTooltip}
      className={`inline-flex items-center gap-1.5 rounded-lg border px-2 py-1 text-xs transition ${
        hasPending
          ? "border-amber-500/45 bg-amber-500/10"
          : "border-[#2D313A] bg-[#191B1F]"
      }`}
    >
      <Cpu className="h-3.5 w-3.5 shrink-0 text-indigo-300" />
      <select
        aria-label="Thread model"
        disabled={!allowMidTurnModelSwitch && isStreaming}
        value={pendingModel || activeModel}
        onChange={(e) => onModelChange(e.target.value)}
        className="bg-transparent pr-1 text-xs font-medium text-[#ECEEF2] outline-none disabled:opacity-50"
      >
        {modelChoices.map((m) => (
          <option key={m.value} value={m.value} className="bg-[#191B1F] text-[#ECEEF2]">
            {m.label}
          </option>
        ))}
      </select>
      {hasPending && (
        <span
          title={pendingTooltip}
          className="inline-flex shrink-0 items-center gap-1 rounded-full border border-amber-400/40 bg-amber-500/20 px-2 py-0.5 text-[10px] font-semibold text-amber-200"
        >
          <span className="h-1.5 w-1.5 rounded-full bg-amber-400" />
          Next turn
        </span>
      )}
    </div>
  );
}
