import { useEffect, useState, type ReactNode } from "react";
import {
  ArrowLeft,
  ArrowRight,
  Brain,
  Check,
  ChevronDown,
  ChevronUp,
  ExternalLink,
  KeyRound,
  LayoutGrid,
  Loader2,
  MessageSquare,
  PhoneCall,
  Pin,
  RefreshCw,
  ShieldCheck,
  Sparkles,
  Terminal,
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

interface PrimaryProviderDef {
  id: string;
  name: string;
  shortDesc: string;
  provider: ProviderKind;
  supportsOAuth: boolean;
  supportsCli?: boolean;
  cliBinary?: string;
  apiPlaceholder: string;
  defaultBaseUrl?: string;
}

const PRIMARY_PROVIDERS: PrimaryProviderDef[] = [
  {
    id: "anthropic",
    name: "Claude (Anthropic)",
    shortDesc: "Claude sign-in or API key",
    provider: { kind: "anthropic" },
    supportsOAuth: true,
    apiPlaceholder: "sk-ant-...",
  },
  {
    id: "open_ai",
    name: "OpenAI (Codex & GPT)",
    shortDesc: "Codex sign-in or OpenAI API key",
    provider: { kind: "open_ai" },
    supportsOAuth: true,
    apiPlaceholder: "sk-...",
  },
  {
    id: "opencode",
    name: "OpenCode (Go & Zen)",
    shortDesc: "OpenCode subscription key or CLI",
    provider: { kind: "custom", name: "opencode" },
    supportsOAuth: false,
    supportsCli: true,
    cliBinary: "opencode",
    apiPlaceholder: "OpenCode API key",
    defaultBaseUrl: "https://opencode.ai/zen/v1",
  },
  {
    id: "gemini",
    name: "Google Gemini",
    shortDesc: "Free AI Studio key — powers Sparky's Live Phone Call voice",
    provider: { kind: "custom", name: "gemini" },
    supportsOAuth: false,
    apiPlaceholder: "Gemini API key",
    defaultBaseUrl: "https://generativelanguage.googleapis.com/v1beta/openai",
  },
  {
    id: "freebuff",
    name: "Freebuff CLI",
    shortDesc: "Embedded live terminal inside your chat",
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
    id: "openrouter",
    name: "OpenRouter",
    provider: { kind: "custom", name: "openrouter" },
    defaultBaseUrl: "https://openrouter.ai/api/v1",
    placeholder: "sk-or-...",
  },
  {
    id: "ollama",
    name: "Local Ollama",
    provider: { kind: "open_ai_compatible" },
    defaultBaseUrl: "http://localhost:11434/v1",
    placeholder: "Optional API key (leave blank for Ollama)",
  },
];

interface TourSlide {
  id: string;
  title: string;
  icon: ReactNode;
  summary: string;
  tip: string;
}

const TOUR_SLIDES: TourSlide[] = [
  {
    id: "chat",
    title: "Chat & Starred Models",
    icon: <MessageSquare className="h-7 w-7 text-sky-400" />,
    summary:
      "Pick any connected model in a clean workspace. Star your favorites and hide models you never use so the menu stays calm.",
    tip: "Tip: Pick Freebuff to open a real interactive terminal right inside your chat.",
  },
  {
    id: "swarm",
    title: "Kanban Board & Auto Worktrees",
    icon: <LayoutGrid className="h-7 w-7 text-indigo-400" />,
    summary:
      "Drop a task card into the Auto lane and DarkHorse runs an agent in its own isolated git worktree without touching your main branch.",
    tip: "Tip: Clean up finished or dirty worktrees anytime in Settings → Worktree Logger.",
  },
  {
    id: "sidebar",
    title: "Right-Click Pinning & Organization",
    icon: <Pin className="h-7 w-7 text-amber-400" />,
    summary:
      "Right-click any project or chat in the sidebar to pin it to the top, rename it, fork a new branch of the chat, or export Markdown.",
    tip: "Tip: Pinned chats and projects stay anchored at the top every time you reopen the app.",
  },
  {
    id: "safety",
    title: "Approvals, Hooks & Instructions",
    icon: <ShieldCheck className="h-7 w-7 text-emerald-400" />,
    summary:
      "You stay in charge of risky edits and shell commands. Edit your project and global AGENTS.md, CLAUDE.md, or GEMINI.md files right in Settings.",
    tip: "Tip: Ask Chat or Sparky directly about any instruction file from Settings → Instructions (.md).",
  },
  {
    id: "voice",
    title: "Live Voice Co-Pilot & In-Chat Talk",
    icon: <PhoneCall className="h-7 w-7 text-emerald-400" />,
    summary:
      "Talk hands-free with Sparky on a live phone call (or hit the blue Talk button inside any chat session) to dictate tasks, inspect repos, create project folders, or launch agents on exact models.",
    tip: "Tip: Connect a free Gemini key for flagship Live Voice, or use the automatic 100% local offline Kokoro/Whisper backup.",
  },
  {
    id: "memory",
    title: "Unified Second Brain & Self-Improvement",
    icon: <Brain className="h-7 w-7 text-violet-400" />,
    summary:
      "Sparky saves your Ask history across restarts, automatically reflects on your transcripts and linked project folders, and syncs everything two-way with DarkHorse's visual Second Brain & Memory Graph.",
    tip: "Tip: Everything works with zero setup — customize or view reflections anytime in Settings → Sparky & Voice → Learning.",
  },
];

const SPARKY_MOOD_PREVIEWS: {
  mood: SparkyMood;
  label: string;
  line: string;
}[] = [
  {
    mood: "idle",
    label: "Live Co-Pilot",
    line: "Hey! I'm Sparky — talk to me on a Live Phone Call or hit Talk inside any chat. I can inspect repos, create project folders, and launch coding tasks on the exact model you ask for.",
  },
  {
    mood: "monitoring",
    label: "Watching",
    line: "I track all your active chats, worktrees, and Kanban cards in real time — and keep your Ask history saved on disk so we pick up right where we left off.",
  },
  {
    mood: "approval",
    label: "Needs Approval",
    line: "When an agent needs your approval or hits a fresh error, I'll alert you right away (and you can dismiss alerts in one click).",
  },
  {
    mood: "done",
    label: "Self-Learning",
    line: "After calls and project scans, I automatically reflect, learn your preferences, and sync everything with your DarkHorse Second Brain.",
  },
];

const STEP_LABELS: Record<OnboardingStepId, string> = {
  welcome: "Welcome",
  accounts: "Accounts",
  tour: "Quick Tour",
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
  const [expandedProviderId, setExpandedProviderId] = useState<string | null>(null);
  const [apiKeys, setApiKeys] = useState<Record<string, string>>({});
  const [showMoreProviders, setShowMoreProviders] = useState(false);
  const [tourIndex, setTourIndex] = useState(0);
  const [sparkyMoodIndex, setSparkyMoodIndex] = useState(0);

  useEffect(() => {
    if (!open) return;
    setStepIndex(0);
    setTourIndex(0);
    setSparkyMoodIndex(0);
    setExpandedProviderId(null);
    setShowMoreProviders(false);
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
  const activeSlide = TOUR_SLIDES[tourIndex] ?? TOUR_SLIDES[0];
  const activeSparkyPreview = SPARKY_MOOD_PREVIEWS[sparkyMoodIndex] ?? SPARKY_MOOD_PREVIEWS[0];

  const handleRefresh = async () => {
    setRefreshing(true);
    try {
      await onRefreshConnectors();
    } finally {
      setRefreshing(false);
    }
  };

  const handleOAuthConnect = async (card: PrimaryProviderDef) => {
    setBusyProviderId(card.id);
    try {
      await onStartOAuth({ provider: card.provider, scopes: [] });
      await onRefreshConnectors();
      setExpandedProviderId(null);
    } finally {
      setBusyProviderId(null);
    }
  };

  const handleCliConnect = async (card: PrimaryProviderDef) => {
    setBusyProviderId(card.id);
    try {
      await onConfigureConnector({
        provider: card.provider,
        auth_mode: "cli",
        cli_binary: card.cliBinary,
      });
      await onRefreshConnectors();
      setExpandedProviderId(null);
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
      setExpandedProviderId(null);
    } finally {
      setBusyProviderId(null);
    }
  };

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label="DarkHorse First-Run Setup"
      className="fixed inset-0 z-[110] flex flex-col bg-[#111318] text-[#ECEEF2]"
    >
      <header className="flex shrink-0 items-center justify-between border-b border-[#232730] px-8 py-4">
        <div className="flex items-center gap-3">
          <img
            src="/darkhorse-logo.jpeg"
            alt="DarkHorse"
            className="h-8 w-8 rounded-lg border border-[#2D313A] object-cover"
          />
          <span className="text-[15px] font-semibold tracking-tight text-[#ECEEF2]">
            DarkHorse
          </span>
        </div>

        <nav aria-label="Setup progress" className="flex items-center gap-2">
          {ONBOARDING_STEPS.map((stepId, idx) => {
            const active = idx === stepIndex;
            const past = idx < stepIndex;
            return (
              <button
                key={stepId}
                type="button"
                onClick={() => setStepIndex(idx)}
                className={`flex items-center gap-2 rounded-full px-3.5 py-1.5 text-[13px] font-medium transition ${
                  active
                    ? "bg-indigo-500/20 text-indigo-200 ring-1 ring-indigo-400/50"
                    : past
                      ? "text-[#D0D5DF] hover:bg-[#1C1F27]"
                      : "text-[#687080] hover:bg-[#1C1F27] hover:text-[#9AA2B1]"
                }`}
              >
                <span
                  className={`flex h-5 w-5 items-center justify-center rounded-full text-[11px] ${
                    past
                      ? "bg-emerald-500/20 text-emerald-300"
                      : active
                        ? "bg-indigo-500 text-white"
                        : "bg-[#202329] text-[#9AA2B1]"
                  }`}
                >
                  {past ? <Check className="h-3 w-3" /> : idx + 1}
                </span>
                <span className="hidden md:inline">{STEP_LABELS[stepId]}</span>
              </button>
            );
          })}
        </nav>

        <button
          type="button"
          onClick={() =>
            onComplete({ skipped: true, destinationView: "chat", greetFromSparky: false })
          }
          className="rounded-lg px-3 py-1.5 text-[13px] text-[#9AA2B1] transition hover:bg-[#1C1F27] hover:text-[#ECEEF2]"
        >
          Skip setup
        </button>
      </header>

      <main className="flex min-h-0 flex-1 items-center justify-center overflow-y-auto px-8 py-10">
        {currentStep === "welcome" && (
          <div className="mx-auto flex w-full max-w-xl flex-col items-center text-center">
            <div className="mb-8 flex items-center justify-center">
              <img
                src="/darkhorse-logo.jpeg"
                alt="DarkHorse Studio"
                className="h-24 w-24 rounded-3xl border border-[#2D313A] object-cover shadow-2xl"
              />
              <div className="-ml-5 mt-10 rounded-full border border-[#2D313A] bg-[#141518] p-1.5 shadow-xl">
                <SparkyAvatar mood="idle" variant="default" className="h-14 w-14" enableGlow />
              </div>
            </div>

            <h1 className="text-3xl font-semibold tracking-tight text-[#ECEEF2]">
              Welcome to DarkHorse
            </h1>
            <p className="mt-4 max-w-md text-[15.5px] leading-relaxed text-[#9AA2B1]">
              A calm, local-first workspace for coding with AI agents. Let&apos;s check your
              accounts, show you around, and introduce Sparky.
            </p>

            <button
              type="button"
              onClick={() => setStepIndex(1)}
              className="mt-9 inline-flex items-center gap-2 rounded-xl bg-indigo-500 px-7 py-3.5 text-[15px] font-semibold text-white shadow-lg transition hover:bg-indigo-400"
            >
              <span>Start Setup</span>
              <ArrowRight className="h-4 w-4" />
            </button>

            <p className="mt-4 text-[12.5px] text-[#687080]">Takes less than a minute</p>
          </div>
        )}

        {currentStep === "accounts" && (
          <div className="mx-auto w-full max-w-2xl space-y-6">
            <div className="flex flex-wrap items-end justify-between gap-4">
              <div>
                <h1 className="text-2xl font-semibold tracking-tight text-[#ECEEF2]">
                  {connectedCount > 0
                    ? `You have ${connectedCount} account${connectedCount === 1 ? "" : "s"} ready`
                    : "Connect your AI accounts"}
                </h1>
                <p className="mt-1.5 text-[14px] text-[#9AA2B1]">
                  {connectedCount > 0
                    ? "You're already good to go — click Next, or connect another provider below."
                    : "Pick one provider to connect now. You can add more anytime in Settings."}
                </p>
              </div>
              <button
                type="button"
                disabled={refreshing}
                onClick={() => void handleRefresh()}
                className="inline-flex items-center gap-2 rounded-lg border border-[#2D313A] bg-[#191B1F] px-3.5 py-2 text-[13px] font-medium text-[#ECEEF2] transition hover:bg-[#232730] disabled:opacity-50"
              >
                <RefreshCw className={`h-3.5 w-3.5 ${refreshing ? "animate-spin" : ""}`} />
                <span>Refresh</span>
              </button>
            </div>

            <div className="divide-y divide-[#232730] overflow-hidden rounded-2xl border border-[#232730] bg-[#161920]">
              {PRIMARY_PROVIDERS.map((card) => {
                const connected = isProviderConnected(connectors, card.provider);
                const expanded = expandedProviderId === card.id;
                const isBusy = busyProviderId === card.id;
                return (
                  <div key={card.id} className="px-5 py-4">
                    <div className="flex items-center justify-between gap-4">
                      <div className="min-w-0">
                        <div className="text-[15px] font-medium text-[#ECEEF2]">{card.name}</div>
                        <div className="mt-0.5 text-[13px] text-[#9AA2B1]">{card.shortDesc}</div>
                      </div>

                      <div className="flex shrink-0 items-center gap-3">
                        {connected && (
                          <span className="inline-flex items-center gap-1.5 rounded-full bg-emerald-500/15 px-3 py-1 text-[12.5px] font-medium text-emerald-300">
                            <Check className="h-3.5 w-3.5" />
                            Connected
                          </span>
                        )}
                        <button
                          type="button"
                          onClick={() =>
                            setExpandedProviderId((prev) => (prev === card.id ? null : card.id))
                          }
                          className={`rounded-lg px-3.5 py-2 text-[13px] font-medium transition ${
                            connected
                              ? "text-[#9AA2B1] hover:bg-[#232730] hover:text-[#ECEEF2]"
                              : "bg-indigo-500 text-white hover:bg-indigo-400"
                          }`}
                        >
                          {expanded ? "Close" : connected ? "Manage" : "Connect"}
                        </button>
                      </div>
                    </div>

                    {expanded && (
                      <div className="mt-4 space-y-3 rounded-xl border border-[#232730] bg-[#111318] p-4">
                        <div className="flex flex-wrap items-center gap-2.5">
                          {card.supportsOAuth && (
                            <button
                              type="button"
                              disabled={isBusy}
                              onClick={() => void handleOAuthConnect(card)}
                              className="inline-flex items-center gap-2 rounded-lg bg-indigo-500 px-4 py-2 text-[13px] font-medium text-white transition hover:bg-indigo-400 disabled:opacity-50"
                            >
                              {isBusy ? (
                                <Loader2 className="h-4 w-4 animate-spin" />
                              ) : (
                                <ExternalLink className="h-4 w-4" />
                              )}
                              <span>Sign in via browser / CLI</span>
                            </button>
                          )}
                          {card.supportsCli && (
                            <button
                              type="button"
                              disabled={isBusy}
                              onClick={() => void handleCliConnect(card)}
                              className="inline-flex items-center gap-2 rounded-lg bg-indigo-500 px-4 py-2 text-[13px] font-medium text-white transition hover:bg-indigo-400 disabled:opacity-50"
                            >
                              {isBusy ? (
                                <Loader2 className="h-4 w-4 animate-spin" />
                              ) : (
                                <Terminal className="h-4 w-4" />
                              )}
                              <span>
                                {card.id === "freebuff"
                                  ? "Enable Freebuff Terminal"
                                  : "Detect Local CLI"}
                              </span>
                            </button>
                          )}
                        </div>

                        {card.apiPlaceholder && (
                          <div className="flex items-center gap-2">
                            <KeyRound className="h-4 w-4 shrink-0 text-[#687080]" />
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
                              className="min-w-0 flex-1 rounded-lg border border-[#2D313A] bg-[#161920] px-3 py-2 font-mono text-[13px] text-[#ECEEF2] outline-none placeholder:text-[#687080] focus:border-indigo-400"
                            />
                            <button
                              type="button"
                              disabled={isBusy || !(apiKeys[card.id] ?? "").trim()}
                              onClick={() =>
                                void handleSaveApiKey(card.id, card.provider, card.defaultBaseUrl)
                              }
                              className="rounded-lg bg-emerald-500 px-4 py-2 text-[13px] font-semibold text-slate-950 transition hover:bg-emerald-400 disabled:opacity-40"
                            >
                              Save Key
                            </button>
                          </div>
                        )}
                      </div>
                    )}
                  </div>
                );
              })}
            </div>

            <div>
              <button
                type="button"
                onClick={() => setShowMoreProviders((prev) => !prev)}
                className="inline-flex items-center gap-1.5 text-[13px] text-[#9AA2B1] transition hover:text-[#ECEEF2]"
              >
                {showMoreProviders ? (
                  <ChevronUp className="h-4 w-4" />
                ) : (
                  <ChevronDown className="h-4 w-4" />
                )}
                <span>Other providers (DeepSeek, Gemini, OpenRouter, Ollama)</span>
              </button>

              {showMoreProviders && (
                <div className="mt-3 divide-y divide-[#232730] overflow-hidden rounded-2xl border border-[#232730] bg-[#161920]">
                  {EXTRA_PROVIDERS.map((extra) => {
                    const connected = isProviderConnected(connectors, extra.provider);
                    const isBusy = busyProviderId === extra.id;
                    const allowEmpty = extra.id === "ollama";
                    return (
                      <div
                        key={extra.id}
                        className="flex flex-wrap items-center justify-between gap-3 px-5 py-3.5"
                      >
                        <div className="flex items-center gap-2.5">
                          <span className="text-[14px] font-medium text-[#ECEEF2]">
                            {extra.name}
                          </span>
                          {connected && (
                            <span className="inline-flex items-center gap-1 rounded-full bg-emerald-500/15 px-2.5 py-0.5 text-[11.5px] font-medium text-emerald-300">
                              <Check className="h-3 w-3" />
                              Connected
                            </span>
                          )}
                        </div>
                        <div className="flex min-w-[260px] flex-1 items-center gap-2 sm:max-w-sm">
                          <input
                            type="password"
                            value={apiKeys[extra.id] ?? ""}
                            onChange={(e) =>
                              setApiKeys((prev) => ({ ...prev, [extra.id]: e.target.value }))
                            }
                            placeholder={extra.placeholder}
                            className="min-w-0 flex-1 rounded-lg border border-[#2D313A] bg-[#111318] px-3 py-1.5 font-mono text-[12.5px] text-[#ECEEF2] outline-none placeholder:text-[#687080] focus:border-indigo-400"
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
                            className="rounded-lg bg-[#232730] px-3.5 py-1.5 text-[12.5px] font-medium text-[#ECEEF2] transition hover:bg-indigo-500 hover:text-white disabled:opacity-40"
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
          <div className="mx-auto flex w-full max-w-2xl flex-col items-center text-center">
            <div className="mb-5 flex h-16 w-16 items-center justify-center rounded-2xl border border-[#2D313A] bg-[#161920] shadow-lg">
              {activeSlide.icon}
            </div>

            <p className="text-[12.5px] font-medium uppercase tracking-wider text-indigo-300">
              Quick Tour · {tourIndex + 1} of {TOUR_SLIDES.length}
            </p>
            <h1 className="mt-2 text-2xl font-semibold tracking-tight text-[#ECEEF2]">
              {activeSlide.title}
            </h1>
            <p className="mt-4 max-w-lg text-[15.5px] leading-relaxed text-[#C8CFDC]">
              {activeSlide.summary}
            </p>

            <div className="mt-6 w-full max-w-lg rounded-xl border border-[#232730] bg-[#161920] px-5 py-3.5 text-[13.5px] text-[#9AA2B1]">
              {activeSlide.tip}
            </div>

            <div className="mt-8 flex items-center gap-4">
              <button
                type="button"
                disabled={tourIndex === 0}
                onClick={() => setTourIndex((prev) => Math.max(0, prev - 1))}
                className="rounded-lg border border-[#2D313A] bg-[#161920] px-4 py-2 text-[13px] font-medium text-[#ECEEF2] transition hover:bg-[#232730] disabled:opacity-30"
              >
                Previous
              </button>

              <div className="flex items-center gap-2">
                {TOUR_SLIDES.map((slide, idx) => (
                  <button
                    key={slide.id}
                    type="button"
                    aria-label={slide.title}
                    onClick={() => setTourIndex(idx)}
                    className={`h-2.5 rounded-full transition-all ${
                      idx === tourIndex
                        ? "w-7 bg-indigo-400"
                        : "w-2.5 bg-[#2D313A] hover:bg-[#495061]"
                    }`}
                  />
                ))}
              </div>

              <button
                type="button"
                disabled={tourIndex === TOUR_SLIDES.length - 1}
                onClick={() => setTourIndex((prev) => Math.min(TOUR_SLIDES.length - 1, prev + 1))}
                className="rounded-lg border border-[#2D313A] bg-[#161920] px-4 py-2 text-[13px] font-medium text-[#ECEEF2] transition hover:bg-[#232730] disabled:opacity-30"
              >
                Next tip
              </button>
            </div>
          </div>
        )}

        {currentStep === "sparky" && (
          <div className="mx-auto flex w-full max-w-xl flex-col items-center text-center">
            <div className="flex h-36 w-36 items-center justify-center rounded-3xl border border-sky-500/30 bg-[#141923] shadow-xl">
              <SparkyAvatar
                mood={activeSparkyPreview.mood}
                variant="default"
                className="h-28 w-28"
                enableGlow
                trackCursor
                showShadow
              />
            </div>

            <div className="mt-4 flex flex-wrap justify-center gap-1.5">
              {SPARKY_MOOD_PREVIEWS.map((item, idx) => (
                <button
                  key={item.mood}
                  type="button"
                  onClick={() => setSparkyMoodIndex(idx)}
                  className={`rounded-full px-3 py-1 text-[12px] font-medium transition ${
                    idx === sparkyMoodIndex
                      ? "bg-sky-500/20 text-sky-200 ring-1 ring-sky-400/50"
                      : "bg-[#191B1F] text-[#9AA2B1] hover:text-[#ECEEF2]"
                  }`}
                >
                  {item.label}
                </button>
              ))}
            </div>

            <h1 className="mt-6 text-2xl font-semibold tracking-tight text-[#ECEEF2]">
              Meet Sparky
            </h1>
            <p className="mt-3 max-w-lg rounded-2xl border border-sky-500/25 bg-[#141923] px-5 py-3.5 text-[14.5px] leading-relaxed text-[#D8E6F5]">
              &ldquo;{activeSparkyPreview.line}&rdquo;
            </p>

            <div className="mt-5 grid w-full grid-cols-1 gap-2.5 text-left sm:grid-cols-2">
              <div className="rounded-xl border border-[#232730] bg-[#161920] px-3.5 py-2.5">
                <div className="text-[12.5px] font-semibold text-emerald-300">
                  Live Phone Call + In-Chat Talk
                </div>
                <div className="mt-0.5 text-[11.5px] text-[#9AA2B1]">
                  Natural two-way voice with live speed control and automatic 100% offline backup.
                </div>
              </div>
              <div className="rounded-xl border border-[#232730] bg-[#161920] px-3.5 py-2.5">
                <div className="text-[12.5px] font-semibold text-sky-300">
                  Real Co-Pilot Actions
                </div>
                <div className="mt-0.5 text-[11.5px] text-[#9AA2B1]">
                  Creates/inspects project folders, launches coding chats, and adds Kanban cards.
                </div>
              </div>
              <div className="rounded-xl border border-[#232730] bg-[#161920] px-3.5 py-2.5">
                <div className="text-[12.5px] font-semibold text-amber-300">
                  Persistent Ask &amp; Self-Learning
                </div>
                <div className="mt-0.5 text-[11.5px] text-[#9AA2B1]">
                  Saves Ask history across restarts and auto-reflects from transcripts &amp; repos.
                </div>
              </div>
              <div className="rounded-xl border border-[#232730] bg-[#161920] px-3.5 py-2.5">
                <div className="text-[12.5px] font-semibold text-violet-300">
                  Unified Second Brain
                </div>
                <div className="mt-0.5 text-[11.5px] text-[#9AA2B1]">
                  Two-way sync with DarkHorse Memory &amp; Graph — Sparky can search, save, and edit notes.
                </div>
              </div>
            </div>

            <div className="mt-7 w-full divide-y divide-[#232730] rounded-2xl border border-[#232730] bg-[#161920] text-left">
              <div className="flex flex-wrap items-center justify-between gap-3 px-5 py-4">
                <div>
                  <div className="text-[14px] font-medium text-[#ECEEF2]">
                    Sparky&apos;s Default Model
                  </div>
                  <div className="text-[12.5px] text-[#9AA2B1]">
                    Powers Sparky&apos;s briefings and Master Control checks.
                  </div>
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
                    className="rounded-lg border border-indigo-500/40 bg-indigo-500/15 px-3.5 py-2 text-[12.5px] font-medium text-indigo-200 hover:bg-indigo-500/25"
                  >
                    Connect account first
                  </button>
                )}
              </div>

              <div className="flex items-center justify-between gap-4 px-5 py-4">
                <div>
                  <div className="text-[14px] font-medium text-[#ECEEF2]">
                    Keep Sparky floating in the corner
                  </div>
                  <div className="text-[12.5px] text-[#9AA2B1]">
                    You can also reach Sparky anytime from the top bar.
                  </div>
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
          </div>
        )}
      </main>

      {currentStep !== "welcome" && (
      <footer className="flex shrink-0 items-center justify-between border-t border-[#232730] px-8 py-4">
        <button
          type="button"
          disabled={stepIndex === 0}
          onClick={() => setStepIndex((prev) => Math.max(0, prev - 1))}
          className="inline-flex items-center gap-2 rounded-xl border border-[#2D313A] bg-[#161920] px-4 py-2.5 text-[13.5px] font-medium text-[#ECEEF2] transition hover:bg-[#232730] disabled:pointer-events-none disabled:opacity-30"
        >
          <ArrowLeft className="h-4 w-4" />
          <span>Back</span>
        </button>

        <div className="flex items-center gap-3">
          {currentStep !== "sparky" ? (
            <button
              type="button"
              onClick={() =>
                setStepIndex((prev) => Math.min(ONBOARDING_STEPS.length - 1, prev + 1))
              }
              className="inline-flex items-center gap-2 rounded-xl bg-indigo-500 px-6 py-2.5 text-[14px] font-semibold text-white transition hover:bg-indigo-400"
            >
              <span>Continue</span>
              <ArrowRight className="h-4 w-4" />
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
                className="inline-flex items-center gap-2 rounded-xl border border-sky-500/40 bg-sky-500/15 px-4 py-2.5 text-[13.5px] font-medium text-sky-200 transition hover:bg-sky-500/25"
              >
                <Sparkles className="h-4 w-4" />
                <span>Open Sparky Control Center</span>
              </button>
              <button
                type="button"
                onClick={() =>
                  onComplete({
                    skipped: false,
                    destinationView: "chat",
                    greetFromSparky: true,
                  })
                }
                className="inline-flex items-center gap-2 rounded-xl bg-indigo-500 px-6 py-2.5 text-[14px] font-semibold text-white transition hover:bg-indigo-400"
              >
                <span>Start Using DarkHorse</span>
                <ArrowRight className="h-4 w-4" />
              </button>
            </>
          )}
        </div>
      </footer>
      )}
    </div>
  );
}
