import { Mic, MicOff, PhoneOff, Radio } from "lucide-react";
import { SparkyAvatar } from "./SparkyAvatar";
import type { LiveCallState } from "../lib/sparkyLiveClient";

interface SparkyVoiceOrbProps {
  state: LiveCallState;
  engineLabel: string;
  voiceLabel: string;
  inputLevel: number;
  outputLevel: number;
  micMuted: boolean;
  onToggleMicMute: () => void;
  onEndCall: () => void;
}

export function SparkyVoiceOrb({
  state,
  engineLabel,
  voiceLabel,
  inputLevel,
  outputLevel,
  micMuted,
  onToggleMicMute,
  onEndCall,
}: SparkyVoiceOrbProps) {
  const isSpeaking = state === "speaking";
  const isThinking = state === "thinking" || state === "connecting";
  const activeLevel = isSpeaking ? outputLevel : micMuted ? 0 : inputLevel;
  const ringScale = 1 + Math.min(0.28, activeLevel * 0.34);

  const ringColor = isSpeaking
    ? "border-sky-400/75 bg-sky-500/20 shadow-[0_0_24px_rgba(56,189,248,0.45)]"
    : isThinking
      ? "border-amber-400/60 bg-amber-500/15 shadow-[0_0_20px_rgba(251,191,36,0.3)]"
      : micMuted
        ? "border-rose-400/50 bg-rose-500/10"
        : "border-emerald-400/70 bg-emerald-500/15 shadow-[0_0_22px_rgba(52,211,153,0.35)]";

  const statusText =
    state === "connecting"
      ? "Connecting…"
      : state === "speaking"
        ? "Speaking — interrupt anytime"
        : state === "thinking"
          ? "Thinking…"
          : micMuted
            ? "Mic muted"
            : "Listening — speak naturally";

  return (
    <div className="flex items-center justify-between gap-3 rounded-2xl border border-sky-500/30 bg-gradient-to-r from-[#161B26] to-[#121620] px-3.5 py-3 shadow-lg">
      <div className="flex min-w-0 items-center gap-3">
        <div className="relative flex h-12 w-12 shrink-0 items-center justify-center">
          <div
            style={{ transform: `scale(${ringScale.toFixed(3)})` }}
            className={`absolute inset-0 rounded-full border-2 transition-transform duration-75 ${ringColor}`}
          />
          <div className="relative flex h-9 w-9 items-center justify-center rounded-full bg-[#141720]">
            <SparkyAvatar
              mood={isSpeaking ? "monitoring" : isThinking ? "approval" : "idle"}
              className="h-8 w-8"
              enableGlow={false}
              showShadow={false}
            />
          </div>
        </div>
        <div className="min-w-0">
          <div className="flex items-center gap-1.5 text-[11px] font-semibold text-emerald-300">
            <Radio className="h-3 w-3 shrink-0 animate-pulse" />
            <span className="truncate">{engineLabel}</span>
            <span className="text-[#687080]">·</span>
            <span className="text-sky-200">{voiceLabel}</span>
          </div>
          <div className="truncate text-[12.5px] font-medium text-[#ECEEF2]">{statusText}</div>
        </div>
      </div>

      <div className="flex shrink-0 items-center gap-1.5">
        <button
          type="button"
          onClick={onToggleMicMute}
          title={micMuted ? "Unmute mic" : "Mute mic"}
          className={`flex h-8 w-8 items-center justify-center rounded-lg border transition ${
            micMuted
              ? "border-rose-500/40 bg-rose-500/20 text-rose-200"
              : "border-[#2D313A] bg-[#1C212E] text-[#DCE4F0] hover:bg-[#252B3B]"
          }`}
        >
          {micMuted ? <MicOff className="h-3.5 w-3.5" /> : <Mic className="h-3.5 w-3.5" />}
        </button>
        <button
          type="button"
          onClick={onEndCall}
          title="End Live Call"
          className="inline-flex h-8 items-center gap-1 rounded-lg bg-rose-500/25 px-2.5 text-[11.5px] font-semibold text-rose-200 transition hover:bg-rose-500/35"
        >
          <PhoneOff className="h-3.5 w-3.5" />
          <span>End</span>
        </button>
      </div>
    </div>
  );
}
