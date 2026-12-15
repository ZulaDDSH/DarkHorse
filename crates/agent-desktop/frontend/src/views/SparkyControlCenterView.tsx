import { useEffect, useMemo, useRef, useState } from "react";
import {
  AlertTriangle,
  ArrowRight,
  Check,
  Eye,
  EyeOff,
  Loader2,
  MessageSquare,
  Radar,
  Search,
  Send,
  ShieldAlert,
  Sparkles,
  Square,
  X,
} from "lucide-react";
import { MarkdownBlock } from "../components/MarkdownBlock";
import { SparkyAutomationsPanel } from "../components/SparkyAutomationsPanel";
import { SparkyAvatar } from "../components/SparkyAvatar";
import {
  SparkyBrainSetupWizard,
  type SparkyConnectPresetInput,
} from "../components/SparkyBrainSetupWizard";
import { SparkyModelPicker } from "../components/SparkyModelPicker";
import type { SparkyBrainSetupPath } from "../lib/sparkyBrainSetup";
import {
  SPARKY_CONTEXT_OPEN,
  stripSparkyContext,
  type MonitoredThreadEntry,
  type MonitoredThreadState,
  type SparkyRadarSummary,
} from "../lib/sparkyMonitor";
import type { SparkyProjectLocation } from "../lib/sparkyProjects";
import type { ApprovalDecision, StudioSnapshot, ThreadView } from "../lib/types";

interface SparkyControlCenterViewProps {
  snapshot: StudioSnapshot;
  radar: SparkyRadarSummary;
  sparkyThread: ThreadView | null;
  activeThreadId: string | null;
  sparkyModel: string;
  availableModels: string[];
  onChangeSparkyModel: (model: string, speakConfirmation?: boolean) => void;
  hasRealModels: boolean;
  brainSetupOpen?: boolean;
  brainSetupPath?: SparkyBrainSetupPath;
  onSetBrainSetup?: (open: boolean, path?: SparkyBrainSetupPath) => void;
  onOpenExternalUrl?: (url: string) => Promise<void>;
  onConnectAndSwitchSparky?: (input: SparkyConnectPresetInput) => Promise<void>;
  onOpenConnectorsView?: () => void;
  onSpeakGuidance?: (text: string) => void;
  floatingVisible: boolean;
  onToggleFloating: () => void;
  onResetPosition: () => void;
  onJumpToThread: (threadId: string) => void;
  onOpenSwarmBoard: () => void;
  onResolveApproval: (approvalId: string, decision: ApprovalDecision) => Promise<void>;
  onSendSparkyPrompt: (prompt: string) => Promise<void>;
  onCancelSparkyTurn: (threadId: string, turnId: string) => Promise<void>;
  onSendToActiveChat: (message: string) => Promise<void>;
  projectLocations?: SparkyProjectLocation[];
  onDispatchTask?: (input: {
    title: string;
    instructions: string;
    projectFolder: string;
    model: string;
  }) => Promise<void>;
}

type StateFilter = "all" | MonitoredThreadState;
type ControlViewMode = "console" | "chats" | "automations";

const BRIEFING_PROMPTS = [
  "Keep me on track — what should I focus on next?",
  "Give me a quick status briefing across all my chats",
  "What is blocked or waiting on my approval?",
];

function formatShortTime(iso: string): string {
  const diffMs = Math.max(0, Date.now() - new Date(iso).getTime());
  const mins = Math.floor(diffMs / 60_000);
  if (mins < 1) return "now";
  if (mins < 60) return `${mins}m`;
  const hrs = Math.floor(mins / 60);
  if (hrs < 24) return `${hrs}h`;
  return `${Math.floor(hrs / 24)}d`;
}

export function SparkyControlCenterView({
  snapshot,
  radar,
  sparkyThread,
  activeThreadId,
  sparkyModel,
  availableModels,
  onChangeSparkyModel,
  hasRealModels,
  brainSetupOpen = false,
  brainSetupPath = "choose",
  onSetBrainSetup,
  onOpenExternalUrl,
  onConnectAndSwitchSparky,
  onOpenConnectorsView,
  onSpeakGuidance,
  floatingVisible,
  onToggleFloating,
  onJumpToThread,
  onResolveApproval,
  onSendSparkyPrompt,
  onCancelSparkyTurn,
  onSendToActiveChat,
  projectLocations = [],
  onDispatchTask,
}: SparkyControlCenterViewProps) {
  const [filter, setFilter] = useState<StateFilter>("all");
  const [viewMode, setViewMode] = useState<ControlViewMode>("chats");
  const [dispatchText, setDispatchText] = useState("");
  const [dispatchFolder, setDispatchFolder] = useState(projectLocations[0]?.path ?? "");
  const [dispatchModel, setDispatchModel] = useState(sparkyModel || availableModels[0] || "");

  useEffect(() => {
    if (!dispatchFolder && projectLocations[0]?.path) {
      setDispatchFolder(projectLocations[0].path);
    }
  }, [dispatchFolder, projectLocations]);

  useEffect(() => {
    const nextDefault = sparkyModel || availableModels[0] || "";
    const modelUnavailable =
      availableModels.length > 0 && Boolean(dispatchModel) && !availableModels.includes(dispatchModel);
    if ((!dispatchModel || modelUnavailable) && nextDefault && nextDefault !== dispatchModel) {
      setDispatchModel(nextDefault);
    }
  }, [availableModels, dispatchModel, sparkyModel]);
  const [dispatching, setDispatching] = useState(false);
  const [search, setSearch] = useState("");
  const [draft, setDraft] = useState("");
  const [sending, setSending] = useState(false);
  const [relayingId, setRelayingId] = useState<string | null>(null);
  const [resolvingId, setResolvingId] = useState<string | null>(null);
  const scrollRef = useRef<HTMLDivElement | null>(null);

  const sparkyStreaming = Boolean(sparkyThread?.active_turn_id);
  const items = sparkyThread?.items ?? [];
  const lastUserItem = [...items].reverse().find((it) => it.kind === "user_message");
  const isCheckingChats = Boolean(
    lastUserItem &&
      lastUserItem.kind === "user_message" &&
      lastUserItem.text.includes(SPARKY_CONTEXT_OPEN),
  );

  useEffect(() => {
    if (!scrollRef.current) return;
    scrollRef.current.scrollTop = scrollRef.current.scrollHeight;
  }, [items.length, sparkyStreaming, sending]);

  const filteredEntries = useMemo(() => {
    const q = search.trim().toLowerCase();
    return radar.entries.filter((entry) => {
      if (filter !== "all" && entry.state !== filter) return false;
      if (!q) return true;
      return (
        entry.title.toLowerCase().includes(q) ||
        entry.detail.toLowerCase().includes(q)
      );
    });
  }, [filter, radar.entries, search]);

  const handleSend = async (promptOverride?: string) => {
    const trimmed = (promptOverride ?? draft).trim();
    if (!trimmed || sending || !hasRealModels) return;
    setSending(true);
    if (!promptOverride) setDraft("");
    try {
      await onSendSparkyPrompt(trimmed);
    } finally {
      setSending(false);
    }
  };

  const handleRelay = async (itemId: string, text: string) => {
    if (!text.trim() || relayingId) return;
    setRelayingId(itemId);
    try {
      await onSendToActiveChat(`[From Sparky Control Center]\n${text.trim()}`);
    } finally {
      setRelayingId(null);
    }
  };

  const handleApprovalClick = async (approvalId: string, decision: ApprovalDecision) => {
    if (resolvingId) return;
    setResolvingId(approvalId);
    try {
      await onResolveApproval(approvalId, decision);
    } finally {
      setResolvingId(null);
    }
  };

  const runningSwarmTasks = snapshot.tasks.filter((t) => t.status === "running").length;

  const renderEntryRow = (entry: MonitoredThreadEntry) => {
    const isCurrent = entry.threadId === activeThreadId;
    return (
      <div
        key={entry.threadId}
        className={`rounded-xl border px-3.5 py-2.5 backdrop-blur-md transition ${
          entry.state === "approval"
            ? "border-amber-400/35 bg-amber-500/[0.08]"
            : entry.state === "error"
              ? "border-rose-400/35 bg-rose-500/[0.08]"
              : isCurrent
                ? "border-sky-400/35 bg-[#121622]/85"
                : "border-white/[0.08] bg-[#10131d]/75 hover:border-white/[0.18]"
        }`}
      >
        <div className="flex items-start justify-between gap-3">
          <button
            type="button"
            onClick={() => onJumpToThread(entry.threadId)}
            className="min-w-0 flex-1 text-left"
          >
            <div className="flex items-center gap-2">
              <span className="truncate text-[13.5px] font-semibold text-white">
                {entry.title}
              </span>
              {isCurrent && (
                <span className="shrink-0 rounded bg-sky-500/20 px-1.5 py-0.5 text-[10px] font-medium text-sky-300">
                  Active Tab
                </span>
              )}
              {(entry.teamMode || entry.activeWorkers.length > 0) && (
                <span className="shrink-0 rounded bg-violet-500/20 px-1.5 py-0.5 text-[10px] font-medium text-violet-300">
                  {entry.activeWorkers.length > 0
                    ? `Team · ${entry.activeWorkers.length}`
                    : "Team"}
                </span>
              )}
            </div>
            <p className="mt-0.5 line-clamp-2 text-[12px] text-slate-300">{entry.detail}</p>
          </button>

          <div className="flex shrink-0 flex-col items-end gap-1">
            {entry.state === "approval" ? (
              <span className="inline-flex items-center gap-1 rounded-full bg-amber-500/20 px-2 py-0.5 text-[10.5px] font-medium text-amber-200">
                <ShieldAlert className="h-3 w-3" />
                Approval
              </span>
            ) : entry.state === "error" ? (
              <span className="inline-flex items-center gap-1 rounded-full bg-rose-500/20 px-2 py-0.5 text-[10.5px] font-medium text-rose-200">
                <AlertTriangle className="h-3 w-3" />
                Error
              </span>
            ) : entry.state === "running" ? (
              <span className="inline-flex items-center gap-1 rounded-full bg-sky-500/20 px-2 py-0.5 text-[10.5px] font-medium text-sky-200">
                <Loader2 className="h-3 w-3 animate-spin" />
                Running
              </span>
            ) : (
              <span className="rounded-full bg-white/[0.06] px-2 py-0.5 text-[10.5px] text-slate-400">
                Idle
              </span>
            )}
            <span className="font-mono text-[10.5px] text-slate-500">
              {formatShortTime(entry.updatedAt)}
            </span>
          </div>
        </div>

        {entry.pendingApproval && (
          <div className="mt-2 flex items-center gap-2 border-t border-amber-400/20 pt-2">
            <button
              type="button"
              disabled={resolvingId === entry.pendingApproval.request.id}
              onClick={() =>
                void handleApprovalClick(entry.pendingApproval!.request.id, {
                  decision: "approve_once",
                })
              }
              className="inline-flex items-center gap-1 rounded-lg bg-emerald-500/25 px-2.5 py-1 text-[11.5px] font-medium text-emerald-200 transition hover:bg-emerald-500/35 disabled:opacity-50"
            >
              <Check className="h-3 w-3" />
              Approve
            </button>
            <button
              type="button"
              disabled={resolvingId === entry.pendingApproval.request.id}
              onClick={() =>
                void handleApprovalClick(entry.pendingApproval!.request.id, {
                  decision: "deny",
                  reason: "Denied via Sparky Control Center",
                })
              }
              className="inline-flex items-center gap-1 rounded-lg bg-rose-500/25 px-2.5 py-1 text-[11.5px] font-medium text-rose-200 transition hover:bg-rose-500/35 disabled:opacity-50"
            >
              <X className="h-3 w-3" />
              Deny
            </button>
            <button
              type="button"
              onClick={() => onJumpToThread(entry.threadId)}
              className="ml-auto inline-flex items-center gap-1 rounded-lg border border-white/[0.1] bg-[#0b0e17] px-2.5 py-1 text-[11.5px] text-slate-300 transition hover:text-white"
            >
              Jump to Chat
              <ArrowRight className="h-3 w-3" />
            </button>
          </div>
        )}
      </div>
    );
  };

  return (
    <div
      className="relative flex h-full w-full flex-col overflow-hidden bg-[#070910] text-[#ECEEF2]"
      style={{
        backgroundImage: "url('/sparky-control-bg.jpg')",
        backgroundSize: "cover",
        backgroundPosition: "center",
      }}
    >
      <div
        aria-hidden="true"
        className="pointer-events-none absolute inset-0 bg-gradient-to-b from-[#070910]/75 via-[#080b14]/70 to-[#06080f]/88"
      />

      <div className="relative z-10 flex h-full w-full flex-col overflow-hidden p-5">
        <header className="flex flex-wrap items-center justify-between gap-4 rounded-2xl border border-white/[0.09] bg-[#0c101b]/80 px-5 py-3.5 backdrop-blur-md">
          <div className="flex items-center gap-4">
            <SparkyAvatar
              mood={radar.mood}
              className="h-16 w-16 shrink-0"
              enableGlow
              trackCursor
            />
            <div>
              <div className="flex items-center gap-2">
                <h1 className="text-[17px] font-semibold tracking-tight text-white">
                  Sparky Master Control
                </h1>
                <span className="rounded-full border border-sky-400/35 bg-sky-500/15 px-2 py-0.5 text-[11px] font-medium text-sky-200">
                  Command Center
                </span>
              </div>
              <p className="mt-0.5 text-[12.5px] text-slate-300">{radar.statusLine}</p>
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <div
              role="tablist"
              aria-label="Sparky Control Center view"
              className="flex items-center rounded-lg border border-white/[0.1] bg-[#090c14]/90 p-0.5 text-[12px]"
            >
              {(
                [
                  ["console", "Briefing"],
                  ["chats", `Chats (${radar.totalChats})`],
                  ["automations", "Automations"],
                ] as [ControlViewMode, string][]
              ).map(([mode, label]) => (
                <button
                  key={mode}
                  type="button"
                  role="tab"
                  aria-selected={viewMode === mode}
                  onClick={() => setViewMode(mode)}
                  className={`rounded-md px-3 py-1 font-medium transition ${
                    viewMode === mode
                      ? "bg-sky-500/25 text-sky-100"
                      : "text-slate-400 hover:text-white"
                  }`}
                >
                  {label}
                </button>
              ))}
            </div>
            <button
              type="button"
              onClick={onToggleFloating}
              className={`inline-flex items-center gap-1.5 rounded-lg border px-3 py-1.5 text-[12px] font-medium transition ${
                floatingVisible
                  ? "border-sky-400/35 bg-sky-500/15 text-sky-200 hover:bg-sky-500/25"
                  : "border-white/[0.1] bg-[#121726]/90 text-slate-300 hover:text-white"
              }`}
            >
              {floatingVisible ? <Eye className="h-3.5 w-3.5" /> : <EyeOff className="h-3.5 w-3.5" />}
              <span>{floatingVisible ? "Floating: On" : "Floating: Off"}</span>
            </button>
          </div>
        </header>

        {onDispatchTask && (
          <div className="mt-3 flex flex-wrap items-center gap-2 rounded-2xl border border-sky-400/25 bg-[#0c101b]/85 p-3 backdrop-blur-md">
            <input
              type="text"
              value={dispatchText}
              onChange={(e) => setDispatchText(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && dispatchText.trim() && !dispatching) {
                  setDispatching(true);
                  const txt = dispatchText.trim();
                  const title = txt.length > 48 ? `${txt.slice(0, 48)}…` : txt;
                  void onDispatchTask({
                    title,
                    instructions: txt,
                    projectFolder: dispatchFolder || projectLocations[0]?.path || "",
                    model: dispatchModel || sparkyModel || availableModels[0] || "",
                  })
                    .then(() => setDispatchText(""))
                    .finally(() => setDispatching(false));
                }
              }}
              placeholder="Dispatch a new coding task via Sparky (pick folder + model)…"
              className="min-w-[240px] flex-1 rounded-lg border border-white/[0.1] bg-[#070910] px-3 py-1.5 text-[12.5px] text-white outline-none placeholder:text-slate-500 focus:border-sky-400/60"
            />
            {projectLocations.length > 0 && (
              <select
                value={dispatchFolder || projectLocations[0]?.path || ""}
                onChange={(e) => setDispatchFolder(e.target.value)}
                aria-label="Project folder"
                className="rounded-lg border border-white/[0.1] bg-[#070910] px-2.5 py-1.5 text-[12px] text-slate-200 outline-none"
              >
                {projectLocations.map((p) => (
                  <option key={p.id} value={p.path}>
                    {p.name}
                  </option>
                ))}
              </select>
            )}
            {availableModels.length > 0 && (
              <select
                value={dispatchModel || sparkyModel || availableModels[0] || ""}
                onChange={(e) => setDispatchModel(e.target.value)}
                aria-label="Target model"
                className="max-w-[200px] rounded-lg border border-white/[0.1] bg-[#070910] px-2.5 py-1.5 text-[12px] text-slate-200 outline-none"
              >
                {availableModels.map((m) => (
                  <option key={m} value={m}>
                    {m}
                  </option>
                ))}
              </select>
            )}
            <button
              type="button"
              disabled={!dispatchText.trim() || dispatching}
              onClick={() => {
                if (!dispatchText.trim() || dispatching) return;
                setDispatching(true);
                const txt = dispatchText.trim();
                const title = txt.length > 48 ? `${txt.slice(0, 48)}…` : txt;
                void onDispatchTask({
                  title,
                  instructions: txt,
                  projectFolder: dispatchFolder || projectLocations[0]?.path || "",
                  model: dispatchModel || sparkyModel || availableModels[0] || "",
                })
                  .then(() => setDispatchText(""))
                  .finally(() => setDispatching(false));
              }}
              className="inline-flex items-center gap-1.5 rounded-lg bg-emerald-500 px-3.5 py-1.5 text-[12px] font-semibold text-[#0B0E14] transition hover:bg-emerald-400 disabled:opacity-40"
            >
              <Sparkles className="h-3.5 w-3.5" />
              <span>{dispatching ? "Launching…" : "Launch Task"}</span>
            </button>
          </div>
        )}

        <div className="mt-3 flex flex-wrap items-center gap-4 px-1 text-[12px] text-slate-400">
          <span>
            <strong className="font-mono text-white">{radar.totalChats}</strong> chats
          </span>
          <span>
            <strong className="font-mono text-sky-300">{radar.runningCount}</strong> running
          </span>
          <span>
            <strong className="font-mono text-amber-300">{radar.approvalCount}</strong> approvals
          </span>
          <span>
            <strong className="font-mono text-rose-300">{radar.errorCount}</strong> errors
          </span>
          <span>
            <strong className="font-mono text-emerald-300">
              {runningSwarmTasks}/{snapshot.tasks.length}
            </strong>{" "}
            swarm
          </span>
        </div>

        <div className="mt-3 flex min-h-0 flex-1 flex-col">
          {viewMode === "automations" && (
            <div className="min-h-0 flex-1 overflow-y-auto">
              <SparkyAutomationsPanel
                onSendSparkyPrompt={async (prompt) => {
                  setViewMode("console");
                  await onSendSparkyPrompt(prompt);
                }}
                hasRealModels={hasRealModels}
              />
            </div>
          )}
          {viewMode === "chats" && (
          <section className="flex min-h-0 flex-1 flex-col rounded-2xl border border-white/[0.09] bg-[#0c101b]/78 backdrop-blur-md">
            <div className="flex flex-wrap items-center justify-between gap-2 border-b border-white/[0.07] px-4 py-3">
              <div className="flex items-center gap-2">
                <Radar className="h-4 w-4 text-sky-400" />
                <h2 className="text-[14px] font-semibold text-white">Live All-Chats Operations</h2>
              </div>
              <div className="flex flex-wrap items-center gap-1">
                {(["all", "approval", "error", "running", "idle"] as StateFilter[]).map((f) => (
                  <button
                    key={f}
                    type="button"
                    onClick={() => setFilter(f)}
                    className={`rounded-md px-2 py-1 text-[11px] font-medium capitalize transition ${
                      filter === f
                        ? "bg-sky-500/25 text-sky-200"
                        : "text-slate-400 hover:bg-white/[0.06] hover:text-white"
                    }`}
                  >
                    {f}
                  </button>
                ))}
              </div>
            </div>

            <div className="border-b border-white/[0.06] px-4 py-2">
              <div className="flex items-center gap-2 rounded-lg border border-white/[0.08] bg-[#070910]/80 px-2.5 py-1.5">
                <Search className="h-3.5 w-3.5 text-slate-500" />
                <input
                  type="text"
                  value={search}
                  onChange={(e) => setSearch(e.target.value)}
                  placeholder="Filter chats by title or status…"
                  className="w-full bg-transparent text-[12.5px] text-white outline-none placeholder:text-slate-500"
                />
              </div>
            </div>

            <div className="min-h-0 flex-1 space-y-2 overflow-y-auto p-4">
              {filteredEntries.length === 0 ? (
                <div className="flex flex-col items-center justify-center rounded-xl border border-dashed border-white/[0.1] py-12 text-center">
                  <MessageSquare className="mb-2 h-6 w-6 text-slate-500" />
                  <div className="text-[13px] font-medium text-white">No matching chats</div>
                  <p className="mt-1 text-[12px] text-slate-400">
                    Sparky monitors every active conversation here automatically.
                  </p>
                </div>
              ) : (
                filteredEntries.map(renderEntryRow)
              )}
            </div>
          </section>
          )}

          {viewMode === "console" && (
          <section className="flex min-h-0 flex-1 flex-col rounded-2xl border border-white/[0.09] bg-[#0c101b]/82 backdrop-blur-md">
            <div className="flex flex-wrap items-center justify-between gap-2 border-b border-white/[0.07] px-4 py-3">
              <div className="flex items-center gap-2">
                <Sparkles className="h-4 w-4 text-sky-400" />
                <h2 className="text-[14px] font-semibold text-white">Sparky Briefing Console</h2>
              </div>
              <div className="flex items-center gap-2">
                {onSetBrainSetup && (
                  <button
                    type="button"
                    onClick={() => onSetBrainSetup(!brainSetupOpen, "choose")}
                    className="rounded-lg border border-sky-500/35 bg-sky-500/10 px-2.5 py-1 text-[11.5px] font-medium text-sky-200 transition hover:bg-sky-500/20"
                  >
                    {brainSetupOpen ? "Hide Brain Setup" : "Setup / Switch Brain"}
                  </button>
                )}
                {availableModels.length > 0 && (
                  <div className="shrink-0">
                    <SparkyModelPicker
                      model={sparkyModel}
                      availableModels={availableModels}
                      onChange={(m) => onChangeSparkyModel(m, true)}
                      placement="bottom"
                      align="right"
                      ariaLabel="Sparky Control Center model"
                    />
                  </div>
                )}
              </div>
            </div>

            <div ref={scrollRef} className="min-h-0 flex-1 space-y-3 overflow-y-auto p-4">
              {(!hasRealModels || brainSetupOpen) &&
                onOpenExternalUrl &&
                onConnectAndSwitchSparky && (
                  <SparkyBrainSetupWizard
                    initialPath={brainSetupPath}
                    currentModel={sparkyModel}
                    availableModels={availableModels}
                    compact={false}
                    canDismiss={hasRealModels}
                    onClose={() => onSetBrainSetup?.(false)}
                    onOpenExternalUrl={onOpenExternalUrl}
                    onConnectAndSwitch={onConnectAndSwitchSparky}
                    onSwitchModel={onChangeSparkyModel}
                    onOpenConnectors={onOpenConnectorsView}
                    onSpeakGuidance={onSpeakGuidance}
                  />
                )}
              {items.length === 0 ? (
                <div className="space-y-3 py-4">
                  <p className="text-[12.5px] leading-relaxed text-slate-300">
                    Ask Sparky for a live briefing across all your open chats, pending approvals,
                    and recent tool results without interrupting any running agent.
                  </p>
                  <div className="grid grid-cols-1 gap-2">
                    {BRIEFING_PROMPTS.map((q) => (
                      <button
                        key={q}
                        type="button"
                        disabled={!hasRealModels || sending}
                        onClick={() => void handleSend(q)}
                        className="flex items-center justify-between rounded-xl border border-white/[0.08] bg-[#121726]/80 px-3.5 py-2.5 text-left text-[12.5px] text-slate-200 transition hover:border-sky-400/40 hover:bg-[#171e31] disabled:opacity-50"
                      >
                        <span>{q}</span>
                        <ArrowRight className="h-3.5 w-3.5 shrink-0 text-slate-400" />
                      </button>
                    ))}
                  </div>
                </div>
              ) : (
                items.map((item) => {
                  if (item.kind === "user_message") {
                    return (
                      <div key={item.item_id} className="flex justify-end">
                        <div className="max-w-[88%] rounded-xl border border-sky-400/30 bg-sky-500/20 px-3.5 py-2 text-[13px] text-white">
                          {stripSparkyContext(item.text)}
                        </div>
                      </div>
                    );
                  }
                  if (item.kind === "assistant_text") {
                    return (
                      <div
                        key={item.item_id}
                        className="rounded-xl border border-white/[0.08] bg-[#121726]/90 p-3.5 text-[13px] text-[#ECEEF2]"
                      >
                        <MarkdownBlock text={item.text} />
                        {activeThreadId && !sparkyStreaming && item.text.trim() && (
                          <div className="mt-2.5 flex justify-end border-t border-white/[0.07] pt-2">
                            <button
                              type="button"
                              disabled={relayingId === item.item_id}
                              onClick={() => void handleRelay(item.item_id, item.text)}
                              className="inline-flex items-center gap-1 rounded-md border border-white/[0.1] bg-[#0b0e17] px-2.5 py-1 text-[11px] text-slate-300 transition hover:text-white disabled:opacity-50"
                            >
                              <ArrowRight className="h-3 w-3" />
                              <span>
                                {relayingId === item.item_id ? "Sending…" : "Send to active chat"}
                              </span>
                            </button>
                          </div>
                        )}
                      </div>
                    );
                  }
                  if (item.kind === "system_note") {
                    const isErr = /fail|error/i.test(item.text);
                    return (
                      <div
                        key={item.item_id}
                        className={`rounded-lg border px-3 py-1.5 font-mono text-[11px] ${
                          isErr
                            ? "border-rose-500/35 bg-rose-500/15 text-rose-200"
                            : "border-white/[0.07] bg-[#0b0e17] text-slate-300"
                        }`}
                      >
                        {item.text}
                      </div>
                    );
                  }
                  if (item.kind === "tool_call") {
                    return (
                      <div
                        key={item.item_id}
                        className="flex items-center justify-between gap-2 rounded-lg border border-white/[0.08] bg-[#0b0e17] px-3 py-1.5 font-mono text-[11px] text-slate-300"
                      >
                        <span className="truncate">{item.tool_name}</span>
                        <span
                          className={
                            !item.completed
                              ? "text-sky-300"
                              : item.is_error
                                ? "text-rose-300"
                                : "text-emerald-300"
                          }
                        >
                          {!item.completed ? "running…" : item.is_error ? "failed" : "done"}
                        </span>
                      </div>
                    );
                  }
                  return null;
                })
              )}
              {(sparkyStreaming || sending) && (
                <div className="flex items-center gap-2 text-[12px] text-sky-300">
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                  <span>
                    {isCheckingChats ? "Sparky is checking your chats…" : "Sparky is thinking…"}
                  </span>
                </div>
              )}
            </div>

            <div className="border-t border-white/[0.07] p-3">
              <div className="flex items-end gap-2 rounded-xl border border-white/[0.1] bg-[#070910]/90 p-2.5">
                <textarea
                  rows={2}
                  value={draft}
                  onChange={(e) => setDraft(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" && !e.shiftKey) {
                      e.preventDefault();
                      void handleSend();
                    }
                  }}
                  placeholder={
                    hasRealModels
                      ? "Ask Sparky for a briefing or status check across all chats…"
                      : "Connect a model in Connectors to brief with Sparky"
                  }
                  disabled={!hasRealModels}
                  className="max-h-28 min-h-[40px] flex-1 resize-none bg-transparent text-[13px] text-white outline-none placeholder:text-slate-500"
                />
                {sparkyStreaming || sending ? (
                  <button
                    type="button"
                    onClick={() => {
                      setSending(false);
                      if (sparkyThread?.summary.thread_id && sparkyThread.active_turn_id) {
                        void onCancelSparkyTurn(
                          sparkyThread.summary.thread_id,
                          sparkyThread.active_turn_id,
                        );
                      }
                    }}
                    title="Stop Sparky"
                    className="flex h-9 w-9 shrink-0 items-center justify-center rounded-lg bg-rose-500/25 text-rose-200 transition hover:bg-rose-500/35"
                  >
                    <Square className="h-3.5 w-3.5" />
                  </button>
                ) : (
                  <button
                    type="button"
                    disabled={!draft.trim() || sending || !hasRealModels}
                    onClick={() => void handleSend()}
                    title={`Ask Sparky (${sparkyModel || "default"})`}
                    className="flex h-9 w-9 shrink-0 items-center justify-center rounded-lg bg-sky-500 text-white transition hover:bg-sky-400 disabled:cursor-not-allowed disabled:opacity-40"
                  >
                    <Send className="h-3.5 w-3.5" />
                  </button>
                )}
              </div>
            </div>
          </section>
          )}
        </div>
      </div>
    </div>
  );
}
