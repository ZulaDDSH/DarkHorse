import { useEffect, useMemo, useState } from "react";
import {
  ArrowLeft,
  Check,
  ExternalLink,
  KeyRound,
  Loader2,
  Plus,
  Search,
  Settings2,
  Sparkles,
  X,
} from "lucide-react";
import {
  GOOGLE_AI_STUDIO_PRESET,
  SECONDARY_FREE_PRESETS,
  formatFriendlyModelName,
  type SparkyBrainSetupPath,
  type SparkyFreeProviderPreset,
} from "../lib/sparkyBrainSetup";

export interface SparkyConnectPresetInput {
  providerName: string;
  providerLabel: string;
  apiKey: string;
  baseUrl: string;
  targetModel: string;
}

export interface SparkyBrainSetupWizardProps {
  initialPath?: SparkyBrainSetupPath;
  currentModel: string;
  availableModels: string[];
  compact?: boolean;
  canDismiss?: boolean;
  onClose?: () => void;
  onOpenExternalUrl: (url: string) => Promise<void>;
  onConnectAndSwitch: (input: SparkyConnectPresetInput) => Promise<void>;
  onSwitchModel: (model: string, speakConfirmation?: boolean) => void;
  onOpenConnectors?: () => void;
  onSpeakGuidance?: (text: string) => void;
}

function classifyProvider(modelId: string): string {
  const lower = modelId.toLowerCase();
  if (lower.startsWith("opencode/")) return "OpenCode";
  if (lower.startsWith("freebuff/")) return "Freebuff";
  if (lower.includes("claude")) return "Claude";
  if (lower.startsWith("gpt") || lower.startsWith("o1") || lower.startsWith("o3") || lower.startsWith("o4") || lower.includes("codex")) {
    return "OpenAI";
  }
  if (lower.includes("gemini")) return "Gemini";
  if (lower.includes("deepseek")) return "DeepSeek";
  return "Other";
}

export function SparkyBrainSetupWizard({
  initialPath = "choose",
  currentModel,
  availableModels,
  canDismiss = false,
  onClose,
  onOpenExternalUrl,
  onConnectAndSwitch,
  onSwitchModel,
  onOpenConnectors,
}: SparkyBrainSetupWizardProps) {
  const resolvedInitial: SparkyBrainSetupPath =
    initialPath === "choose" && availableModels.length > 0 ? "own_model" : initialPath;
  const [path, setPath] = useState<SparkyBrainSetupPath>(resolvedInitial);
  const [activePreset, setActivePreset] = useState<SparkyFreeProviderPreset>(
    GOOGLE_AI_STUDIO_PRESET,
  );
  const [searchQuery, setSearchQuery] = useState("");
  const [providerFilter, setProviderFilter] = useState<string>("All");
  const [apiKeyDraft, setApiKeyDraft] = useState("");
  const [saving, setSaving] = useState(false);
  const [errorText, setErrorText] = useState<string | null>(null);

  useEffect(() => {
    const next = initialPath === "choose" && availableModels.length > 0 ? "own_model" : initialPath;
    setPath(next);
    if (initialPath === "google_ai_studio") {
      setActivePreset(GOOGLE_AI_STUDIO_PRESET);
    }
  }, [initialPath, availableModels.length]);

  const providers = useMemo(() => {
    const counts = new Map<string, number>();
    for (const m of availableModels) {
      const p = classifyProvider(m);
      counts.set(p, (counts.get(p) ?? 0) + 1);
    }
    return ["All", ...Array.from(counts.keys()).sort()];
  }, [availableModels]);

  const filteredModels = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    return availableModels.filter((m) => {
      if (providerFilter !== "All" && classifyProvider(m) !== providerFilter) return false;
      if (!q) return true;
      return (
        m.toLowerCase().includes(q) ||
        formatFriendlyModelName(m).toLowerCase().includes(q)
      );
    });
  }, [availableModels, providerFilter, searchQuery]);

  const handleOpenKeyPortal = async (preset: SparkyFreeProviderPreset) => {
    setErrorText(null);
    try {
      await onOpenExternalUrl(preset.keyUrl);
    } catch (err) {
      setErrorText(err instanceof Error ? err.message : "Could not open browser link.");
    }
  };

  const handleSubmitKey = async () => {
    const trimmed = apiKeyDraft.trim();
    if (!trimmed) {
      setErrorText("Paste your API key first.");
      return;
    }
    setSaving(true);
    setErrorText(null);
    try {
      await onConnectAndSwitch({
        providerName: activePreset.providerName,
        providerLabel: activePreset.label,
        apiKey: trimmed,
        baseUrl: activePreset.baseUrl,
        targetModel: activePreset.defaultModel,
      });
      setApiKeyDraft("");
      onClose?.();
    } catch (err) {
      setErrorText(err instanceof Error ? err.message : "Failed to save connector.");
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="w-full rounded-xl border border-[#2D313A] bg-[#181B22] p-3 text-left shadow-sm">
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-1.5 text-[12.5px] font-semibold text-[#ECEEF2]">
          <Sparkles className="h-3.5 w-3.5 shrink-0 text-sky-400" />
          <span>
            {path === "google_ai_studio"
              ? `Connect ${activePreset.label}`
              : availableModels.length > 0
                ? "Sparky Model"
                : "Connect a Model"}
          </span>
        </div>
        <div className="flex items-center gap-1">
          {path === "own_model" && (
            <button
              type="button"
              onClick={() => {
                setActivePreset(GOOGLE_AI_STUDIO_PRESET);
                setPath("google_ai_studio");
                setErrorText(null);
              }}
              className="inline-flex items-center gap-1 rounded-md border border-[#2D313A] bg-[#14161C] px-2 py-1 text-[10.5px] text-[#C5CBD6] transition hover:border-sky-500/40 hover:text-[#ECEEF2]"
            >
              <Plus className="h-3 w-3" />
              <span>Add Provider</span>
            </button>
          )}
          {canDismiss && onClose && (
            <button
              type="button"
              onClick={onClose}
              title="Close"
              className="rounded-md p-1 text-[#8E96A5] transition hover:bg-white/[0.06] hover:text-[#ECEEF2]"
            >
              <X className="h-3.5 w-3.5" />
            </button>
          )}
        </div>
      </div>

      {path === "own_model" && availableModels.length > 0 ? (
        <div className="mt-2.5 space-y-2">
          <div className="flex items-center gap-1.5 rounded-lg border border-[#2D313A] bg-[#141518] px-2.5 py-1.5">
            <Search className="h-3.5 w-3.5 shrink-0 text-[#687080]" />
            <input
              type="text"
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
              placeholder="Search models..."
              className="w-full bg-transparent text-[12px] text-[#ECEEF2] outline-none placeholder:text-[#687080]"
            />
            {searchQuery && (
              <button
                type="button"
                onClick={() => setSearchQuery("")}
                className="text-[#687080] hover:text-[#ECEEF2]"
              >
                <X className="h-3 w-3" />
              </button>
            )}
          </div>

          {providers.length > 2 && (
            <div className="flex flex-wrap gap-1">
              {providers.map((prov) => (
                <button
                  key={prov}
                  type="button"
                  onClick={() => setProviderFilter(prov)}
                  className={`rounded-md px-2 py-0.5 text-[10.5px] font-medium transition ${
                    providerFilter === prov
                      ? "bg-sky-500/20 text-sky-200 ring-1 ring-sky-500/40"
                      : "bg-[#141518] text-[#9AA2B1] hover:bg-[#202329] hover:text-[#ECEEF2]"
                  }`}
                >
                  {prov}
                </button>
              ))}
            </div>
          )}

          <div className="max-h-56 space-y-1 overflow-y-auto pr-0.5">
            {filteredModels.length === 0 ? (
              <div className="py-4 text-center text-[11.5px] text-[#687080]">
                No models match &ldquo;{searchQuery}&rdquo;
              </div>
            ) : (
              filteredModels.map((modelId) => {
                const active = modelId === currentModel;
                return (
                  <button
                    key={modelId}
                    type="button"
                    onClick={() => {
                      onSwitchModel(modelId, false);
                      onClose?.();
                    }}
                    className={`flex w-full items-center justify-between gap-2 rounded-lg border px-2.5 py-1.5 text-left transition ${
                      active
                        ? "border-emerald-500/45 bg-emerald-500/12 text-emerald-100"
                        : "border-transparent bg-[#141518] text-[#DCE4F0] hover:border-[#2D313A] hover:bg-[#1E222B]"
                    }`}
                  >
                    <div className="min-w-0">
                      <div className="truncate text-[12px] font-medium">
                        {formatFriendlyModelName(modelId)}
                      </div>
                      <div className="truncate font-mono text-[10px] text-[#687080]">
                        {modelId}
                      </div>
                    </div>
                    {active && <Check className="h-3.5 w-3.5 shrink-0 text-emerald-400" />}
                  </button>
                );
              })
            )}
          </div>

          {onOpenConnectors && (
            <div className="flex justify-end border-t border-[#2D313A]/70 pt-2">
              <button
                type="button"
                onClick={onOpenConnectors}
                className="inline-flex items-center gap-1 text-[11px] text-[#9AA2B1] transition hover:text-[#ECEEF2]"
              >
                <Settings2 className="h-3 w-3" />
                <span>Manage Connectors</span>
              </button>
            </div>
          )}
        </div>
      ) : (
        <div className="mt-2.5 space-y-2.5">
          {availableModels.length > 0 && (
            <button
              type="button"
              onClick={() => {
                setPath("own_model");
                setErrorText(null);
              }}
              className="inline-flex items-center gap-1 text-[11px] text-[#9AA2B1] transition hover:text-[#ECEEF2]"
            >
              <ArrowLeft className="h-3 w-3" />
              <span>Back to my models</span>
            </button>
          )}

          <div className="flex flex-wrap gap-1">
            {[GOOGLE_AI_STUDIO_PRESET, ...SECONDARY_FREE_PRESETS].map((preset) => (
              <button
                key={preset.id}
                type="button"
                onClick={() => {
                  setActivePreset(preset);
                  setErrorText(null);
                }}
                className={`rounded-md px-2 py-1 text-[11px] font-medium transition ${
                  activePreset.id === preset.id
                    ? "bg-sky-500/20 text-sky-200 ring-1 ring-sky-500/40"
                    : "bg-[#141518] text-[#9AA2B1] hover:bg-[#202329] hover:text-[#ECEEF2]"
                }`}
              >
                {preset.label}
              </button>
            ))}
          </div>

          <button
            type="button"
            onClick={() => void handleOpenKeyPortal(activePreset)}
            className="inline-flex w-full items-center justify-center gap-1.5 rounded-lg border border-sky-500/35 bg-sky-500/15 px-3 py-1.5 text-[11.5px] font-medium text-sky-100 transition hover:bg-sky-500/25"
          >
            <ExternalLink className="h-3.5 w-3.5" />
            <span>Open {activePreset.label} Key Page</span>
          </button>

          <div className="flex items-center gap-1.5">
            <div className="flex flex-1 items-center gap-1.5 rounded-lg border border-[#2D313A] bg-[#141518] px-2.5 py-1.5">
              <KeyRound className="h-3.5 w-3.5 shrink-0 text-[#687080]" />
              <input
                type="password"
                value={apiKeyDraft}
                onChange={(e) => setApiKeyDraft(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") void handleSubmitKey();
                }}
                placeholder={activePreset.keyPlaceholder}
                className="w-full bg-transparent font-mono text-[11.5px] text-[#ECEEF2] outline-none placeholder:text-[#687080]"
              />
            </div>
            <button
              type="button"
              disabled={saving || !apiKeyDraft.trim()}
              onClick={() => void handleSubmitKey()}
              className="inline-flex shrink-0 items-center gap-1 rounded-lg bg-emerald-500 px-3 py-1.5 text-[11.5px] font-semibold text-[#0B0E14] transition hover:bg-emerald-400 disabled:opacity-45"
            >
              {saving ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : "Save"}
            </button>
          </div>

          {errorText && (
            <div className="rounded-lg border border-rose-500/35 bg-rose-500/10 px-2.5 py-1.5 text-[11px] text-rose-200">
              {errorText}
            </div>
          )}
        </div>
      )}
    </div>
  );
}
