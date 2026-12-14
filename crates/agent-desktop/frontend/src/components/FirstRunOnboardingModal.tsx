import { useEffect, useState, type ReactNode } from "react";
import {
  ArrowLeft,
  ArrowRight,
  Brain,
  Check,
  ChevronDown,
  ChevronUp,
  Cpu,
  ExternalLink,
  KeyRound,
  LayoutGrid,
  Loader2,
  MessageSquare,
  Pin,
  RefreshCw,
  ShieldCheck,
  Sparkles,
  Terminal,
  X,
} from "lucide-react";
import { SparkyAvatar, type SparkyMood } from "./SparkyAvatar";
import { SparkyModelPicker } from "./SparkyModelPicker";
import {
  ONBOARDING_STEPS,
  countConnectedAccounts,
  isProviderConnected,
  type OnboardingStepId,
} from "../lib/onboarding";
import type { AuthMode, ConnectorStatus, ProviderKind, StudioViewId } from "../lib/types";

export interface FirstRunOnboardingModalProps {
  open: boolean;
  connectors: ConnectorStatus[];
  sparkyModel: string;
  availableSparkyModels: string[];
  onChangeSparkyModel: (model: string) => void;
  sparkyFloatingVisible: boolean;
  onToggleSparkyFloating: () => void;
  onRefreshConnectors: () => Promise<void>;
  onConfigureConnector: (params: {
    provider: ProviderKind;
    auth_mode: AuthMode;
    api_key?: string;
    base_url?: string;
    cli_binary?: string;
    account_label?: string;
  }) => Promise<void>;
  onStartOAuth: (params: {
    provider: ProviderKind;
    scopes: string[];
  }) => Promise<{ authorize_url?: string; auth_url?: string } | void>;
  onComplete: (options: {
    skipped: boolean;
    destinationView: StudioViewId;
    greetFromSparky: boolean;
  }) => void;
}

interface PrimaryProviderCardDef {
  id: string;
  name: string;
  subtitle: string;
  provider: ProviderKind;
  supportsOAuth: boolean;
  supportsCli?: boolean;
  cliBinary?: string;
  apiPlaceholder: string;
  defaultBaseUrl?: string;
}

const PRIMARY_PROVIDERS: PrimaryProviderCardDef[] = [
  {
    id: "anthropic",
    name: "Claude (Anthropic)",
    subtitle: "Sign in with your Claude account or paste an Anthropic API key.",
    provider: { kind: "anthropic" },
    supportsOAuth: true,
    apiPlaceholder: "sk-ant-...",
  },
  {
    id: "open_ai",
    name: "OpenAI (Codex & GPT)",
    subtitle: "Connect with Codex CLI sign-in or an OpenAI API key.",
    provider: { kind: "open_ai" },
    supportsOAuth: true,
    apiPlaceholder: "sk-...",
  },
  {
    id: "opencode",
    name: "OpenCode (Go & Zen)",
    subtitle: "Use your OpenCode subscription key or local OpenCode CLI.",
    provider: { kind: "custom", name: "opencode" },
    supportsOAuth: false,
    supportsCli: true,
    cliBinary: "opencode",
    apiPlaceholder: "OpenCode API key",
    defaultBaseUrl: "https://opencode.ai/zen/v1",
  },
  {
    id: "freebuff",
    name: "Freebuff CLI",
    subtitle: "Runs as a real embedded interactive terminal right inside your chat.",
    provider: { kind: "custom", name: "freebuff" },
    supportsOAuth: false,
    supportsCli: true,
    cliBinary: "freebuff",
    apiPlaceholder: "",
  },
];

interface ExtraProviderDef {
  id: string;
  name: string;
  provider: ProviderKind;
  defaultBaseUrl: string;
  placeholder: string;
}

const EXTRA_PROVIDERS: ExtraProviderDef[] = [
  {
    id: "deepseek",
    name: "DeepSeek",
    provider: { kind: "custom", name: "deepseek" },
    defaultBaseUrl: "https://api.deepseek.com/v1",
    placeholder: "DeepSeek API key",
  },
  {
    id: "gemini",
    name: "Google Gemini",
    provider: { kind: "custom", name: "gemini" },
    defaultBaseUrl: "https://generativelanguage.googleapis.com/v1beta/openai",
    placeholder: "Gemini API key",
  },
  {
    id: "openrouter",
    name: "OpenRouter",
    provider: { kind: "custom", name: "openrouter" },
    defaultBaseUrl: "https://openrouter.ai/api/v1",
    placeholder: "sk-or-...",
  },
  {
    id: "ollama",
    name: "Local Ollama / OpenAI-Compatible",
    provider: { kind: "open_ai_compatible" },
    defaultBaseUrl: "http://localhost:11434/v1",
    placeholder: "Optional API key (leave blank for local Ollama)",
  },
];

interface TourStop {
  id: string;
  title: string;
  shortLabel: string;
  destination: StudioViewId;
  icon: ReactNode;
  summary: string;
  tips: string[];
}

const TOUR_STOPS: TourStop[] = [
  {
    id: "chat",
    title: "Chat & Two-Pane Model Picker",
    shortLabel: "Chat & Models",
    destination: "chat",
    icon: <MessageSquare className="h-5 w-5 text-sky-400" />,
    summary:
      "Talk to any connected model in a clean workspace. Star your favorites, hide models you never use, and switch models mid-thread without losing context.",
    tips: [
      "Click the model pill in the composer to star favorites or filter by provider.",
      "Pick Freebuff to launch a live interactive terminal right inside the chat.",
      "Use Settings → Models anytime to customize which models appear.",
    ],
  },
  {
    id: "swarm",
    title: "Kanban Swarm Board & Auto Lane",
    shortLabel: "Kanban Board",
    destination: "swarm",
    icon: <LayoutGrid className="h-5 w-5 text-indigo-400" />,
    summary:
      "Track tasks visually across columns. Move a card into the Auto lane and DarkHorse spins up an isolated git worktree so agents can build without touching your main branch.",
    tips: [
      "Keep multiple agents working in parallel on separate tasks safely.",
      "Set daily provider quota budgets and native OS alerts for completed work.",
    ],
  },
  {
    id: "sidebar",
    title: "Right-Click Sidebar & Pinning",
    shortLabel: "Pin & Organize",
    destination: "chat",
    icon: <Pin className="h-5 w-5 text-amber-400" />,
    summary:
      "Right-click any project or conversation in the sidebar to pin it to the top, rename it, mark unread, fork a branch of the chat, or export to Markdown.",
    tips: [
      "Pinned projects and chats stay anchored at the top across restarts.",
      "Use Fork when you want to try a different approach without losing the original thread.",
    ],
  },
  {
    id: "safety",
    title: "Approvals, Hooks & Self-Improving Skills",
    shortLabel: "Safety & Hooks",
    destination: "settings",
    icon: <ShieldCheck className="h-5 w-5 text-emerald-400" />,
    summary:
      "You stay in control of every risky edit or shell command. Add PreToolUse / PostToolUse hooks and reusable SKILL.md playbooks so agents follow your exact rules.",
    tips: [
      "Pending approvals pop up clearly so you can Allow Once, Always Allow, or Deny.",
      "Inspect diffs before merging anything back to your main branch.",
    ],
  },
  {
    id: "memory",
    title: "Second Brain Memory & Cron Automations",
    shortLabel: "Memory & Cron",
    destination: "memory",
    icon: <Brain className="h-5 w-5 text-violet-400" />,
    summary:
      "Pin durable project decisions into your visual Memory constellation and schedule local recurring automations to run checks or briefings automatically.",
    tips: [
      "Ask your Second Brain questions across past sessions and pinned notes.",
      "Manage isolated profiles and local cron jobs in Settings.",
    ],
  },
];

const SPARKY_MOOD_PREVIEWS: {
  mood: SparkyMood;
  label: string;
  line: string;
}[] = [
  {
    mood: "idle",
    label: "Chill",
    line: "Hey! I'm Sparky — your studio co-pilot. I hang out in the corner and stay out of your way until you need me.",
  },
  {
    mood: "monitoring",
    label: "Watching",
    line: "I keep an eye on every running chat and Kanban agent at once so you never have to tab-hunt to see what's moving.",
  },
  {
    mood: "approval",
    label: "Needs Approval",
    line: "If an agent pauses for your permission or hits a snag, I'll light up amber and take you straight to that thread in one click.",
  },
  {
    mood: "done",
    label: "Task Done",
    line: "When a long build or coding task finishes, I'll pop a quick speech bubble so you know right away.",
  },
];

const STEP_LABELS: Record<OnboardingStepId, string> = {
  welcome: "Welcome",
  accounts: "Accounts",
  tour: "Studio Tour",
  sparky: "Meet Sparky",
};

export function FirstRunOnboardingModal({
  open,
  connectors,
  sparkyModel,
  availableSparkyModels,
  onChangeSparkyModel,
  sparkyFloatingVisible,
  onToggleSparkyFloating,
  onRefreshConnectors,
  onConfigureConnector,
  onStartOAuth,
  onComplete,
}: FirstRunOnboardingModalProps) {
  const [stepIndex, setStepIndex] = useState(0);
  const [refreshing, setRefreshing] = useState(false);
  const [busyProviderId, setBusyProviderId] = useState<string | null>(null);
  const [expandedKeyId, setExpandedKeyId] = useState<string | null>(null);
  const [apiKeys, setApiKeys] = useState<Record<string, string>>({});
  const [showMoreProviders, setShowMoreProviders] = useState(false);
  const [tourIndex, setTourIndex] = useState(0);
  const [destinationView, setDestinationView] = useState<StudioViewId>("chat");
  const [sparkyMoodIndex, setSparkyMoodIndex] = useState(0);

  useEffect(() => {
    if (!open) return;
    setStepIndex(0);
    setTourIndex(0);
    setSparkyMoodIndex(0);
    setExpandedKeyId(null);
  }, [open]);

  useEffect(() => {
    if (!open) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        onComplete({ skipped: true, destinationView: "chat", greetFromSparky: false });
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [open, onComplete]);

  if (!open) return null;

  const currentStep = ONBOARDING_STEPS[stepIndex] ?? "welcome";
  const connectedCount = countConnectedAccounts(connectors);
  const activeTourStop = TOUR_STOPS[tourIndex] ?? TOUR_STOPS[0];
  const activeSparkyPreview = SPARKY_MOOD_PREVIEWS[sparkyMoodIndex] ?? SPARKY_MOOD_PREVIEWS[0];

  const handleRefresh = async () => {
    setRefreshing(true);
    try {
      await onRefreshConnectors();
    } finally {
      setRefreshing(false);
    }
  };

  const handleOAuthConnect = async (card: PrimaryProviderCardDef) => {
    setBusyProviderId(card.id);
    try {
      await onStartOAuth({ provider: card.provider, scopes: [] });
      await onRefreshConnectors();
    } finally {
      setBusyProviderId(null);
    }
  };

  const handleCliConnect = async (card: PrimaryProviderCardDef) => {
    setBusyProviderId(card.id);
    try {
      await onConfigureConnector({
        provider: card.provider,
        auth_mode: "cli",
        cli_binary: card.cliBinary,
      });
      await onRefreshConnectors();
    } finally {
      setBusyProviderId(null);
    }
  };

  const handleSaveApiKey = async (
    id: string,
    provider: ProviderKind,
    defaultBaseUrl?: string,
    allowEmptyKey = false,
  ) => {
    const key = (apiKeys[id] ?? "").trim();
    if (!key && !allowEmptyKey) return;
    setBusyProviderId(id);
    try {
      await onConfigureConnector({
        provider,
        auth_mode: "api_key",
        api_key: key || undefined,
        base_url: defaultBaseUrl || undefined,
      });
      await onRefreshConnectors();
      setApiKeys((prev) => ({ ...prev, [id]: "" }));
      setExpandedKeyId(null);
    } finally {
      setBusyProviderId(null);
    }
  };

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label="DarkHorse First-Run Setup"
      className="fixed inset-0 z-[90] flex items-center justify-center bg-black/75 p-4 backdrop-blur-sm"
    >
      <div className="flex max-h-[90vh] w-full max-w-4xl flex-col overflow-hidden rounded-2xl border border-[#2D313A] bg-[#141518] shadow-2xl">
        <div className="flex flex-wrap items-center justify-between gap-3 border-b border-[#2D313A] bg-[#191B1F] px-6 py-4">
          <div className="flex items-center gap-3">
            <img
              src="/darkhorse-logo.jpeg"
              alt="DarkHorse"
              className="h-8 w-8 rounded-lg border border-[#2D313A] object-cover"
            />
            <div>
              <h1 className="text-[15px] font-semibold tracking-tight text-[#ECEEF2]">
                DarkHorse Setup
              </h1>
              <p className="text-[11.5px] text-[#9AA2B1]">
                Step {stepIndex + 1} of {ONBOARDING_STEPS.length} · {STEP_LABELS[currentStep]}
              </p>
            </div>
          </div>

          <nav aria-label="Setup steps" className="flex items-center gap-1.5">
            {ONBOARDING_STEPS.map((stepId, idx) => {
              const isActive = idx === stepIndex;
              const isPast = idx < stepIndex;
              return (
                <button
                  key={stepId}
                  type="button"
                  onClick={() => setStepIndex(idx)}
                  className={`flex items-center gap-1.5 rounded-full px-3 py-1 text-[11.5px] font-medium transition ${
                    isActive
                      ? "bg-indigo-500/20 text-indigo-200 ring-1 ring-indigo-400/50"
                      : isPast
                        ? "bg-[#202329] text-[#ECEEF2] hover:bg-[#262A32]"
                        : "bg-transparent text-[#687080] hover:bg-[#202329] hover:text-[#9AA2B1]"
                  }`}
                >
                  <span
                    className={`flex h-4 w-4 items-center justify-center rounded-full text-[10px] ${
                      isPast
                        ? "bg-emerald-500/20 text-emerald-300"
                        : isActive
                          ? "bg-indigo-500 text-white"
                          : "bg-[#262A32] text-[#9AA2B1]"
                    }`}
                  >
                    {isPast ? <Check className="h-2.5 w-2.5" /> : idx + 1}
                  </span>
                  <span className="hidden sm:inline">{STEP_LABELS[stepId]}</span>
                </button>
              );
            })}
          </nav>

          <button
            type="button"
            onClick={() =>
              onComplete({ skipped: true, destinationView: "chat", greetFromSparky: false })
            }
            className="inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-[12px] text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
          >
            <span>Skip</span>
            <X className="h-3.5 w-3.5" />
          </button>
        </div>

        <div className="flex-1 overflow-y-auto px-6 py-6">
          {currentStep === "welcome" && (
            <div className="mx-auto max-w-3xl space-y-6">
              <div className="flex flex-col items-center gap-5 rounded-2xl border border-[#2D313A] bg-[#191B1F] p-6 text-center sm:flex-row sm:text-left">
                <div className="flex shrink-0 items-center gap-3">
                  <img
                    src="/darkhorse-logo.jpeg"
                    alt="DarkHorse Studio"
                    className="h-16 w-16 rounded-2xl border border-[#2D313A] object-cover shadow-lg"
                  />
                  <div className="-ml-4 mt-6 rounded-full border border-[#2D313A] bg-[#141518] p-1 shadow-lg">
                    <SparkyAvatar mood="idle" variant="default" className="h-11 w-11" enableGlow />
                  </div>
                </div>
                <div className="min-w-0 flex-1 space-y-1.5">
                  <div className="inline-flex items-center gap-1.5 rounded-full bg-indigo-500/15 px-2.5 py-0.5 text-[11px] font-medium text-indigo-300">
                    <Sparkles className="h-3 w-3" />
                    <span>Welcome to DarkHorse Studio</span>
                  </div>
                  <h2 className="text-xl font-semibold tracking-tight text-[#ECEEF2]">
                    Your local-first workspace for coding with AI agents
                  </h2>
                  <p className="text-[13px] leading-relaxed text-[#9AA2B1]">
                    Let&apos;s take one minute to get your AI accounts connected, show you where
                    everything lives, and introduce you to Sparky.
                  </p>
                </div>
              </div>

              <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
                <button
                  type="button"
                  onClick={() => setStepIndex(1)}
                  className="group rounded-xl border border-[#2D313A] bg-[#191B1F] p-4 text-left transition hover:border-indigo-400/50 hover:bg-[#202329]"
                >
                  <div className="mb-3 flex h-9 w-9 items-center justify-center rounded-lg bg-sky-500/15 text-sky-300">
                    <KeyRound className="h-4.5 w-4.5" />
                  </div>
                  <h3 className="text-[13.5px] font-semibold text-[#ECEEF2]">
                    1. Connect Accounts
                  </h3>
                  <p className="mt-1 text-[12px] leading-relaxed text-[#9AA2B1]">
                    Sign in to Claude, OpenAI, OpenCode, or Freebuff so your models are ready to go.
                  </p>
                </button>

                <button
                  type="button"
                  onClick={() => setStepIndex(2)}
                  className="group rounded-xl border border-[#2D313A] bg-[#191B1F] p-4 text-left transition hover:border-indigo-400/50 hover:bg-[#202329]"
                >
                  <div className="mb-3 flex h-9 w-9 items-center justify-center rounded-lg bg-indigo-500/15 text-indigo-300">
                    <LayoutGrid className="h-4.5 w-4.5" />
                  </div>
                  <h3 className="text-[13.5px] font-semibold text-[#ECEEF2]">
                    2. Quick Studio Tour
                  </h3>
                  <p className="mt-1 text-[12px] leading-relaxed text-[#9AA2B1]">
                    See how Chat, Kanban Auto-mode, sidebar pinning, hooks, and Memory fit together.
                  </p>
                </button>

                <button
                  type="button"
                  onClick={() => setStepIndex(3)}
                  className="group rounded-xl border border-[#2D313A] bg-[#191B1F] p-4 text-left transition hover:border-indigo-400/50 hover:bg-[#202329]"
                >
                  <div className="mb-3 flex h-9 w-9 items-center justify-center rounded-lg bg-amber-500/15 text-amber-300">
                    <Sparkles className="h-4.5 w-4.5" />
                  </div>
                  <h3 className="text-[13.5px] font-semibold text-[#ECEEF2]">
                    3. Meet Sparky
                  </h3>
                  <p className="mt-1 text-[12px] leading-relaxed text-[#9AA2B1]">
                    Meet your floating co-pilot who watches all your chats and flags approvals.
                  </p>
                </button>
              </div>
            </div>
          )}

          {currentStep === "accounts" && (
            <div className="space-y-4">
              <div className="flex flex-wrap items-center justify-between gap-3">
                <div>
                  <h2 className="text-[16px] font-semibold text-[#ECEEF2]">
                    Connect your AI accounts
                  </h2>
                  <p className="mt-0.5 text-[12.5px] text-[#9AA2B1]">
                    Connect at least one provider now, or skip and set them up later in Settings →
                    Connectors &amp; MCP.
                  </p>
                </div>
                <div className="flex items-center gap-2">
                  <span
                    className={`rounded-full px-3 py-1 text-[11.5px] font-medium ${
                      connectedCount > 0
                        ? "bg-emerald-500/15 text-emerald-300 ring-1 ring-emerald-500/30"
                        : "bg-[#202329] text-[#9AA2B1]"
                    }`}
                  >
                    {connectedCount === 0
                      ? "No accounts connected yet"
                      : `${connectedCount} account${connectedCount === 1 ? "" : "s"} connected`}
                  </span>
                  <button
                    type="button"
                    disabled={refreshing}
                    onClick={() => void handleRefresh()}
                    className="inline-flex items-center gap-1.5 rounded-lg border border-[#2D313A] bg-[#191B1F] px-3 py-1.5 text-[12px] font-medium text-[#ECEEF2] transition hover:bg-[#262A32] disabled:opacity-50"
                  >
                    <RefreshCw className={`h-3.5 w-3.5 ${refreshing ? "animate-spin" : ""}`} />
                    <span>Refresh</span>
                  </button>
                </div>
              </div>

              <div className="grid grid-cols-1 gap-3 md:grid-cols-2">
                {PRIMARY_PROVIDERS.map((card) => {
                  const connected = isProviderConnected(connectors, card.provider);
                  const isBusy = busyProviderId === card.id;
                  const keyOpen = expandedKeyId === card.id;
                  return (
                    <div
                      key={card.id}
                      className={`flex flex-col justify-between gap-3 rounded-xl border p-4 transition ${
                        connected
                          ? "border-emerald-500/40 bg-emerald-950/15"
                          : "border-[#2D313A] bg-[#191B1F]"
                      }`}
                    >
                      <div className="space-y-1">
                        <div className="flex items-center justify-between gap-2">
                          <h3 className="text-[13.5px] font-semibold text-[#ECEEF2]">
                            {card.name}
                          </h3>
                          {connected ? (
                            <span className="inline-flex items-center gap-1 rounded-full bg-emerald-500/20 px-2 py-0.5 text-[11px] font-medium text-emerald-300">
                              <Check className="h-3 w-3" />
                              Connected
                            </span>
                          ) : (
                            <span className="rounded-full bg-[#262A32] px-2 py-0.5 text-[11px] text-[#9AA2B1]">
                              Not connected
                            </span>
                          )}
                        </div>
                        <p className="text-[12px] leading-relaxed text-[#9AA2B1]">
                          {card.subtitle}
                        </p>
                      </div>

                      <div className="space-y-2">
                        <div className="flex flex-wrap items-center gap-2">
                          {card.supportsOAuth && (
                            <button
                              type="button"
                              disabled={isBusy}
                              onClick={() => void handleOAuthConnect(card)}
                              className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-500 px-3 py-1.5 text-[12px] font-medium text-white transition hover:bg-indigo-400 disabled:opacity-50"
                            >
                              {isBusy ? (
                                <Loader2 className="h-3.5 w-3.5 animate-spin" />
                              ) : (
                                <ExternalLink className="h-3.5 w-3.5" />
                              )}
                              <span>{connected ? "Reconnect" : "Sign in"}</span>
                            </button>
                          )}

                          {card.supportsCli && (
                            <button
                              type="button"
                              disabled={isBusy}
                              onClick={() => void handleCliConnect(card)}
                              className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-500 px-3 py-1.5 text-[12px] font-medium text-white transition hover:bg-indigo-400 disabled:opacity-50"
                            >
                              {isBusy ? (
                                <Loader2 className="h-3.5 w-3.5 animate-spin" />
                              ) : (
                                <Terminal className="h-3.5 w-3.5" />
                              )}
                              <span>
                                {card.id === "freebuff"
                                  ? connected
                                    ? "Enabled"
                                    : "Enable Freebuff CLI"
                                  : "Use Local CLI"}
                              </span>
                            </button>
                          )}

                          {card.apiPlaceholder && (
                            <button
                              type="button"
                              onClick={() =>
                                setExpandedKeyId((prev) => (prev === card.id ? null : card.id))
                              }
                              className="inline-flex items-center gap-1.5 rounded-lg border border-[#2D313A] bg-[#141518] px-3 py-1.5 text-[12px] font-medium text-[#ECEEF2] transition hover:bg-[#262A32]"
                            >
                              <KeyRound className="h-3.5 w-3.5 text-[#9AA2B1]" />
                              <span>{keyOpen ? "Hide key box" : "Paste API key"}</span>
                            </button>
                          )}
                        </div>

                        {keyOpen && (
                          <div className="flex items-center gap-2 pt-1">
                            <input
                              type="password"
                              value={apiKeys[card.id] ?? ""}
                              onChange={(e) =>
                                setApiKeys((prev) => ({ ...prev, [card.id]: e.target.value }))
                              }
                              onKeyDown={(e) => {
                                if (e.key === "Enter") {
                                  void handleSaveApiKey(
                                    card.id,
                                    card.provider,
                                    card.defaultBaseUrl,
                                  );
                                }
                              }}
                              placeholder={card.apiPlaceholder}
                              className="min-w-0 flex-1 rounded-lg border border-[#2D313A] bg-[#0e1014] px-3 py-1.5 font-mono text-[12px] text-[#ECEEF2] outline-none placeholder:text-[#687080] focus:border-indigo-400"
                            />
                            <button
                              type="button"
                              disabled={isBusy || !(apiKeys[card.id] ?? "").trim()}
                              onClick={() =>
                                void handleSaveApiKey(card.id, card.provider, card.defaultBaseUrl)
                              }
                              className="rounded-lg bg-emerald-500 px-3 py-1.5 text-[12px] font-semibold text-slate-950 transition hover:bg-emerald-400 disabled:opacity-40"
                            >
                              Save
                            </button>
                          </div>
                        )}
                      </div>
                    </div>
                  );
                })}
              </div>

              <div className="rounded-xl border border-[#2D313A] bg-[#191B1F]">
                <button
                  type="button"
                  onClick={() => setShowMoreProviders((prev) => !prev)}
                  className="flex w-full items-center justify-between px-4 py-3 text-left text-[12.5px] font-medium text-[#ECEEF2] hover:bg-[#202329]"
                >
                  <span className="inline-flex items-center gap-2">
                    <Cpu className="h-4 w-4 text-[#9AA2B1]" />
                    <span>More providers (DeepSeek, Google Gemini, OpenRouter, Local Ollama)</span>
                  </span>
                  {showMoreProviders ? (
                    <ChevronUp className="h-4 w-4 text-[#9AA2B1]" />
                  ) : (
                    <ChevronDown className="h-4 w-4 text-[#9AA2B1]" />
                  )}
                </button>
                {showMoreProviders && (
                  <div className="grid grid-cols-1 gap-3 border-t border-[#2D313A] p-4 sm:grid-cols-2">
                    {EXTRA_PROVIDERS.map((extra) => {
                      const connected = isProviderConnected(connectors, extra.provider);
                      const isBusy = busyProviderId === extra.id;
                      const allowEmpty = extra.id === "ollama";
                      return (
                        <div
                          key={extra.id}
                          className="space-y-2 rounded-lg border border-[#2D313A] bg-[#141518] p-3"
                        >
                          <div className="flex items-center justify-between gap-2">
                            <span className="text-[12.5px] font-medium text-[#ECEEF2]">
                              {extra.name}
                            </span>
                            {connected && (
                              <span className="inline-flex items-center gap-1 rounded-full bg-emerald-500/20 px-2 py-0.5 text-[10.5px] font-medium text-emerald-300">
                                <Check className="h-3 w-3" />
                                Connected
                              </span>
                            )}
                          </div>
                          <div className="flex items-center gap-2">
                            <input
                              type="password"
                              value={apiKeys[extra.id] ?? ""}
                              onChange={(e) =>
                                setApiKeys((prev) => ({ ...prev, [extra.id]: e.target.value }))
                              }
                              placeholder={extra.placeholder}
                              className="min-w-0 flex-1 rounded-lg border border-[#2D313A] bg-[#0e1014] px-2.5 py-1.5 font-mono text-[11.5px] text-[#ECEEF2] outline-none placeholder:text-[#687080] focus:border-indigo-400"
                            />
                            <button
                              type="button"
                              disabled={
                                isBusy || (!allowEmpty && !(apiKeys[extra.id] ?? "").trim())
                              }
                              onClick={() =>
                                void handleSaveApiKey(
                                  extra.id,
                                  extra.provider,
                                  extra.defaultBaseUrl,
                                  allowEmpty,
                                )
                              }
                              className="rounded-lg bg-[#262A32] px-2.5 py-1.5 text-[11.5px] font-medium text-[#ECEEF2] transition hover:bg-indigo-500 hover:text-white disabled:opacity-40"
                            >
                              {allowEmpty ? "Enable" : "Save"}
                            </button>
                          </div>
                        </div>
                      );
                    })}
                  </div>
                )}
              </div>
            </div>
          )}

          {currentStep === "tour" && (
            <div className="space-y-4">
              <div>
                <h2 className="text-[16px] font-semibold text-[#ECEEF2]">
                  Quick tour of DarkHorse Studio
                </h2>
                <p className="mt-0.5 text-[12.5px] text-[#9AA2B1]">
                  Click through the 5 core spaces so you know right where to go.
                </p>
              </div>

              <div className="grid grid-cols-1 gap-4 md:grid-cols-[240px_1fr]">
                <div className="space-y-1.5">
                  {TOUR_STOPS.map((stop, idx) => {
                    const active = idx === tourIndex;
                    return (
                      <button
                        key={stop.id}
                        type="button"
                        onClick={() => setTourIndex(idx)}
                        className={`flex w-full items-center gap-3 rounded-xl border px-3 py-2.5 text-left transition ${
                          active
                            ? "border-indigo-400/50 bg-indigo-500/15 text-[#ECEEF2]"
                            : "border-[#2D313A] bg-[#191B1F] text-[#9AA2B1] hover:bg-[#202329] hover:text-[#ECEEF2]"
                        }`}
                      >
                        <span className="shrink-0">{stop.icon}</span>
                        <span className="min-w-0 flex-1 truncate text-[12.5px] font-medium">
                          {stop.shortLabel}
                        </span>
                        <span className="font-mono text-[10.5px] text-[#687080]">
                          {idx + 1}/{TOUR_STOPS.length}
                        </span>
                      </button>
                    );
                  })}
                </div>

                <div className="flex flex-col justify-between rounded-2xl border border-[#2D313A] bg-[#191B1F] p-5">
                  <div className="space-y-4">
                    <div className="flex items-center gap-3">
                      <div className="flex h-11 w-11 items-center justify-center rounded-xl border border-[#2D313A] bg-[#141518]">
                        {activeTourStop.icon}
                      </div>
                      <div>
                        <p className="text-[11px] font-medium uppercase tracking-wider text-indigo-300">
                          Tour Stop {tourIndex + 1} of {TOUR_STOPS.length}
                        </p>
                        <h3 className="text-[16px] font-semibold text-[#ECEEF2]">
                          {activeTourStop.title}
                        </h3>
                      </div>
                    </div>

                    <p className="text-[13.5px] leading-relaxed text-[#D0D5DF]">
                      {activeTourStop.summary}
                    </p>

                    <ul className="space-y-2 rounded-xl border border-[#2D313A] bg-[#141518] p-4">
                      {activeTourStop.tips.map((tip) => (
                        <li
                          key={tip}
                          className="flex items-start gap-2.5 text-[12.5px] leading-relaxed text-[#9AA2B1]"
                        >
                          <Check className="mt-0.5 h-3.5 w-3.5 shrink-0 text-emerald-400" />
                          <span>{tip}</span>
                        </li>
                      ))}
                    </ul>
                  </div>

                  <div className="mt-5 flex flex-wrap items-center justify-between gap-2 border-t border-[#2D313A] pt-4">
                    <label className="inline-flex cursor-pointer items-center gap-2 text-[12px] text-[#9AA2B1]">
                      <input
                        type="checkbox"
                        checked={destinationView === activeTourStop.destination}
                        onChange={(e) =>
                          setDestinationView(
                            e.target.checked ? activeTourStop.destination : "chat",
                          )
                        }
                        className="h-3.5 w-3.5 rounded border-[#2D313A] bg-[#141518] accent-indigo-500"
                      />
                      <span>Start in {activeTourStop.shortLabel} when setup finishes</span>
                    </label>
                    <div className="flex items-center gap-1.5">
                      <button
                        type="button"
                        disabled={tourIndex === 0}
                        onClick={() => setTourIndex((prev) => Math.max(0, prev - 1))}
                        className="rounded-lg border border-[#2D313A] bg-[#141518] px-2.5 py-1 text-[11.5px] text-[#ECEEF2] transition hover:bg-[#262A32] disabled:opacity-35"
                      >
                        Prev tip
                      </button>
                      <button
                        type="button"
                        disabled={tourIndex === TOUR_STOPS.length - 1}
                        onClick={() =>
                          setTourIndex((prev) => Math.min(TOUR_STOPS.length - 1, prev + 1))
                        }
                        className="rounded-lg border border-[#2D313A] bg-[#141518] px-2.5 py-1 text-[11.5px] text-[#ECEEF2] transition hover:bg-[#262A32] disabled:opacity-35"
                      >
                        Next tip
                      </button>
                    </div>
                  </div>
                </div>
              </div>
            </div>
          )}

          {currentStep === "sparky" && (
            <div className="mx-auto max-w-3xl space-y-5">
              <div className="flex flex-col items-center gap-6 rounded-2xl border border-[#2D313A] bg-[#191B1F] p-6 sm:flex-row">
                <div className="flex shrink-0 flex-col items-center gap-3">
                  <div className="flex h-32 w-32 items-center justify-center rounded-2xl border border-sky-500/30 bg-[#11151d] shadow-inner">
                    <SparkyAvatar
                      mood={activeSparkyPreview.mood}
                      variant="default"
                      className="h-24 w-24"
                      enableGlow
                      trackCursor
                      showShadow
                    />
                  </div>
                  <div className="flex flex-wrap justify-center gap-1">
                    {SPARKY_MOOD_PREVIEWS.map((item, idx) => (
                      <button
                        key={item.mood}
                        type="button"
                        onClick={() => setSparkyMoodIndex(idx)}
                        className={`rounded-full px-2.5 py-0.5 text-[11px] font-medium transition ${
                          idx === sparkyMoodIndex
                            ? "bg-sky-500/20 text-sky-200 ring-1 ring-sky-400/50"
                            : "bg-[#202329] text-[#9AA2B1] hover:text-[#ECEEF2]"
                        }`}
                      >
                        {item.label}
                      </button>
                    ))}
                  </div>
                </div>

                <div className="min-w-0 flex-1 space-y-3">
                  <div className="inline-flex items-center gap-1.5 rounded-full bg-sky-500/15 px-2.5 py-0.5 text-[11px] font-medium text-sky-300">
                    <Sparkles className="h-3 w-3" />
                    <span>Meet Sparky · Your Studio Co-Pilot</span>
                  </div>
                  <h2 className="text-lg font-semibold text-[#ECEEF2]">
                    &ldquo;I watch your agents so you don&apos;t have to.&rdquo;
                  </h2>
                  <div className="rounded-xl border border-sky-500/25 bg-[#12161f] p-3.5 text-[13px] leading-relaxed text-[#D8E6F5]">
                    {activeSparkyPreview.line}
                  </div>
                  <div className="grid grid-cols-1 gap-2 pt-1 text-[12px] text-[#9AA2B1] sm:grid-cols-2">
                    <div className="flex items-center gap-2">
                      <Check className="h-3.5 w-3.5 shrink-0 text-sky-400" />
                      <span>Click Sparky anytime to open his quick drawer</span>
                    </div>
                    <div className="flex items-center gap-2">
                      <Check className="h-3.5 w-3.5 shrink-0 text-sky-400" />
                      <span>Drag him to any corner of the window</span>
                    </div>
                    <div className="flex items-center gap-2">
                      <Check className="h-3.5 w-3.5 shrink-0 text-sky-400" />
                      <span>Ask him to brief all open chats at once</span>
                    </div>
                    <div className="flex items-center gap-2">
                      <Check className="h-3.5 w-3.5 shrink-0 text-sky-400" />
                      <span>Jump straight to blocked approvals in 1 click</span>
                    </div>
                  </div>
                </div>
              </div>

              <div className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-[#2D313A] bg-[#191B1F] px-4 py-3">
                <div>
                  <h3 className="text-[13px] font-medium text-[#ECEEF2]">
                    Sparky&apos;s Default Model
                  </h3>
                  <p className="text-[11.5px] text-[#9AA2B1]">
                    Pick which model powers Sparky&apos;s briefings, focus checks, and Master
                    Control assistance.
                  </p>
                </div>
                {availableSparkyModels.length > 0 ? (
                  <SparkyModelPicker
                    model={sparkyModel}
                    availableModels={availableSparkyModels}
                    onChange={onChangeSparkyModel}
                    placement="top"
                    align="right"
                    ariaLabel="Sparky default model"
                  />
                ) : (
                  <button
                    type="button"
                    onClick={() => setStepIndex(1)}
                    className="rounded-lg border border-indigo-500/40 bg-indigo-500/15 px-3 py-1.5 text-[12px] font-medium text-indigo-200 transition hover:bg-indigo-500/25"
                  >
                    Connect an account first
                  </button>
                )}
              </div>

              <div className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-[#2D313A] bg-[#191B1F] px-4 py-3">
                <div>
                  <h3 className="text-[13px] font-medium text-[#ECEEF2]">
                    Show Sparky floating in the corner
                  </h3>
                  <p className="text-[11.5px] text-[#9AA2B1]">
                    You can hide or bring Sparky back anytime from Sparky Master Control.
                  </p>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={sparkyFloatingVisible}
                  onClick={onToggleSparkyFloating}
                  className={`relative inline-flex h-6 w-11 shrink-0 items-center rounded-full transition ${
                    sparkyFloatingVisible ? "bg-sky-500" : "bg-[#2D313A]"
                  }`}
                >
                  <span
                    className={`inline-block h-4 w-4 transform rounded-full bg-white transition ${
                      sparkyFloatingVisible ? "translate-x-6" : "translate-x-1"
                    }`}
                  />
                </button>
              </div>
            </div>
          )}
        </div>

        <div className="flex flex-wrap items-center justify-between gap-3 border-t border-[#2D313A] bg-[#191B1F] px-6 py-4">
          <button
            type="button"
            disabled={stepIndex === 0}
            onClick={() => setStepIndex((prev) => Math.max(0, prev - 1))}
            className="inline-flex items-center gap-1.5 rounded-lg border border-[#2D313A] bg-[#141518] px-3.5 py-2 text-[12.5px] font-medium text-[#ECEEF2] transition hover:bg-[#262A32] disabled:pointer-events-none disabled:opacity-35"
          >
            <ArrowLeft className="h-3.5 w-3.5" />
            <span>Back</span>
          </button>

          <div className="flex flex-wrap items-center gap-2">
            {currentStep !== "sparky" ? (
              <button
                type="button"
                onClick={() =>
                  setStepIndex((prev) => Math.min(ONBOARDING_STEPS.length - 1, prev + 1))
                }
                className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-500 px-4 py-2 text-[12.5px] font-semibold text-white transition hover:bg-indigo-400"
              >
                <span>
                  {currentStep === "welcome"
                    ? "Get Started"
                    : currentStep === "accounts" && connectedCount === 0
                      ? "Continue for now"
                      : "Next"}
                </span>
                <ArrowRight className="h-3.5 w-3.5" />
              </button>
            ) : (
              <>
                <button
                  type="button"
                  onClick={() =>
                    onComplete({
                      skipped: false,
                      destinationView: "sparky",
                      greetFromSparky: true,
                    })
                  }
                  className="inline-flex items-center gap-1.5 rounded-lg border border-sky-500/40 bg-sky-500/15 px-3.5 py-2 text-[12.5px] font-medium text-sky-200 transition hover:bg-sky-500/25"
                >
                  <Sparkles className="h-3.5 w-3.5" />
                  <span>Open Sparky Control Center</span>
                </button>
                <button
                  type="button"
                  onClick={() =>
                    onComplete({
                      skipped: false,
                      destinationView,
                      greetFromSparky: true,
                    })
                  }
                  className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-500 px-4 py-2 text-[12.5px] font-semibold text-white transition hover:bg-indigo-400"
                >
                  <span>Start Using DarkHorse</span>
                  <ArrowRight className="h-3.5 w-3.5" />
                </button>
              </>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
