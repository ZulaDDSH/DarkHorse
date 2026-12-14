import { Brain } from "lucide-react";
import { getReasoningSpecForModel } from "../lib/modelReasoning";

interface ReasoningLevelPickerProps {
  model: string;
  value: string | null;
  onChange: (level: string) => void;
  disabled?: boolean;
}

export function ReasoningLevelPicker({
  model,
  value,
  onChange,
  disabled = false,
}: ReasoningLevelPickerProps) {
  const spec = getReasoningSpecForModel(model);
  if (!spec) return null;

  const activeLevel =
    value && spec.levels.some((l) => l.id === value) ? value : spec.defaultLevel;
  const activeOption = spec.levels.find((l) => l.id === activeLevel) ?? spec.levels[0];

  return (
    <label
      title={`${spec.systemLabel}: ${activeOption?.description ?? ""}`}
      className={`inline-flex h-7 items-center gap-1 rounded-lg border px-2 text-[11.5px] font-medium transition ${
        activeLevel === "ultracode" || activeLevel === "max" || activeLevel === "xhigh"
          ? "border-amber-500/45 bg-amber-500/15 text-amber-200"
          : activeLevel === "fast"
            ? "border-emerald-500/40 bg-emerald-500/15 text-emerald-200"
            : "border-[#2D313A] bg-[#191B1F] text-[#D0D5DF] hover:border-[#3E4554]"
      } ${disabled ? "opacity-50" : ""}`}
    >
      <Brain className="h-3 w-3 shrink-0 opacity-80" />
      <select
        aria-label={`${spec.systemLabel} for ${model}`}
        disabled={disabled}
        value={activeLevel}
        onChange={(e) => onChange(e.target.value)}
        className="cursor-pointer bg-transparent pr-1 text-[11.5px] font-medium outline-none"
      >
        {spec.levels.map((opt) => (
          <option key={opt.id} value={opt.id} className="bg-[#191B1F] text-[#ECEEF2]">
            {opt.label}
          </option>
        ))}
      </select>
    </label>
  );
}
