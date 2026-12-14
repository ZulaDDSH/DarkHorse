import { useEffect, useMemo, useState } from "react";
import {
  ArrowLeft,
  Check,
  ExternalLink,
  KeyRound,
  Loader2,
  Settings2,
  Sparkles,
  Volume2,
  X,
} from "lucide-react";
import {
  GOOGLE_AI_STUDIO_PRESET,
  SECONDARY_FREE_PRESETS,
  SPARKY_SETUP_SCRIPTS,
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

export function SparkyBrainSetupWizard({
  initialPath = "choose",
  currentModel,
  availableModels,
  compact = true,
  canDismiss = false,
  onClose,
  onOpenExternalUrl,
  onConnectAndSwitch,
  onSwitchModel,
  onOpenConnectors,
  onSpeakGuidance,
}: SparkyBrainSetupWizardProps) {
  const [path, setPath] = useState<SparkyBrainSetupPath>(initialPath);
  const [activePreset, setActivePreset] = useState<SparkyFreeProviderPreset>(
    GOOGLE_AI_STUDIO_PRESET,
  );
  const [apiKeyDraft, setApiKeyDraft] = useState("");
  const [openedPortal, setOpenedPortal] = useState(false);
  const [saving, setSaving] = useState(false);
  const [errorText, setErrorText] = useState<string | null>(null);

  useEffect(() => {
    setPath(initialPath);
    if (initialPath === "google_ai_studio") {
      setActivePreset(GOOGLE_AI_STUDIO_PRESET);
    }
  }, [initialPath]);

  const recommendedOwnModels = useMemo(() => {
    const preferred = availableModels.filter((m) =>
      /flash|haiku|mini|sonnet|llama-3\.3-70b|deepseek-chat|free/i.test(m),
    );
    const rest = availableModels.filter((m) => !preferred.includes(m));
    return [...preferred, ...rest].slice(0, compact ? 8 : 16);
  }, [availableModels, compact]);

  const speakCurrentStep = () => {
    if (!onSpeakGuidance) return;
    if (path === "choose") {
      onSpeakGuidance(SPARKY_SETUP_SCRIPTS.intro);
    } else if (path === "google_ai_studio") {
      onSpeakGuidance(
        openedPortal ? SPARKY_SETUP_SCRIPTS.googleReady : SPARKY_SETUP_SCRIPTS.googleOpen,
      );
    } else {
      onSpeakGuidance(SPARKY_SETUP_SCRIPTS.ownModel);
    }
  };

  const handleOpenGooglePath = () => {
    setActivePreset(GOOGLE_AI_STUDIO_PRESET);
    setPath("google_ai_studio");
    setErrorText(null);
    onSpeakGuidance?.(SPARKY_SETUP_SCRIPTS.googleReady);
  };

  const handleOpenOwnPath = () => {
    setPath("own_model");
    setErrorText(null);
    onSpeakGuidance?.(SPARKY_SETUP_SCRIPTS.ownModel);
  };

  const handleOpenKeyPortal = async (preset: SparkyFreeProviderPreset) => {
    setErrorText(null);
    try {
      await onOpenExternalUrl(preset.keyUrl);
      setOpenedPortal(true);
      if (preset.id === "gemini") {
        onSpeakGuidance?.(SPARKY_SETUP_SCRIPTS.googleOpen);
      } else {
        onSpeakGuidance?.(
          `I opened ${preset.label} in your browser. Create a free key, copy it, and paste it here so I can switch myself over.`,
        );
      }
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
    <div className="w-full rounded-xl border border-sky-500/30 bg-[#181B22] p-3 text-left shadow-sm">
      <div className="flex items-start justify-between gap-2">
        <div className="min-w-0">
          <div className="flex items-center gap-1.5 text-[12.5px] font-semibold text-[#ECEEF2]">
            <Sparkles className="h-3.5 w-3.5 shrink-0 text-sky-400" />
            <span>
              {availableModels.length === 0
                ? "Connect Sparky's Brain"
                : "Set Up or Switch Sparky's Brain"}
            </span>
          </div>
          <p className="mt-0.5 text-[11.5px] leading-snug text-[#9AA2B1]">
            Use a <strong className="text-[#DCE4F0]">free Google AI Studio key</strong> (no card
            needed) or pick <strong className="text-[#DCE4F0]">any model you already own</strong> —
            Sparky will walk you through and switch automatically.
          </p>
        </div>
        <div className="flex shrink-0 items-center gap-1">
          {onSpeakGuidance && (
            <button
              type="button"
              onClick={speakCurrentStep}
              title="Have Sparky walk you through this step aloud"
              className="inline-flex items-center gap-1 rounded-md border border-sky-500/30 bg-sky-500/10 px-2 py-1 text-[10.5px] font-medium text-sky-200 transition hover:bg-sky-500/20"
            >
              <Volume2 className="h-3 w-3" />
              <span>Walk me through</span>
            </button>
          )}
          {canDismiss && onClose && (
            <button
              type="button"
              onClick={onClose}
              title="Close setup"
              className="rounded-md p-1 text-[#8E96A5] transition hover:bg-white/[0.06] hover:text-[#ECEEF2]"
            >
              <X className="h-3.5 w-3.5" />
            </button>
          )}
        </div>
      </div>

      {path === "choose" ? (
        <div
          className={`mt-3 grid gap-2 ${compact ? "grid-cols-1" : "grid-cols-1 md:grid-cols-2"}`}
        >
          <button
            type="button"
            onClick={handleOpenGooglePath}
            className="flex flex-col items-start rounded-xl border border-emerald-500/35 bg-emerald-500/[0.07] p-3 text-left transition hover:border-emerald-400/60 hover:bg-emerald-500/[0.12]"
          >
            <div className="flex w-full items-center justify-between gap-2">
              <span className="text-[12.5px] font-semibold text-emerald-200">
                Free with Google AI Studio
              </span>
              <span className="rounded-full bg-emerald-500/20 px-2 py-0.5 text-[10px] font-semibold text-emerald-200">
                No Card Needed
              </span>
            </div>
            <p className="mt-1 text-[11.5px] leading-snug text-[#C5CBD6]">
              Smart <span className="font-mono text-emerald-200">Gemini 2.5 Flash</span> with 1M
              context and fast voice streaming. Takes ~20 seconds, zero local downloads.
            </p>
            <span className="mt-2 text-[11px] font-medium text-emerald-300">
              Start guided setup →
            </span>
          </button>

          <button
            type="button"
            onClick={handleOpenOwnPath}
            className="flex flex-col items-start rounded-xl border border-[#2D313A] bg-[#14161C] p-3 text-left transition hover:border-sky-500/45 hover:bg-[#1C1F26]"
          >
            <div className="flex w-full items-center justify-between gap-2">
              <span className="text-[12.5px] font-semibold text-[#ECEEF2]">
                Use Your Own Model / Provider
              </span>
              {availableModels.length > 0 && (
                <span className="rounded-full bg-sky-500/15 px-2 py-0.5 text-[10px] font-medium text-sky-200">
                  {availableModels.length} ready
                </span>
              )}
            </div>
            <p className="mt-1 text-[11.5px] leading-snug text-[#9AA2B1]">
              {availableModels.length > 0
                ? "Switch Sparky to any Claude, OpenAI, DeepSeek, or other model you already connected — or add Groq / OpenRouter."
                : "Connect Groq Free, OpenRouter Free, OpenAI, Anthropic, DeepSeek, or any OpenAI-compatible provider."}
            </p>
            <span className="mt-2 text-[11px] font-medium text-sky-300">
              {availableModels.length > 0 ? "Pick or connect a model →" : "Choose provider →"}
            </span>
          </button>
        </div>
      ) : path === "google_ai_studio" ? (
        <div className="mt-3 space-y-2.5">
          <div className="flex items-center justify-between gap-2">
            <button
              type="button"
              onClick={() => {
                setPath("choose");
                setErrorText(null);
              }}
              className="inline-flex items-center gap-1 text-[11px] text-[#9AA2B1] transition hover:text-[#ECEEF2]"
            >
              <ArrowLeft className="h-3 w-3" />
              <span>Back to options</span>
            </button>
            <span className="font-mono text-[10.5px] text-emerald-300">
              {activePreset.label}
            </span>
          </div>

          <div className="space-y-2 rounded-lg border border-[#2D313A] bg-[#14161C] p-2.5">
            <div className="flex items-center justify-between gap-2">
              <div className="text-[11.5px] text-[#DCE4F0]">
                <span className="font-semibold text-emerald-300">Step 1:</span> Open{" "}
                {activePreset.label} and click <strong>Create API key</strong>.
              </div>
              <button
                type="button"
                onClick={() => void handleOpenKeyPortal(activePreset)}
                className="inline-flex shrink-0 items-center gap-1 rounded-md border border-emerald-500/40 bg-emerald-500/15 px-2.5 py-1 text-[11px] font-semibold text-emerald-200 transition hover:bg-emerald-500/25"
              >
                <span>Open Portal</span>
                <ExternalLink className="h-3 w-3" />
              </button>
            </div>

            <div className="space-y-1.5 border-t border-[#2D313A]/70 pt-2">
              <label className="block text-[11.5px] text-[#DCE4F0]">
                <span className="font-semibold text-emerald-300">Step 2:</span> Paste your key
                below — Sparky will save it and switch to{" "}
                <span className="font-mono text-emerald-200">
                  {formatFriendlyModelName(activePreset.defaultModel)}
                </span>
                .
              </label>
              <div className="flex items-center gap-1.5">
                <div className="relative flex-1">
                  <KeyRound className="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2 text-[#687080]" />
                  <input
                    type="password"
                    value={apiKeyDraft}
                    onChange={(e) => setApiKeyDraft(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter" && !saving) {
                        e.preventDefault();
                        void handleSubmitKey();
                      }
                    }}
                    placeholder={activePreset.keyPlaceholder}
                    autoComplete="off"
                    className="w-full rounded-lg border border-[#2D313A] bg-[#1C1F26] py-1.5 pr-2.5 pl-8 font-mono text-[12px] text-[#ECEEF2] outline-none placeholder:text-[#687080] focus:border-emerald-500/50"
                  />
                </div>
                <button
                  type="button"
                  disabled={saving || !apiKeyDraft.trim()}
                  onClick={() => void handleSubmitKey()}
                  className="inline-flex shrink-0 items-center gap-1.5 rounded-lg bg-emerald-500 px-3 py-1.5 text-[11.5px] font-semibold text-[#0E1310] transition hover:bg-emerald-400 disabled:cursor-not-allowed disabled:opacity-45"
                >
                  {saving ? (
                    <Loader2 className="h-3.5 w-3.5 animate-spin" />
                  ) : (
                    <Check className="h-3.5 w-3.5" />
                  )}
                  <span>{saving ? "Connecting…" : "Connect & Switch"}</span>
                </button>
              </div>
              {errorText && (
                <div className="text-[11px] text-rose-300">{errorText}</div>
              )}
              <p className="text-[10.5px] leading-snug text-[#7C8596]">
                {activePreset.privacyNote}
              </p>
            </div>
          </div>
        </div>
      ) : (
        <div className="mt-3 space-y-2.5">
          <div className="flex items-center justify-between gap-2">
            <button
              type="button"
              onClick={() => {
                setPath("choose");
                setErrorText(null);
              }}
              className="inline-flex items-center gap-1 text-[11px] text-[#9AA2B1] transition hover:text-[#ECEEF2]"
            >
              <ArrowLeft className="h-3 w-3" />
              <span>Back to options</span>
            </button>
            {onOpenConnectors && (
              <button
                type="button"
                onClick={onOpenConnectors}
                className="inline-flex items-center gap-1 rounded-md border border-[#2D313A] bg-[#14161C] px-2 py-0.5 text-[10.5px] text-[#C5CBD6] transition hover:border-sky-500/40 hover:text-[#ECEEF2]"
              >
                <Settings2 className="h-3 w-3" />
                <span>All Connectors</span>
              </button>
            )}
          </div>

          {recommendedOwnModels.length > 0 && (
            <div className="space-y-1.5">
              <div className="text-[10.5px] font-semibold uppercase tracking-wider text-[#8E96A5]">
                Click any connected model to switch Sparky now
              </div>
              <div className="flex flex-wrap gap-1.5">
                {recommendedOwnModels.map((m) => {
                  const isCurrent = m === currentModel;
                  return (
                    <button
                      key={m}
                      type="button"
                      onClick={() => {
                        onSwitchModel(m, true);
                        onClose?.();
                      }}
                      className={`inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1 text-[11.5px] transition ${
                        isCurrent
                          ? "border-sky-500/55 bg-sky-500/20 font-semibold text-sky-200"
                          : "border-[#2D313A] bg-[#14161C] text-[#DCE4F0] hover:border-sky-500/40 hover:bg-[#1C1F26]"
                      }`}
                    >
                      {isCurrent && <Check className="h-3 w-3 text-sky-300" />}
                      <span>{formatFriendlyModelName(m)}</span>
                    </button>
                  );
                })}
              </div>
            </div>
          )}

          <div className="space-y-1.5 border-t border-[#2D313A]/70 pt-2">
            <div className="text-[10.5px] font-semibold uppercase tracking-wider text-[#8E96A5]">
              Or quick-connect another free-tier provider
            </div>
            <div className={`grid gap-1.5 ${compact ? "grid-cols-1" : "grid-cols-2"}`}>
              {SECONDARY_FREE_PRESETS.map((preset) => (
                <button
                  key={preset.id}
                  type="button"
                  onClick={() => {
                    setActivePreset(preset);
                    setPath("google_ai_studio");
                    setOpenedPortal(false);
                    setErrorText(null);
                  }}
                  className="flex items-center justify-between gap-2 rounded-lg border border-[#2D313A] bg-[#14161C] px-2.5 py-2 text-left transition hover:border-sky-500/40 hover:bg-[#1C1F26]"
                >
                  <div className="min-w-0">
                    <div className="text-[11.5px] font-semibold text-[#ECEEF2]">
                      {preset.label}
                    </div>
                    <div className="truncate text-[10.5px] text-[#8E96A5]">{preset.tagline}</div>
                  </div>
                  <span className="shrink-0 text-[11px] font-medium text-sky-300">Setup →</span>
                </button>
              ))}
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
