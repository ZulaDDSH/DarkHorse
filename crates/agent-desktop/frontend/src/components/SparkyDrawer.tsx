import { useEffect, useRef, useState } from "react";
import {
  AlertTriangle,
  ArrowRight,
  Check,
  Eye,
  EyeOff,
  FileText,
  FolderGit2,
  Loader2,
  MessageSquare,
  Mic,
  MicOff,
  PhoneCall,
  Radar,
  RotateCcw,
  Send,
  ShieldAlert,
  SlidersHorizontal,
  Sparkles,
  Square,
  Volume2,
  VolumeX,
  X,
} from "lucide-react";
import { MarkdownBlock } from "./MarkdownBlock";
import { SparkyAvatar } from "./SparkyAvatar";
import { SparkyVoiceOrb } from "./SparkyVoiceOrb";
import type { LiveCallState } from "../lib/sparkyLiveClient";
import {
  SparkyBrainSetupWizard,
  type SparkyConnectPresetInput,
} from "./SparkyBrainSetupWizard";
import type { SparkyBrainSetupPath } from "../lib/sparkyBrainSetup";
import {
  SPARKY_CONTEXT_OPEN,
  stripSparkyContext,
  type FinishedThreadBriefing,
  type MonitoredThreadEntry,
  type SparkyRadarSummary,
} from "../lib/sparkyMonitor";
import type {
  AntigravitySessionSummary,
  LocalVoicePackProgress,
  SparkyInboxEntry,
  SparkyPersonaFile,
  SparkyVoicePreferences,
  SparkyVoiceStatus,
  VoiceDescriptor,
} from "../lib/sparkyVoice";
import type { ApprovalDecision, ThreadView } from "../lib/types";

type SparkyTab = "radar" | "ask" | "mind";

interface SparkyDrawerProps {
  open: boolean;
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
  onDismissError?: (threadId: string, updatedAt: string) => void;
  onDismissAllErrors?: () => void;
  onResolveApproval: (approvalId: string, decision: ApprovalDecision) => Promise<void>;
  onSendSparkyPrompt: (prompt: string) => Promise<void>;
  onCancelSparkyTurn: (threadId: string, turnId: string) => Promise<void>;
  onSendToActiveChat: (message: string) => Promise<void>;
  worktreeSummary?: {
    total: number;
    mergedClean: number;
    dirty: number;
    prunable: number;
  };
  onOpenWorktreeLogger?: () => void;
  onOpenControlCenter?: () => void;
  onOpenSparkySettings?: () => void;
  onAddProjectLocation?: () => void;
  projectLocationCount?: number;
  recentFinishedBriefings?: FinishedThreadBriefing[];
  onDismissFinishedBriefing?: (threadId: string) => void;
  onNewSparkyChat?: () => void;
  onSpeakMessage?: (text: string) => void;
  liveCallActive?: boolean;
  liveCallState?: LiveCallState;
  liveCallEngineLabel?: string;
  liveCallVoiceLabel?: string;
  liveInputLevel?: number;
  liveOutputLevel?: number;
  liveMicMuted?: boolean;
  liveTranscripts?: Array<{ id: string; role: "user" | "assistant"; text: string }>;
  liveToolProgress?: Array<{
    id: string;
    name: string;
    status: "running" | "done" | "error";
    summary: string;
  }>;
  onToggleLiveCall?: () => void;
  onToggleLiveMicMute?: () => void;
  voicePrefs?: SparkyVoicePreferences;
  availableVoices?: VoiceDescriptor[];
  voiceSpeaking?: boolean;
  voiceListening?: boolean;
  voiceInterimText?: string;
  voiceLevel?: number;
  voiceStatus?: SparkyVoiceStatus | null;
  voicePackInstalling?: boolean;
  voicePackProgress?: LocalVoicePackProgress | null;
  onInstallVoicePack?: () => void;
  onUpdateVoicePrefs?: (next: SparkyVoicePreferences) => void;
  onToggleListening?: () => void;
  onCancelListening?: () => void;
  onStopSpeaking?: () => void;
  onTestVoice?: () => void;
  antigravitySessions?: AntigravitySessionSummary[];
  inboxMessages?: SparkyInboxEntry[];
  personaFiles?: SparkyPersonaFile[];
  onSavePersonaFile?: (id: string, content: string) => Promise<void>;
  onResetPersonaFile?: (id: string) => Promise<void>;
  onClose: () => void;
}

function formatShortTime(iso: string): string {
  const diffMs = Math.max(0, Date.now() - new Date(iso).getTime());
  const mins = Math.floor(diffMs / 60_000);
  if (mins < 1) return "now";
  if (mins < 60) return `${mins}m`;
  const hrs = Math.floor(mins / 60);
  if (hrs < 24) return `${hrs}h`;
  return `${Math.floor(hrs / 24)}d`;
}

const QUICK_PROMPTS = [
  "Keep me on track — what should I focus on next?",
  "What needs my attention right now?",
  "Summarize what all active chats are doing",
  "Are any chats stuck or hitting errors?",
];

export function SparkyDrawer({
  open,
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
  onResetPosition,
  onJumpToThread,
  onDismissError,
  onDismissAllErrors,
  onResolveApproval,
  onSendSparkyPrompt,
  onCancelSparkyTurn,
  onSendToActiveChat,
  worktreeSummary,
  onOpenWorktreeLogger,
  onOpenControlCenter,
  onOpenSparkySettings,
  onAddProjectLocation,
  projectLocationCount = 0,
  recentFinishedBriefings = [],
  onDismissFinishedBriefing,
  onNewSparkyChat,
  onSpeakMessage,
  liveCallActive = false,
  liveCallState = "idle",
  liveCallEngineLabel = "Gemini Live",
  liveCallVoiceLabel = "Fenrir",
  liveInputLevel = 0,
  liveOutputLevel = 0,
  liveMicMuted = false,
  liveTranscripts = [],
  liveToolProgress = [],
  onToggleLiveCall,
  onToggleLiveMicMute,
  voicePrefs,
  availableVoices = [],
  voiceSpeaking = false,
  voiceListening = false,
  voiceInterimText = "",
  voiceLevel = 0,
  voiceStatus = null,
  voicePackInstalling = false,
  voicePackProgress = null,
  onInstallVoicePack,
  onUpdateVoicePrefs,
  onToggleListening,
  onCancelListening,
  onStopSpeaking,
  onTestVoice,
  antigravitySessions = [],
  inboxMessages = [],
  personaFiles = [],
  onSavePersonaFile,
  onResetPersonaFile,
  onClose,
}: SparkyDrawerProps) {
  const [tab, setTab] = useState<SparkyTab>("radar");
  useEffect(() => {
    if (brainSetupOpen || liveCallActive) setTab("ask");
  }, [brainSetupOpen, liveCallActive]);
  const [voiceSettingsOpen, setVoiceSettingsOpen] = useState(false);
  const [showIdleChats, setShowIdleChats] = useState(false);
  const [showAllExternal, setShowAllExternal] = useState(false);
  const [selectedPersonaId, setSelectedPersonaId] = useState<string>("soul");
  const [mindEditMode, setMindEditMode] = useState(false);
  const [personaDraft, setPersonaDraft] = useState<string>("");
  const [savingPersona, setSavingPersona] = useState(false);
  const [draft, setDraft] = useState("");
  const [sending, setSending] = useState(false);
  const [relayingId, setRelayingId] = useState<string | null>(null);
  const [resolvingId, setResolvingId] = useState<string | null>(null);
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const inputRef = useRef<HTMLTextAreaElement | null>(null);

  const sparkyStreaming = Boolean(sparkyThread?.active_turn_id);
  const items = sparkyThread?.items ?? [];
  const lastUserItem = [...items].reverse().find((it) => it.kind === "user_message");
  const isCheckingChats = Boolean(
    lastUserItem &&
      lastUserItem.kind === "user_message" &&
      lastUserItem.text.trimStart().startsWith(SPARKY_CONTEXT_OPEN),
  );

  useEffect(() => {
    if (open && tab === "ask") {
      setTimeout(() => inputRef.current?.focus(), 40);
    }
  }, [open, tab]);

  const lastTranscriptText = liveTranscripts[liveTranscripts.length - 1]?.text ?? "";
  useEffect(() => {
    if (!open || tab !== "ask" || !scrollRef.current) return;
    if (brainSetupOpen || (!hasRealModels && items.length === 0 && !liveCallActive)) {
      scrollRef.current.scrollTop = 0;
      return;
    }
    scrollRef.current.scrollTop = scrollRef.current.scrollHeight;
  }, [
    open,
    tab,
    items.length,
    liveTranscripts.length,
    lastTranscriptText,
    liveCallActive,
    sparkyStreaming,
    brainSetupOpen,
    hasRealModels,
  ]);

  const activePersonaFile =
    personaFiles.find((f) => f.id === selectedPersonaId) ?? personaFiles[0] ?? null;

  useEffect(() => {
    if (activePersonaFile) {
      setPersonaDraft(activePersonaFile.content);
    }
  }, [activePersonaFile?.id, activePersonaFile?.content]);

  if (!open) return null;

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
      await onSendToActiveChat(`[From Sparky]\n${text.trim()}`);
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

  const renderEntryCard = (entry: MonitoredThreadEntry) => {
    const isCurrent = entry.threadId === activeThreadId;
    const stateBadge =
      entry.state === "approval" ? (
        <span className="inline-flex items-center gap-1 rounded-full bg-amber-500/15 px-2 py-0.5 text-[11px] font-medium text-amber-300">
          <ShieldAlert className="h-3 w-3" />
          Approval
        </span>
      ) : entry.state === "error" ? (
        <span className="inline-flex items-center gap-1 rounded-full bg-rose-500/15 px-2 py-0.5 text-[11px] font-medium text-rose-300">
          <AlertTriangle className="h-3 w-3" />
          Error
        </span>
      ) : entry.state === "running" ? (
        <span className="inline-flex items-center gap-1 rounded-full bg-sky-500/15 px-2 py-0.5 text-[11px] font-medium text-sky-300">
          <Loader2 className="h-3 w-3 animate-spin" />
          Running
        </span>
      ) : (
        <span className="inline-flex items-center gap-1 rounded-full bg-[#262A32] px-2 py-0.5 text-[11px] text-[#9AA2B1]">
          Idle
        </span>
      );

    return (
      <div
        key={entry.threadId}
        className={`rounded-xl border p-2.5 transition ${
          entry.state === "approval"
            ? "border-amber-500/35 bg-amber-500/[0.05]"
            : entry.state === "error"
              ? "border-rose-500/35 bg-rose-500/[0.05]"
              : isCurrent
                ? "border-sky-500/35 bg-[#202329]"
                : "border-[#2D313A] bg-[#1C1F26] hover:border-[#3D4350]"
        }`}
      >
        <div className="flex items-start justify-between gap-2">
          <button
            type="button"
            onClick={() => onJumpToThread(entry.threadId)}
            className="min-w-0 flex-1 text-left"
          >
            <div className="flex items-center gap-1.5">
              <span className="truncate text-[13px] font-medium text-[#ECEEF2]">
                {entry.title}
              </span>
              {isCurrent && (
                <span className="shrink-0 rounded bg-sky-500/15 px-1.5 py-0.5 text-[10px] font-medium text-sky-300">
                  Open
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
            <p className="mt-0.5 line-clamp-2 text-[12px] text-[#9AA2B1]">
              {entry.detail}
            </p>
          </button>
          <div className="flex shrink-0 flex-col items-end gap-1">
            {stateBadge}
            <span className="font-mono text-[11px] text-[#687080]">
              {formatShortTime(entry.updatedAt)}
            </span>
          </div>
        </div>

        {entry.pendingApproval && (
          <div className="mt-2 flex items-center gap-1.5 border-t border-amber-500/20 pt-2">
            <button
              type="button"
              disabled={resolvingId === entry.pendingApproval.request.id}
              onClick={() =>
                void handleApprovalClick(entry.pendingApproval!.request.id, {
                  decision: "approve_once",
                })
              }
              className="inline-flex items-center gap-1 rounded-lg bg-emerald-500/20 px-2.5 py-1 text-[11px] font-medium text-emerald-200 transition hover:bg-emerald-500/30 disabled:opacity-50"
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
                  reason: "Denied via Sparky",
                })
              }
              className="inline-flex items-center gap-1 rounded-lg bg-rose-500/20 px-2.5 py-1 text-[11px] font-medium text-rose-200 transition hover:bg-rose-500/30 disabled:opacity-50"
            >
              <X className="h-3 w-3" />
              Deny
            </button>
            <button
              type="button"
              onClick={() => onJumpToThread(entry.threadId)}
              className="ml-auto inline-flex items-center gap-1 rounded-lg border border-[#2D313A] bg-[#202329] px-2 py-1 text-[11px] text-[#9AA2B1] transition hover:text-[#ECEEF2]"
            >
              Open
              <ArrowRight className="h-3 w-3" />
            </button>
          </div>
        )}
        {entry.state === "error" && !entry.pendingApproval && (
          <div className="mt-2 flex items-center gap-1.5 border-t border-rose-500/20 pt-2">
            {onDismissError && (
              <button
                type="button"
                onClick={() => onDismissError(entry.threadId, entry.updatedAt)}
                className="inline-flex items-center gap-1 rounded-lg border border-rose-500/35 bg-rose-500/15 px-2.5 py-1 text-[11px] font-medium text-rose-200 transition hover:bg-rose-500/25"
              >
                <X className="h-3 w-3" />
                Dismiss
              </button>
            )}
            <button
              type="button"
              onClick={() => onJumpToThread(entry.threadId)}
              className="ml-auto inline-flex items-center gap-1 rounded-lg border border-[#2D313A] bg-[#202329] px-2 py-1 text-[11px] text-[#9AA2B1] transition hover:text-[#ECEEF2]"
            >
              Open
              <ArrowRight className="h-3 w-3" />
            </button>
          </div>
        )}
      </div>
    );
  };

  return (
    <aside className="flex h-full w-[380px] shrink-0 flex-col border-l border-[#2D313A] bg-[#16181D]">
      <div className="flex items-center justify-between gap-2 border-b border-[#2D313A] px-3 py-2.5">
        <div className="flex min-w-0 items-center gap-2.5">
          <div className="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl border border-[#2D313A] bg-[#1F232B]">
            <SparkyAvatar mood={radar.mood} className="h-9 w-9" enableGlow={false} trackCursor />
          </div>
          <div className="min-w-0">
            <div className="flex items-center gap-1.5">
              <span className="text-[14px] font-semibold text-[#ECEEF2]">Sparky</span>
              <span className="rounded-full bg-sky-500/15 px-1.5 py-0.5 text-[10px] font-medium text-sky-300">
                Monitor
              </span>
            </div>
            <div className="truncate text-[11px] text-[#9AA2B1]">{radar.statusLine}</div>
          </div>
        </div>

        <div className="flex items-center gap-1">
          {onToggleLiveCall && !liveCallActive && (
            <button
              type="button"
              onClick={() => {
                setTab("ask");
                onToggleLiveCall();
              }}
              title="Start Live Voice Call with Sparky"
              className="inline-flex items-center gap-1 rounded-md bg-emerald-500/20 px-2 py-1 text-[11px] font-semibold text-emerald-200 transition hover:bg-emerald-500/30"
            >
              <PhoneCall className="h-3.5 w-3.5" />
              <span>Live</span>
            </button>
          )}
          {voiceSpeaking && onStopSpeaking && (
            <button
              type="button"
              onClick={onStopSpeaking}
              title="Stop Sparky speaking"
              className="rounded-md bg-rose-500/20 p-1.5 text-rose-300 transition hover:bg-rose-500/30"
            >
              <Square className="h-3.5 w-3.5" />
            </button>
          )}
          {voicePrefs && onUpdateVoicePrefs && (
            <button
              type="button"
              onClick={() => onUpdateVoicePrefs({ ...voicePrefs, muted: !voicePrefs.muted })}
              title={voicePrefs.muted ? "Unmute Sparky voice" : "Mute Sparky voice"}
              className={`rounded-md p-1.5 transition ${
                voicePrefs.muted
                  ? "text-rose-300 hover:bg-[#262A32]"
                  : "text-emerald-300 hover:bg-[#262A32]"
              }`}
            >
              {voicePrefs.muted ? (
                <VolumeX className="h-3.5 w-3.5" />
              ) : (
                <Volume2 className="h-3.5 w-3.5" />
              )}
            </button>
          )}
          {voicePrefs && onUpdateVoicePrefs && (
            <button
              type="button"
              onClick={() => setVoiceSettingsOpen((v) => !v)}
              title="Sparky Voice Settings"
              className={`rounded-md p-1.5 transition ${
                voiceSettingsOpen
                  ? "bg-[#262A32] text-sky-300"
                  : "text-[#9AA2B1] hover:bg-[#262A32] hover:text-[#ECEEF2]"
              }`}
            >
              <SlidersHorizontal className="h-3.5 w-3.5" />
            </button>
          )}
          <button
            type="button"
            onClick={onToggleFloating}
            title={floatingVisible ? "Hide floating Sparky" : "Show floating Sparky"}
            className={`rounded-md p-1.5 transition ${
              floatingVisible
                ? "text-sky-300 hover:bg-[#262A32]"
                : "text-[#9AA2B1] hover:bg-[#262A32] hover:text-[#ECEEF2]"
            }`}
          >
            {floatingVisible ? <Eye className="h-3.5 w-3.5" /> : <EyeOff className="h-3.5 w-3.5" />}
          </button>
          {floatingVisible && (
            <button
              type="button"
              onClick={onResetPosition}
              title="Reset floating Sparky position"
              className="rounded-md p-1.5 text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
            >
              <RotateCcw className="h-3.5 w-3.5" />
            </button>
          )}
          <button
            type="button"
            onClick={onClose}
            title="Close Sparky panel"
            className="rounded-md p-1.5 text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
          >
            <X className="h-4 w-4" />
          </button>
        </div>
      </div>

      {voiceSettingsOpen && voicePrefs && onUpdateVoicePrefs && (
        <div className="space-y-2.5 border-b border-[#2D313A] bg-[#14161C] px-3 py-2.5 text-[12px]">
          <div className="flex items-center justify-between">
            <span className="font-semibold text-[#ECEEF2]">Sparky Voice & Mode</span>
            {onOpenSparkySettings ? (
              <button
                type="button"
                onClick={onOpenSparkySettings}
                className="rounded-md border border-sky-500/30 bg-sky-500/10 px-2 py-0.5 text-[10.5px] font-medium text-sky-200 transition hover:bg-sky-500/20"
              >
                Full Settings →
              </button>
            ) : (
              <span className="font-mono text-[10px] text-[#9AA2B1]">
                Push-to-talk: {voicePrefs.push_to_talk_hotkey || "Alt+V"}
              </span>
            )}
          </div>
          <div className="grid grid-cols-2 gap-1.5">
            <button
              type="button"
              onClick={() =>
                onUpdateVoicePrefs({ ...voicePrefs, response_mode: "talk", muted: false })
              }
              className={`inline-flex items-center justify-center gap-1 rounded-lg border py-1.5 text-[11px] font-medium transition ${
                voicePrefs.response_mode === "talk"
                  ? "border-sky-500/50 bg-sky-500/20 text-sky-100"
                  : "border-[#2D313A] bg-[#1C1F26] text-[#9AA2B1] hover:text-[#ECEEF2]"
              }`}
            >
              <Volume2 className="h-3 w-3" />
              <span>Talk Mode</span>
            </button>
            <button
              type="button"
              onClick={() => onUpdateVoicePrefs({ ...voicePrefs, response_mode: "chat" })}
              className={`inline-flex items-center justify-center gap-1 rounded-lg border py-1.5 text-[11px] font-medium transition ${
                voicePrefs.response_mode === "chat"
                  ? "border-emerald-500/50 bg-emerald-500/20 text-emerald-100"
                  : "border-[#2D313A] bg-[#1C1F26] text-[#9AA2B1] hover:text-[#ECEEF2]"
              }`}
            >
              <MessageSquare className="h-3 w-3" />
              <span>Chat Mode</span>
            </button>
          </div>
          <div className="space-y-1">
            <label className="block text-[11px] text-[#9AA2B1]">Voice</label>
            <select
              value={voicePrefs.voice_id}
              onChange={(e) => onUpdateVoicePrefs({ ...voicePrefs, voice_id: e.target.value })}
              className="w-full rounded-lg border border-[#2D313A] bg-[#1C1F26] px-2 py-1.5 text-[12px] text-[#ECEEF2] outline-none"
            >
              {availableVoices.map((v) => (
                <option key={v.id} value={v.id}>
                  {v.name} ({v.locale})
                </option>
              ))}
            </select>
          </div>
          <div className="space-y-1">
            <div className="flex items-center justify-between text-[11px] text-[#9AA2B1]">
              <span>Speech Speed</span>
              <span className="font-mono text-[#ECEEF2]">
                {((100 + voicePrefs.rate_percent) / 100).toFixed(2)}x
              </span>
            </div>
            <input
              type="range"
              min={-25}
              max={50}
              step={5}
              value={voicePrefs.rate_percent}
              onChange={(e) =>
                onUpdateVoicePrefs({ ...voicePrefs, rate_percent: Number(e.target.value) })
              }
              className="w-full accent-sky-400"
            />
          </div>
          <label className="flex cursor-pointer items-center justify-between gap-2 text-[11.5px] text-[#D5DAE3]">
            <span>Speak proactive alerts</span>
            <input
              type="checkbox"
              checked={voicePrefs.speak_proactive_alerts}
              onChange={(e) =>
                onUpdateVoicePrefs({ ...voicePrefs, speak_proactive_alerts: e.target.checked })
              }
              className="h-3.5 w-3.5 accent-sky-400"
            />
          </label>
          <label className="flex cursor-pointer items-center justify-between gap-2 text-[11.5px] text-[#D5DAE3]">
            <span>Voice Conversation Mode (auto-listen)</span>
            <input
              type="checkbox"
              checked={voicePrefs.conversation_mode}
              onChange={(e) =>
                onUpdateVoicePrefs({ ...voicePrefs, conversation_mode: e.target.checked })
              }
              className="h-3.5 w-3.5 accent-sky-400"
            />
          </label>
          {voiceStatus && (
            <div className="space-y-1.5 rounded-lg border border-[#2D313A] bg-[#141518] px-2.5 py-2 text-[10.5px] text-[#9AA2B1]">
              <div className="flex items-center justify-between">
                <span className="font-medium text-[#ECEEF2]">100% Local Isolated Engine</span>
                <span
                  className={`rounded-full px-1.5 py-0.5 text-[9.5px] font-semibold ${
                    voiceStatus.installed
                      ? "bg-emerald-500/20 text-emerald-300"
                      : "bg-amber-500/20 text-amber-300"
                  }`}
                >
                  {voiceStatus.installed ? "Offline Ready" : "Setup Needed"}
                </span>
              </div>
              <div>
                <span className="text-[#687080]">TTS:</span>{" "}
                <span className={voiceStatus.tts_installed ? "text-sky-300" : "text-amber-300"}>
                  {voiceStatus.tts_label}
                </span>
              </div>
              <div>
                <span className="text-[#687080]">STT:</span>{" "}
                <span className={voiceStatus.stt_installed ? "text-emerald-300" : "text-amber-300"}>
                  {voiceStatus.stt_label}
                </span>
              </div>
              {!voiceStatus.installed && onInstallVoicePack && (
                <div className="pt-1">
                  <button
                    type="button"
                    disabled={voicePackInstalling}
                    onClick={onInstallVoicePack}
                    className="w-full rounded-lg bg-sky-500 py-1.5 text-[11px] font-semibold text-white transition hover:bg-sky-400 disabled:opacity-60"
                  >
                    {voicePackInstalling
                      ? `${voicePackProgress?.percent ?? 0}% — ${voicePackProgress?.message || "Downloading Local Voice Pack..."}`
                      : "Install Local Voice Pack (~495 MB, $0 Offline)"}
                  </button>
                  {voicePackInstalling && (
                    <div className="mt-1.5 h-1.5 w-full overflow-hidden rounded-full bg-black/40">
                      <div
                        className="h-full rounded-full bg-sky-400 transition-all duration-150"
                        style={{ width: `${Math.max(4, voicePackProgress?.percent ?? 4)}%` }}
                      />
                    </div>
                  )}
                </div>
              )}
            </div>
          )}
          <div className="flex items-center gap-1.5">
            {onTestVoice && (
              <button
                type="button"
                onClick={onTestVoice}
                className="flex-1 rounded-lg border border-sky-500/35 bg-sky-500/15 py-1.5 text-[11.5px] font-medium text-sky-200 transition hover:bg-sky-500/25"
              >
                Test Voice
              </button>
            )}
            {onToggleListening && (
              <button
                type="button"
                onClick={onToggleListening}
                className={`flex-1 rounded-lg border py-1.5 text-[11.5px] font-medium transition ${
                  voiceListening
                    ? "border-emerald-400/50 bg-emerald-500/25 text-emerald-100"
                    : "border-emerald-500/35 bg-emerald-500/15 text-emerald-200 hover:bg-emerald-500/25"
                }`}
              >
                {voiceListening ? "Stop & Send" : "Test Mic"}
              </button>
            )}
          </div>
        </div>
      )}

      <div className="flex items-center gap-1 border-b border-[#2D313A] bg-[#141518] px-3 py-1.5">
        <button
          type="button"
          onClick={() => setTab("radar")}
          className={`inline-flex flex-1 items-center justify-center gap-1.5 rounded-lg px-2.5 py-1.5 text-[12px] font-medium transition ${
            tab === "radar"
              ? "bg-[#262A32] text-[#ECEEF2]"
              : "text-[#9AA2B1] hover:bg-[#202329] hover:text-[#ECEEF2]"
          }`}
        >
          <Radar className="h-3.5 w-3.5" />
          <span>Live Radar</span>
          {radar.totalChats > 0 && (
            <span className="rounded-full bg-[#191B1F] px-1.5 py-0.5 font-mono text-[10px] text-[#9AA2B1]">
              {radar.totalChats}
            </span>
          )}
        </button>
        <button
          type="button"
          onClick={() => setTab("ask")}
          className={`inline-flex flex-1 items-center justify-center gap-1.5 rounded-lg px-2 py-1.5 text-[12px] font-medium transition ${
            tab === "ask"
              ? "bg-[#262A32] text-[#ECEEF2]"
              : "text-[#9AA2B1] hover:bg-[#202329] hover:text-[#ECEEF2]"
          }`}
        >
          <Sparkles className="h-3.5 w-3.5" />
          <span>Ask</span>
        </button>
        <button
          type="button"
          onClick={() => setTab("mind")}
          className={`inline-flex flex-1 items-center justify-center gap-1.5 rounded-lg px-2 py-1.5 text-[12px] font-medium transition ${
            tab === "mind"
              ? "bg-[#262A32] text-amber-200"
              : "text-[#9AA2B1] hover:bg-[#202329] hover:text-[#ECEEF2]"
          }`}
        >
          <FileText className="h-3.5 w-3.5" />
          <span>Mind (.md)</span>
        </button>
      </div>

      {tab === "radar" ? (
        <div className="min-h-0 flex-1 space-y-2.5 overflow-y-auto p-3">
          <div className="grid grid-cols-3 gap-2 text-center">
            <div className="rounded-lg border border-[#2D313A] bg-[#191B1F] px-2 py-1.5">
              <div className="font-mono text-[14px] font-semibold text-sky-300">
                {radar.runningCount}
              </div>
              <div className="text-[11px] text-[#9AA2B1]">Running</div>
            </div>
            <div className="rounded-lg border border-[#2D313A] bg-[#191B1F] px-2 py-1.5">
              <div className="font-mono text-[14px] font-semibold text-amber-300">
                {radar.approvalCount}
              </div>
              <div className="text-[11px] text-[#9AA2B1]">Approvals</div>
            </div>
            <div className="rounded-lg border border-[#2D313A] bg-[#191B1F] px-2 py-1.5">
              <div className="font-mono text-[14px] font-semibold text-rose-300">
                {radar.errorCount}
              </div>
              <div className="flex items-center justify-center gap-1 text-[11px] text-[#9AA2B1]">
                <span>Errors</span>
                {radar.errorCount > 0 && onDismissAllErrors && (
                  <button
                    type="button"
                    onClick={onDismissAllErrors}
                    title="Dismiss all current error alerts"
                    className="rounded bg-rose-500/20 px-1 py-0.5 text-[9.5px] font-medium text-rose-200 hover:bg-rose-500/35"
                  >
                    Clear
                  </button>
                )}
              </div>
            </div>
          </div>

          {(onOpenControlCenter ||
            (worktreeSummary &&
              (worktreeSummary.mergedClean > 0 ||
                worktreeSummary.dirty > 0 ||
                worktreeSummary.prunable > 0))) && (
            <div className="space-y-2">
              {worktreeSummary &&
                (worktreeSummary.mergedClean > 0 ||
                  worktreeSummary.dirty > 0 ||
                  worktreeSummary.prunable > 0) &&
                onOpenWorktreeLogger && (
                  <button
                    type="button"
                    onClick={onOpenWorktreeLogger}
                    className="flex w-full items-center justify-between gap-2 rounded-xl border border-amber-500/35 bg-amber-500/10 px-3 py-2 text-left transition hover:bg-amber-500/15"
                  >
                    <div className="flex min-w-0 items-center gap-2">
                      <FolderGit2 className="h-4 w-4 shrink-0 text-amber-300" />
                      <div className="min-w-0">
                        <div className="text-[12px] font-medium text-amber-200">
                          Worktree Cleanup Available
                        </div>
                        <div className="truncate text-[11px] text-amber-300/80">
                          {[
                            worktreeSummary.mergedClean > 0
                              ? `${worktreeSummary.mergedClean} merged`
                              : null,
                            worktreeSummary.dirty > 0 ? `${worktreeSummary.dirty} dirty` : null,
                            worktreeSummary.prunable > 0
                              ? `${worktreeSummary.prunable} stale`
                              : null,
                          ]
                            .filter(Boolean)
                            .join(" · ")}
                        </div>
                      </div>
                    </div>
                    <ArrowRight className="h-3.5 w-3.5 shrink-0 text-amber-300" />
                  </button>
                )}
              {onOpenControlCenter && (
                <button
                  type="button"
                  onClick={onOpenControlCenter}
                  className="flex w-full items-center justify-between rounded-xl border border-sky-500/30 bg-sky-500/10 px-3 py-2 text-[12px] font-medium text-sky-200 transition hover:bg-sky-500/15"
                >
                  <span className="inline-flex items-center gap-2">
                    <Sparkles className="h-3.5 w-3.5 text-sky-300" />
                    <span>Open Sparky Master Control</span>
                  </span>
                  <ArrowRight className="h-3.5 w-3.5 text-sky-300" />
                </button>
              )}
            </div>
          )}

          {onAddProjectLocation && (
            <button
              type="button"
              onClick={onAddProjectLocation}
              className="flex w-full items-center justify-between rounded-xl border border-[#2D313A] bg-[#191B1F] px-3 py-2 text-[12px] text-[#DCE4F0] transition hover:border-sky-500/40 hover:bg-[#1F232B]"
            >
              <span className="inline-flex items-center gap-2">
                <FolderGit2 className="h-3.5 w-3.5 text-emerald-400" />
                <span>
                  {projectLocationCount > 0
                    ? `Project Locations (${projectLocationCount}) — Add Folder`
                    : "Add Project Location for Chats"}
                </span>
              </span>
              <ArrowRight className="h-3.5 w-3.5 text-[#9AA2B1]" />
            </button>
          )}

          {recentFinishedBriefings.length > 0 && (
            <div className="space-y-2">
              <div className="px-0.5 text-[11px] font-semibold uppercase tracking-wider text-emerald-300">
                Recently Finished ({recentFinishedBriefings.length})
              </div>
              {recentFinishedBriefings.map((brief) => (
                <div
                  key={`finished-${brief.threadId}-${brief.finishedAt}`}
                  className="space-y-1.5 rounded-xl border border-emerald-500/30 bg-emerald-500/[0.06] p-2.5"
                >
                  <div className="flex items-start justify-between gap-2">
                    <div className="min-w-0">
                      <div className="flex items-center gap-1.5">
                        <span className="rounded bg-emerald-500/20 px-1.5 py-0.5 text-[9.5px] font-semibold text-emerald-200">
                          Done
                        </span>
                        <span className="truncate text-[12px] font-semibold text-[#ECEEF2]">
                          {brief.title}
                        </span>
                      </div>
                      <p className="mt-1 text-[11.5px] leading-snug text-[#D6DCE8]">
                        {brief.summary}
                      </p>
                    </div>
                    {onDismissFinishedBriefing && (
                      <button
                        type="button"
                        onClick={() => onDismissFinishedBriefing(brief.threadId)}
                        title="Dismiss"
                        className="shrink-0 rounded p-0.5 text-[#8E96A5] hover:bg-white/10 hover:text-white"
                      >
                        <X className="h-3 w-3" />
                      </button>
                    )}
                  </div>
                  {brief.nextSteps.length > 0 && (
                    <div className="rounded-lg border border-white/[0.06] bg-[#14161C]/80 px-2.5 py-1.5 text-[11px] text-[#B8C1D1]">
                      <div className="mb-0.5 text-[10px] font-semibold uppercase tracking-wide text-sky-300">
                        Possible Next Steps
                      </div>
                      <ul className="list-disc space-y-0.5 pl-3.5">
                        {brief.nextSteps.map((step) => (
                          <li key={step}>{step}</li>
                        ))}
                      </ul>
                    </div>
                  )}
                  <div className="flex items-center gap-1.5 pt-0.5">
                    <button
                      type="button"
                      onClick={() => onJumpToThread(brief.threadId)}
                      className="rounded-md border border-[#2D313A] bg-[#202329] px-2 py-1 text-[10.5px] font-medium text-[#ECEEF2] transition hover:border-sky-500/40"
                    >
                      Open Chat
                    </button>
                    <button
                      type="button"
                      disabled={!hasRealModels || sending}
                      onClick={() => {
                        setTab("ask");
                        void handleSend(
                          `Summarize what finished in "${brief.title}" and recommend the best next steps. Summary: ${brief.summary}`,
                        );
                      }}
                      className="rounded-md border border-emerald-500/35 bg-emerald-500/15 px-2 py-1 text-[10.5px] font-medium text-emerald-200 transition hover:bg-emerald-500/25 disabled:opacity-50"
                    >
                      Discuss Next Steps
                    </button>
                  </div>
                </div>
              ))}
            </div>
          )}

          {voicePrefs?.monitor_external_agents && antigravitySessions.length > 0 && (
            <div className="space-y-1.5">
              <div className="flex items-center justify-between px-0.5 text-[11px] font-semibold uppercase tracking-wider text-violet-300">
                <span>External Agents</span>
                <span className="font-mono text-[10px] text-[#9AA2B1]">
                  {antigravitySessions.length}
                </span>
              </div>
              {(showAllExternal ? antigravitySessions : antigravitySessions.slice(0, 4)).map(
                (session) => (
                  <div
                    key={`${session.source ?? "Antigravity"}-${session.conversation_id}`}
                    className={`flex items-center justify-between gap-2 rounded-lg border px-2.5 py-2 transition ${
                      session.status === "stalled"
                        ? "border-amber-500/35 bg-amber-500/[0.06]"
                        : session.status === "active"
                          ? "border-violet-500/35 bg-violet-500/[0.06]"
                          : "border-[#2D313A] bg-[#1C1F26]"
                    }`}
                  >
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center gap-1.5">
                        <span className="shrink-0 rounded bg-violet-500/20 px-1.5 py-0.5 text-[9.5px] font-semibold text-violet-200">
                          {session.source || "Antigravity"}
                        </span>
                        <span className="truncate text-[12px] font-medium text-[#ECEEF2]">
                          {session.title}
                        </span>
                      </div>
                    </div>
                    <div className="flex shrink-0 items-center gap-1.5">
                      <span
                        className={`rounded-full px-1.5 py-0.5 text-[10px] font-medium capitalize ${
                          session.status === "active"
                            ? "bg-sky-500/15 text-sky-300"
                            : session.status === "stalled"
                              ? "bg-amber-500/15 text-amber-300"
                              : session.status === "finished"
                                ? "bg-emerald-500/15 text-emerald-300"
                                : "bg-[#262A32] text-[#9AA2B1]"
                        }`}
                      >
                        {session.status}
                      </span>
                      <button
                        type="button"
                        disabled={!hasRealModels || sending}
                        onClick={() => {
                          setTab("ask");
                          void handleSend(
                            `Give me a quick update on ${session.source || "external"} session "${session.title}" (${session.status}): ${session.last_event_summary}`,
                          );
                        }}
                        className="rounded-md border border-[#2D313A] bg-[#202329] px-1.5 py-0.5 text-[10.5px] text-[#C5CBD6] transition hover:text-[#ECEEF2] disabled:opacity-50"
                      >
                        Ask
                      </button>
                    </div>
                  </div>
                ),
              )}
              {antigravitySessions.length > 4 && (
                <button
                  type="button"
                  onClick={() => setShowAllExternal((v) => !v)}
                  className="w-full rounded-lg border border-[#2D313A] bg-[#191B1F] py-1 text-[11px] text-[#9AA2B1] hover:text-[#ECEEF2]"
                >
                  {showAllExternal
                    ? "Show fewer external sessions"
                    : `Show all ${antigravitySessions.length} external sessions`}
                </button>
              )}
            </div>
          )}

          {inboxMessages.length > 0 && (
            <div className="space-y-1.5">
              <div className="px-0.5 text-[11px] font-semibold uppercase tracking-wider text-sky-300">
                Recent Voice Inbox
              </div>
              {inboxMessages.slice(0, 4).map((msg) => (
                <div
                  key={msg.id}
                  className="rounded-lg border border-sky-500/25 bg-sky-500/[0.06] px-2.5 py-2 text-[11.5px] text-[#DCE4F0]"
                >
                  <div className="flex items-center justify-between gap-2 text-[10px] text-sky-300">
                    <span className="font-semibold uppercase">
                      {msg.source}
                      {msg.title ? ` · ${msg.title}` : ""}
                    </span>
                    <span>{formatShortTime(msg.created_at)}</span>
                  </div>
                  <div className="mt-0.5 leading-snug">{msg.message}</div>
                </div>
              ))}
            </div>
          )}

          {(() => {
            const activeEntries = radar.entries.filter((e) => e.state !== "idle");
            const idleEntries = radar.entries.filter(
              (e) => e.state === "idle" && e.title.toLowerCase() !== "smoke thread",
            );
            return (
              <div className="space-y-2">
                {activeEntries.length > 0 ? (
                  <div className="space-y-1.5">
                    <div className="px-0.5 text-[11px] font-semibold uppercase tracking-wider text-sky-300">
                      Active & Attention ({activeEntries.length})
                    </div>
                    {activeEntries.map(renderEntryCard)}
                  </div>
                ) : (
                  <div className="rounded-xl border border-[#2D313A] bg-[#191B1F] px-3 py-2.5 text-[12px] text-[#9AA2B1]">
                    All DarkHorse chats are quiet right now.
                  </div>
                )}
                {idleEntries.length > 0 && (
                  <div className="space-y-1.5">
                    <button
                      type="button"
                      onClick={() => setShowIdleChats((v) => !v)}
                      className="flex w-full items-center justify-between rounded-lg border border-[#2D313A] bg-[#191B1F] px-2.5 py-1.5 text-[11.5px] text-[#9AA2B1] hover:text-[#ECEEF2]"
                    >
                      <span>Idle Chats ({idleEntries.length})</span>
                      <span>{showIdleChats ? "Hide" : "Show"}</span>
                    </button>
                    {showIdleChats && (
                      <div className="space-y-1.5">{idleEntries.map(renderEntryCard)}</div>
                    )}
                  </div>
                )}
              </div>
            );
          })()}
        </div>
      ) : tab === "mind" ? (
        <div className="flex min-h-0 flex-1 flex-col space-y-2.5 p-3">
          <div className="flex items-center gap-1.5">
            {personaFiles.map((file) => {
              const isSelected = activePersonaFile?.id === file.id;
              return (
                <button
                  key={file.id}
                  type="button"
                  onClick={() => setSelectedPersonaId(file.id)}
                  className={`flex-1 rounded-lg border px-2 py-1.5 font-mono text-[11px] font-medium transition ${
                    isSelected
                      ? "border-amber-500/45 bg-amber-500/15 text-amber-200"
                      : "border-[#2D313A] bg-[#1C1F26] text-[#9AA2B1] hover:text-[#ECEEF2]"
                  }`}
                >
                  {file.filename}
                </button>
              );
            })}
          </div>
          {activePersonaFile ? (
            <>
              <div className="flex items-start justify-between gap-2 px-0.5">
                <div className="min-w-0 space-y-0.5">
                  <div className="text-[12px] font-medium text-[#ECEEF2]">
                    {activePersonaFile.title}
                  </div>
                  <div className="text-[11px] text-[#8E96A5]">
                    {activePersonaFile.description}
                  </div>
                </div>
                <div className="flex shrink-0 items-center rounded-lg border border-[#2D313A] bg-[#14161C] p-0.5 text-[10.5px]">
                  <button
                    type="button"
                    onClick={() => setMindEditMode(false)}
                    className={`rounded-md px-2 py-0.5 font-medium transition ${
                      !mindEditMode
                        ? "bg-sky-500/20 text-sky-200"
                        : "text-[#9AA2B1] hover:text-[#ECEEF2]"
                    }`}
                  >
                    Formatted
                  </button>
                  <button
                    type="button"
                    onClick={() => setMindEditMode(true)}
                    className={`rounded-md px-2 py-0.5 font-medium transition ${
                      mindEditMode
                        ? "bg-amber-500/20 text-amber-200"
                        : "text-[#9AA2B1] hover:text-[#ECEEF2]"
                    }`}
                  >
                    Edit
                  </button>
                </div>
              </div>
              {mindEditMode ? (
                <textarea
                  value={personaDraft}
                  onChange={(e) => setPersonaDraft(e.target.value)}
                  spellCheck={false}
                  className="min-h-0 flex-1 resize-none rounded-xl border border-[#2D313A] bg-[#14161C] p-2.5 font-mono text-[12px] leading-relaxed text-[#E2E6EE] outline-none focus:border-amber-500/45"
                />
              ) : (
                <div className="min-h-0 flex-1 overflow-y-auto rounded-xl border border-[#2D313A] bg-[#14161C] p-3 text-[12.5px]">
                  <MarkdownBlock text={personaDraft} />
                </div>
              )}
              <div className="flex items-center justify-between gap-2">
                {onResetPersonaFile && (
                  <button
                    type="button"
                    disabled={savingPersona}
                    onClick={async () => {
                      setSavingPersona(true);
                      try {
                        await onResetPersonaFile(activePersonaFile.id);
                      } finally {
                        setSavingPersona(false);
                      }
                    }}
                    className="rounded-lg border border-[#2D313A] bg-[#1C1F26] px-2.5 py-1.5 text-[11.5px] text-[#9AA2B1] transition hover:text-[#ECEEF2] disabled:opacity-50"
                  >
                    Reset Default
                  </button>
                )}
                {mindEditMode && onSavePersonaFile && (
                  <button
                    type="button"
                    disabled={savingPersona || personaDraft === activePersonaFile.content}
                    onClick={async () => {
                      setSavingPersona(true);
                      try {
                        await onSavePersonaFile(activePersonaFile.id, personaDraft);
                      } finally {
                        setSavingPersona(false);
                      }
                    }}
                    className="ml-auto rounded-lg bg-amber-500/85 px-3 py-1.5 text-[11.5px] font-semibold text-[#141518] transition hover:bg-amber-400 disabled:opacity-40"
                  >
                    {savingPersona ? "Saving…" : `Save ${activePersonaFile.filename}`}
                  </button>
                )}
              </div>
            </>
          ) : (
            <div className="rounded-xl border border-dashed border-[#2D313A] p-4 text-center text-[12px] text-[#9AA2B1]">
              Sparky markdown files load automatically in the desktop app.
            </div>
          )}
        </div>
      ) : (
        <>
          <div ref={scrollRef} className="min-h-0 flex-1 space-y-3 overflow-y-auto p-3">
            {liveToolProgress.length > 0 && (
              <div className="space-y-1.5">
                {liveToolProgress.slice(-5).map((tool) => (
                  <div
                    key={tool.id}
                    className={`flex items-center gap-2 rounded-lg border px-2.5 py-1.5 text-[11.5px] ${
                      tool.status === "running"
                        ? "border-amber-500/35 bg-amber-500/10 text-amber-200"
                        : tool.status === "error"
                          ? "border-rose-500/35 bg-rose-500/10 text-rose-200"
                          : "border-emerald-500/30 bg-emerald-500/10 text-emerald-200"
                    }`}
                  >
                    {tool.status === "running" ? (
                      <Loader2 className="h-3.5 w-3.5 shrink-0 animate-spin" />
                    ) : tool.status === "error" ? (
                      <AlertTriangle className="h-3.5 w-3.5 shrink-0" />
                    ) : (
                      <Check className="h-3.5 w-3.5 shrink-0" />
                    )}
                    <span className="truncate">{tool.summary}</span>
                  </div>
                ))}
              </div>
            )}
            {liveTranscripts.length > 0 && (
              <div className="space-y-2">
                {liveTranscripts.map((tr) =>
                  tr.role === "user" ? (
                    <div key={tr.id} className="flex justify-end">
                      <div className="max-w-[88%] rounded-xl border border-emerald-500/25 bg-emerald-500/15 px-3 py-2 text-[13px] leading-relaxed text-[#ECEEF2]">
                        {tr.text}
                      </div>
                    </div>
                  ) : (
                    <div
                      key={tr.id}
                      className="rounded-xl border border-sky-500/25 bg-[#1B202C] px-3 py-2.5 text-[13px] leading-relaxed text-[#ECEEF2]"
                    >
                      {tr.text}
                    </div>
                  ),
                )}
              </div>
            )}
            {(!hasRealModels || brainSetupOpen) &&
              onOpenExternalUrl &&
              onConnectAndSwitchSparky && (
                <SparkyBrainSetupWizard
                  initialPath={brainSetupPath}
                  currentModel={sparkyModel}
                  availableModels={availableModels}
                  compact
                  canDismiss={hasRealModels}
                  onClose={() => onSetBrainSetup?.(false)}
                  onOpenExternalUrl={onOpenExternalUrl}
                  onConnectAndSwitch={onConnectAndSwitchSparky}
                  onSwitchModel={onChangeSparkyModel}
                  onOpenConnectors={onOpenConnectorsView}
                  onSpeakGuidance={onSpeakGuidance}
                />
              )}
            {inboxMessages.length > 0 && (
              <div className="space-y-1.5">
                {inboxMessages.slice(0, 3).map((msg) => (
                  <div
                    key={`ask-inbox-${msg.id}`}
                    className="rounded-xl border border-violet-500/30 bg-violet-500/[0.08] px-3 py-2 text-[12px] text-[#ECEEF2]"
                  >
                    <div className="flex items-center justify-between gap-2 text-[10.5px] text-violet-300">
                      <span className="font-semibold uppercase">
                        {msg.source}
                        {msg.title ? ` · ${msg.title}` : ""}
                        {msg.session_id ? ` (${msg.session_id.slice(0, 8)})` : ""}
                      </span>
                      <span>{formatShortTime(msg.created_at)}</span>
                    </div>
                    <div className="mt-1 leading-snug">{msg.message}</div>
                  </div>
                ))}
              </div>
            )}
            {items.length === 0 && !liveCallActive && liveTranscripts.length === 0 ? (
              <div className="space-y-3 py-4">
                <div className="flex flex-col items-center text-center">
                  <SparkyAvatar mood={radar.mood} className="h-20 w-20" enableGlow={false} trackCursor />
                  <div className="mt-2 text-[13px] font-medium text-[#ECEEF2]">
                    Ask Sparky across all your chats
                  </div>
                  <p className="mt-1 text-[12px] text-[#9AA2B1]">
                    Sparky sees live status, approvals, and recent errors across every chat without interrupting them.
                  </p>
                </div>
                <div className="space-y-1.5">
                  {QUICK_PROMPTS.map((q) => (
                    <button
                      key={q}
                      type="button"
                      disabled={!hasRealModels || sending}
                      onClick={() => void handleSend(q)}
                      className="flex w-full items-center justify-between rounded-lg border border-[#2D313A] bg-[#1C1F26] px-3 py-2 text-left text-[12px] text-[#ECEEF2] transition hover:border-sky-500/40 hover:bg-[#202329] disabled:opacity-50"
                    >
                      <span>{q}</span>
                      <ArrowRight className="h-3.5 w-3.5 shrink-0 text-[#687080]" />
                    </button>
                  ))}
                </div>
              </div>
            ) : (
              items.map((item) => {
                if (item.kind === "user_message") {
                  const clean = stripSparkyContext(item.text);
                  return (
                    <div key={item.item_id} className="flex justify-end">
                      <div className="max-w-[88%] rounded-xl border border-sky-500/25 bg-sky-500/15 px-3 py-2 text-[13px] text-[#ECEEF2]">
                        {clean}
                      </div>
                    </div>
                  );
                }
                if (item.kind === "assistant_text") {
                  return (
                    <div
                      key={item.item_id}
                      className="rounded-xl border border-[#2D313A] bg-[#1C1F26] p-3 text-[13px] text-[#ECEEF2]"
                    >
                      <MarkdownBlock text={item.text} />
                      {!sparkyStreaming && item.text.trim() && (onSpeakMessage || activeThreadId) && (
                        <div className="mt-2 flex items-center justify-end gap-1.5 border-t border-[#2D313A]/60 pt-2">
                          {onSpeakMessage && (
                            <button
                              type="button"
                              onClick={() => onSpeakMessage(item.text)}
                              title="Read this reply aloud"
                              className="inline-flex items-center gap-1 rounded-md border border-[#2D313A] bg-[#202329] px-2 py-1 text-[11px] text-[#9AA2B1] transition hover:text-sky-300"
                            >
                              <Volume2 className="h-3 w-3" />
                              <span>Speak</span>
                            </button>
                          )}
                          {activeThreadId && (
                            <button
                              type="button"
                              disabled={relayingId === item.item_id}
                              onClick={() => void handleRelay(item.item_id, item.text)}
                              className="inline-flex items-center gap-1 rounded-md border border-[#2D313A] bg-[#202329] px-2 py-1 text-[11px] text-[#9AA2B1] transition hover:text-[#ECEEF2] disabled:opacity-50"
                            >
                              <ArrowRight className="h-3 w-3" />
                              <span>
                                {relayingId === item.item_id ? "Sending…" : "Send to active chat"}
                              </span>
                            </button>
                          )}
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
                      className={`rounded-lg border px-2.5 py-1.5 font-mono text-[11px] ${
                        isErr
                          ? "border-rose-500/35 bg-rose-500/10 text-rose-200"
                          : "border-white/[0.06] bg-[#14161C] text-[#9AA2B1]"
                      }`}
                    >
                      {item.text}
                    </div>
                  );
                }
                if (item.kind === "tool_call") {
                  return null;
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

          {liveCallActive && onToggleLiveCall && onToggleLiveMicMute && (
            <div className="shrink-0 border-t border-[#2D313A] bg-[#141518] px-2.5 pt-2.5">
              <SparkyVoiceOrb
                state={liveCallState}
                engineLabel={liveCallEngineLabel}
                voiceLabel={liveCallVoiceLabel}
                inputLevel={liveInputLevel}
                outputLevel={liveOutputLevel}
                micMuted={liveMicMuted}
                onToggleMicMute={onToggleLiveMicMute}
                onEndCall={onToggleLiveCall}
              />
            </div>
          )}

          <div className="shrink-0 border-t border-[#2D313A] bg-[#141518] p-2.5">
            {(onNewSparkyChat && (items.length > 0 || liveTranscripts.length > 0)) ||
            onOpenSparkySettings ? (
              <div className="mb-1.5 flex items-center justify-between gap-2 px-0.5 text-[11px]">
                <span className="text-[#9AA2B1]">
                  {liveCallActive
                    ? `Live Call · ${liveCallVoiceLabel}`
                    : `${voicePrefs?.voice_engine === "local_only" ? "Offline Local Voice" : `Live Voice · ${liveCallVoiceLabel}`}`}
                </span>
                <div className="flex items-center gap-1.5">
                  {onNewSparkyChat && (items.length > 0 || liveTranscripts.length > 0) && (
                    <button
                      type="button"
                      onClick={onNewSparkyChat}
                      title="Start a fresh Sparky conversation"
                      className="rounded border border-[#2D313A] bg-[#1C1F26] px-1.5 py-0.5 text-[10px] font-medium text-[#C5CBD6] transition hover:border-emerald-500/45 hover:text-emerald-200"
                    >
                      New Chat
                    </button>
                  )}
                  {onOpenSparkySettings && (
                    <button
                      type="button"
                      onClick={onOpenSparkySettings}
                      className="rounded border border-[#2D313A] bg-[#1C1F26] px-1.5 py-0.5 text-[10px] font-medium text-sky-300 transition hover:border-sky-500/45"
                    >
                      Voice &amp; Brain
                    </button>
                  )}
                </div>
              </div>
            ) : null}
            {voiceListening && (
              <div className="mb-1.5 space-y-1.5 rounded-lg border border-emerald-500/35 bg-emerald-500/10 px-2.5 py-1.5 text-[11.5px] text-emerald-200">
                <div className="flex items-center justify-between gap-2">
                  <span className="truncate">
                    {voiceInterimText || "Listening… speak now"}
                  </span>
                  <div className="flex shrink-0 items-center gap-1">
                    {onToggleListening && (
                      <button
                        type="button"
                        onClick={onToggleListening}
                        className="rounded bg-emerald-500/25 px-1.5 py-0.5 text-[10px] font-medium hover:bg-emerald-500/35"
                      >
                        Send
                      </button>
                    )}
                    {onCancelListening && (
                      <button
                        type="button"
                        onClick={onCancelListening}
                        className="rounded bg-white/10 px-1.5 py-0.5 text-[10px] text-[#C5CBD6] hover:bg-white/20"
                      >
                        Cancel
                      </button>
                    )}
                  </div>
                </div>
                <div className="h-1.5 w-full overflow-hidden rounded-full bg-black/30">
                  <div
                    className="h-full rounded-full bg-emerald-400 transition-all duration-75"
                    style={{ width: `${Math.max(8, Math.round(voiceLevel * 100))}%` }}
                  />
                </div>
              </div>
            )}
            <div className="flex items-end gap-2 rounded-xl border border-[#2D313A] bg-[#1C1F26] p-2">
              <textarea
                ref={inputRef}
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
                    ? `Ask Sparky by typing or press ${voicePrefs?.push_to_talk_hotkey || "Alt+V"} to speak…`
                    : "Connect a model in Settings to chat with Sparky"
                }
                disabled={!hasRealModels}
                className="max-h-28 min-h-[38px] flex-1 resize-none bg-transparent text-[13px] text-[#ECEEF2] outline-none placeholder:text-[#687080]"
              />
              {onToggleListening && (
                <button
                  type="button"
                  onClick={onToggleListening}
                  title={
                    voiceListening
                      ? "Stop listening"
                      : `Talk to Sparky (${voicePrefs?.push_to_talk_hotkey || "Alt+V"})`
                  }
                  className={`flex h-8 w-8 shrink-0 items-center justify-center rounded-lg transition ${
                    voiceListening
                      ? "animate-pulse bg-emerald-500 text-white"
                      : "border border-[#2D313A] bg-[#202329] text-[#C5CBD6] hover:text-[#ECEEF2]"
                  }`}
                >
                  {voiceListening ? <MicOff className="h-3.5 w-3.5" /> : <Mic className="h-3.5 w-3.5" />}
                </button>
              )}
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
                  className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-rose-500/20 text-rose-300 transition hover:bg-rose-500/30"
                >
                  <Square className="h-3.5 w-3.5" />
                </button>
              ) : (
                <button
                  type="button"
                  disabled={!draft.trim() || sending || !hasRealModels}
                  onClick={() => void handleSend()}
                  title={`Ask Sparky (${sparkyModel || "default model"})`}
                  className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-sky-500 text-white transition hover:bg-sky-400 disabled:cursor-not-allowed disabled:opacity-40"
                >
                  <Send className="h-3.5 w-3.5" />
                </button>
              )}
            </div>
          </div>
        </>
      )}
    </aside>
  );
}
