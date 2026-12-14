import { useMemo, useState } from "react";
import {
  Brain,
  Check,
  Download,
  FileText,
  FolderPlus,
  Loader2,
  MessageSquare,
  Mic,
  Play,
  RotateCcw,
  Sliders,
  Sparkles,
  Trash2,
  Volume2,
} from "lucide-react";
import { MarkdownBlock } from "./MarkdownBlock";
import { SparkyAvatar } from "./SparkyAvatar";
import { SparkyModelPicker } from "./SparkyModelPicker";
import { extractLearnedBullets, removeLearnedBullet } from "../lib/sparkyLearning";
import type { SparkyProjectLocation } from "../lib/sparkyProjects";
import {
  GEMINI_LIVE_VOICES,
  type LocalVoicePackProgress,
  type SparkyAudioProfile,
  type SparkyPersonaFile,
  type SparkyVoiceEngineMode,
  type SparkyVoicePreferences,
  type SparkyVoiceStatus,
  type VoiceDescriptor,
} from "../lib/sparkyVoice";

interface SparkySettingsPanelProps {
  voicePrefs: SparkyVoicePreferences;
  availableVoices: VoiceDescriptor[];
  voiceStatus: SparkyVoiceStatus | null;
  voiceSpeaking: boolean;
  voiceListening: boolean;
  voicePackInstalling: boolean;
  voicePackProgress: LocalVoicePackProgress | null;
  sparkyModel: string;
  availableModels: string[];
  personaFiles: SparkyPersonaFile[];
  onChangeSparkyModel: (model: string) => void;
  onUpdateVoicePrefs: (next: SparkyVoicePreferences) => void;
  onTestVoice: () => void;
  onPreviewVoice: (voiceId: string) => void;
  onToggleListening: () => void;
  onInstallVoicePack: () => void;
  onInstallPiperVoice: (voiceId: string) => void;
  onSavePersonaFile: (id: string, content: string) => Promise<void>;
  onResetPersonaFile: (id: string) => Promise<void>;
  projectLocations: SparkyProjectLocation[];
  onAddProjectLocation: () => void;
  onRemoveProjectLocation: (id: string) => void;
}

const AUDIO_PROFILES: Array<{
  id: SparkyAudioProfile;
  label: string;
  desc: string;
}> = [
  { id: "clean", label: "Clean Studio", desc: "Pure, natural neural audio with light leveling" },
  { id: "warm_radio", label: "Warm Radio", desc: "Smooth bass warmth and soft top-end" },
  { id: "deep_broadcast", label: "Deep Broadcast", desc: "Richer low-end body with crisp clarity" },
  { id: "vault_clean", label: "Vault Clean", desc: "Focused control-room tone with zero hiss" },
];

export function SparkySettingsPanel({
  voicePrefs,
  availableVoices,
  voiceStatus,
  voiceSpeaking,
  voiceListening,
  voicePackInstalling,
  voicePackProgress,
  sparkyModel,
  availableModels,
  personaFiles,
  onChangeSparkyModel,
  onUpdateVoicePrefs,
  onTestVoice,
  onPreviewVoice,
  onToggleListening,
  onInstallVoicePack,
  onInstallPiperVoice,
  onSavePersonaFile,
  onResetPersonaFile,
  projectLocations,
  onAddProjectLocation,
  onRemoveProjectLocation,
}: SparkySettingsPanelProps) {
  const [voiceFilter, setVoiceFilter] = useState<"all" | "kokoro" | "piper">("all");
  const [activePersonaId, setActivePersonaId] = useState<string>("soul");
  const [personaDrafts, setPersonaDrafts] = useState<Record<string, string>>({});
  const [personaEditMode, setPersonaEditMode] = useState(false);
  const [savingPersona, setSavingPersona] = useState(false);

  const installedPiperSet = useMemo(
    () => new Set(voiceStatus?.installed_piper_voices ?? []),
    [voiceStatus?.installed_piper_voices],
  );

  const filteredVoices = useMemo(() => {
    return availableVoices.filter((v) => {
      if (voiceFilter === "kokoro") return v.id.startsWith("kokoro:");
      if (voiceFilter === "piper") return v.id.startsWith("piper:");
      return true;
    });
  }, [availableVoices, voiceFilter]);

  const activePersona =
    personaFiles.find((f) => f.id === activePersonaId) ?? personaFiles[0] ?? null;
  const currentPersonaText = activePersona
    ? (personaDrafts[activePersona.id] ?? activePersona.content)
    : "";

  const learnedItems = useMemo(() => {
    const out: Array<{ fileId: "memory" | "rules"; bullet: string }> = [];
    for (const file of personaFiles) {
      if (file.id !== "memory" && file.id !== "rules") continue;
      for (const bullet of extractLearnedBullets(file.content)) {
        out.push({ fileId: file.id, bullet });
      }
    }
    return out;
  }, [personaFiles]);

  const handleRemoveLearned = async (fileId: "memory" | "rules", bullet: string) => {
    const file = personaFiles.find((f) => f.id === fileId);
    if (!file) return;
    const next = removeLearnedBullet(file.content, bullet);
    await onSavePersonaFile(fileId, next);
  };

  const handleResetAudio = () => {
    onUpdateVoicePrefs({
      ...voicePrefs,
      rate_percent: 0,
      audio_profile: "clean",
      pitch_semitones: 0,
      bass_db: 0,
      presence_db: 0,
      volume_percent: 100,
    });
  };

  const handleSaveActivePersona = async () => {
    if (!activePersona) return;
    setSavingPersona(true);
    try {
      await onSavePersonaFile(activePersona.id, currentPersonaText);
      setPersonaDrafts((prev) => {
        const next = { ...prev };
        delete next[activePersona.id];
        return next;
      });
    } finally {
      setSavingPersona(false);
    }
  };

  return (
    <div className="w-full space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-4 rounded-2xl border border-[#2D313A] bg-[#181B22] p-4">
        <div className="flex items-center gap-3.5">
          <SparkyAvatar className="h-12 w-12" enableGlow={false} showShadow={false} />
          <div>
            <h2 className="text-[16px] font-semibold text-[#ECEEF2]">
              Sparky Companion, Voice & Self-Learning
            </h2>
            <p className="text-[12.5px] text-[#9AA2B1]">
              100% local isolated voice engine, Talk vs Chat mode, audio sculpting, and continuous
              learning.
            </p>
          </div>
        </div>
        <div className="flex items-center gap-2">
          <span
            className={`rounded-full px-2.5 py-1 text-[11px] font-semibold ${
              voiceStatus?.installed
                ? "bg-emerald-500/20 text-emerald-300"
                : "bg-amber-500/20 text-amber-300"
            }`}
          >
            {voiceStatus?.installed ? "100% Local Offline Ready" : "Voice Pack Setup Needed"}
          </span>
          <button
            type="button"
            onClick={onTestVoice}
            className="inline-flex items-center gap-1.5 rounded-lg border border-sky-500/35 bg-sky-500/15 px-3 py-1.5 text-[12px] font-medium text-sky-200 transition hover:bg-sky-500/25"
          >
            <Volume2 className="h-3.5 w-3.5" />
            <span>{voiceSpeaking ? "Speaking..." : "Test Voice"}</span>
          </button>
          <button
            type="button"
            onClick={onToggleListening}
            className={`inline-flex items-center gap-1.5 rounded-lg border px-3 py-1.5 text-[12px] font-medium transition ${
              voiceListening
                ? "border-emerald-400 bg-emerald-500/25 text-emerald-100"
                : "border-emerald-500/35 bg-emerald-500/15 text-emerald-200 hover:bg-emerald-500/25"
            }`}
          >
            <Mic className="h-3.5 w-3.5" />
            <span>{voiceListening ? "Stop & Send" : "Test Mic"}</span>
          </button>
        </div>
      </div>

      <div className="space-y-3 rounded-2xl border border-sky-500/30 bg-[#181B22] p-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <div className="flex items-center gap-2 text-[13.5px] font-semibold text-[#ECEEF2]">
              <Sparkles className="h-4 w-4 text-sky-400" />
              <span>Live Voice Engine (Flagship Native Audio + Local Fallback)</span>
            </div>
            <p className="mt-0.5 text-[11.5px] text-[#9AA2B1]">
              Auto uses Gemini Live native speech-to-speech when your free Google Gemini key is
              connected (sub-second human voice + instant interruption), and falls back to 100%
              Local Offline streaming otherwise.
            </p>
          </div>
          <span
            className={`rounded-full px-2.5 py-1 text-[11px] font-semibold ${
              voiceStatus?.has_gemini_key
                ? "bg-emerald-500/20 text-emerald-300"
                : "bg-[#262A32] text-[#9AA2B1]"
            }`}
          >
            {voiceStatus?.has_gemini_key
              ? "Gemini Live Key Ready"
              : "Local Offline Mode (No Gemini Key)"}
          </span>
        </div>

        <div className="grid grid-cols-1 gap-2 md:grid-cols-3">
          {(
            [
              {
                id: "auto" as SparkyVoiceEngineMode,
                title: "Auto (Recommended)",
                desc: "Gemini Live when key is connected; 100% Local Offline streaming fallback.",
              },
              {
                id: "gemini_live" as SparkyVoiceEngineMode,
                title: "Gemini Live Native Audio",
                desc: "Flagship real-time human voice & barge-in via your Google AI Studio key.",
              },
              {
                id: "local_only" as SparkyVoiceEngineMode,
                title: "100% Local Offline Only",
                desc: "Strict local Kokoro-82M / Piper HD + Whisper.cpp with zero network calls.",
              },
            ]
          ).map((opt) => {
            const active = (voicePrefs.voice_engine || "auto") === opt.id;
            return (
              <button
                key={opt.id}
                type="button"
                onClick={() => onUpdateVoicePrefs({ ...voicePrefs, voice_engine: opt.id })}
                className={`rounded-xl border p-3 text-left transition ${
                  active
                    ? "border-sky-500/60 bg-sky-500/15"
                    : "border-[#2D313A] bg-[#141518] hover:border-[#3D4350]"
                }`}
              >
                <div className="flex items-center justify-between gap-2 text-[12.5px] font-semibold text-[#ECEEF2]">
                  <span>{opt.title}</span>
                  {active && <Check className="h-3.5 w-3.5 text-sky-300" />}
                </div>
                <div className="mt-1 text-[11px] text-[#9AA2B1]">{opt.desc}</div>
              </button>
            );
          })}
        </div>

        {(voicePrefs.voice_engine || "auto") !== "local_only" && (
          <div className="space-y-1.5 pt-1">
            <div className="text-[11.5px] font-medium text-[#C5CBD6]">
              Gemini Live Native Voice
            </div>
            <div className="grid grid-cols-2 gap-2 md:grid-cols-4 xl:grid-cols-7">
              {GEMINI_LIVE_VOICES.map((gv) => {
                const selected = (voicePrefs.live_voice_name || "Fenrir") === gv.id;
                return (
                  <button
                    key={gv.id}
                    type="button"
                    onClick={() => onUpdateVoicePrefs({ ...voicePrefs, live_voice_name: gv.id })}
                    className={`rounded-xl border px-2.5 py-2 text-left transition ${
                      selected
                        ? "border-emerald-500/55 bg-emerald-500/15 text-emerald-100"
                        : "border-[#2D313A] bg-[#141518] text-[#C5CBD6] hover:border-[#3D4350]"
                    }`}
                  >
                    <div className="flex items-center justify-between gap-1 text-[12px] font-semibold">
                      <span>{gv.name}</span>
                      <span className="text-[9.5px] text-[#9AA2B1]">{gv.gender}</span>
                    </div>
                    <div className="mt-0.5 line-clamp-2 text-[10px] text-[#8E96A5]">{gv.vibe}</div>
                  </button>
                );
              })}
            </div>
          </div>
        )}
      </div>

      <div className="space-y-3 rounded-2xl border border-[#2D313A] bg-[#181B22] p-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <div className="flex items-center gap-2 text-[13.5px] font-semibold text-[#ECEEF2]">
              <FolderPlus className="h-4 w-4 text-emerald-400" />
              <span>Project Locations for Chats ({projectLocations.length})</span>
            </div>
            <p className="mt-0.5 text-[11.5px] text-[#9AA2B1]">
              Tell Sparky where your projects live on disk so it can help organize chats and answer
              questions about any repo.
            </p>
          </div>
          <button
            type="button"
            onClick={onAddProjectLocation}
            className="inline-flex items-center gap-1.5 rounded-lg bg-emerald-500 px-3 py-1.5 text-[12px] font-semibold text-[#0B0E14] transition hover:bg-emerald-400"
          >
            <FolderPlus className="h-3.5 w-3.5" />
            <span>Add Project Folder</span>
          </button>
        </div>
        {projectLocations.length === 0 ? (
          <div className="rounded-xl border border-dashed border-[#2D313A] bg-[#141518] p-3 text-[12px] text-[#687080]">
            No project folders linked yet. Click &ldquo;Add Project Folder&rdquo; to map a
            repository folder (e.g. GardenEngine, DarkHorse) for Sparky.
          </div>
        ) : (
          <div className="grid grid-cols-1 gap-2 md:grid-cols-2 xl:grid-cols-3">
            {projectLocations.map((proj) => (
              <div
                key={proj.id}
                className="flex items-center justify-between gap-2 rounded-xl border border-[#2D313A] bg-[#141518] px-3 py-2"
              >
                <div className="min-w-0">
                  <div className="truncate text-[12.5px] font-medium text-[#ECEEF2]">
                    {proj.name}
                  </div>
                  <div className="truncate font-mono text-[10.5px] text-[#687080]">{proj.path}</div>
                </div>
                <button
                  type="button"
                  onClick={() => onRemoveProjectLocation(proj.id)}
                  title="Remove project folder"
                  className="shrink-0 rounded p-1 text-[#687080] hover:bg-rose-500/15 hover:text-rose-300"
                >
                  <Trash2 className="h-3.5 w-3.5" />
                </button>
              </div>
            ))}
          </div>
        )}
      </div>

      <div className="grid w-full grid-cols-1 gap-4 xl:grid-cols-2">
        <div className="space-y-4 rounded-2xl border border-[#2D313A] bg-[#181B22] p-4">
          <div className="flex items-center gap-2 text-[13.5px] font-semibold text-[#ECEEF2]">
            <MessageSquare className="h-4 w-4 text-sky-400" />
            <span>Interaction Mode & Brain</span>
          </div>

          <div className="space-y-1.5">
            <div className="text-[11.5px] font-medium text-[#C5CBD6]">How Sparky Replies</div>
            <div className="grid grid-cols-2 gap-2">
              <button
                type="button"
                onClick={() =>
                  onUpdateVoicePrefs({ ...voicePrefs, response_mode: "talk", muted: false })
                }
                className={`flex flex-col items-start rounded-xl border p-3 text-left transition ${
                  voicePrefs.response_mode === "talk"
                    ? "border-sky-500/50 bg-sky-500/15 text-sky-100"
                    : "border-[#2D313A] bg-[#141518] text-[#9AA2B1] hover:text-[#ECEEF2]"
                }`}
              >
                <div className="flex items-center gap-1.5 text-[12.5px] font-semibold">
                  <Volume2 className="h-3.5 w-3.5" />
                  <span>Talk Mode</span>
                </div>
                <span className="mt-0.5 text-[11px] opacity-80">
                  Speaks every reply aloud + shows text
                </span>
              </button>
              <button
                type="button"
                onClick={() => onUpdateVoicePrefs({ ...voicePrefs, response_mode: "chat" })}
                className={`flex flex-col items-start rounded-xl border p-3 text-left transition ${
                  voicePrefs.response_mode === "chat"
                    ? "border-emerald-500/50 bg-emerald-500/15 text-emerald-100"
                    : "border-[#2D313A] bg-[#141518] text-[#9AA2B1] hover:text-[#ECEEF2]"
                }`}
              >
                <div className="flex items-center gap-1.5 text-[12.5px] font-semibold">
                  <MessageSquare className="h-3.5 w-3.5" />
                  <span>Chat Mode</span>
                </div>
                <span className="mt-0.5 text-[11px] opacity-80">
                  Quiet text replies (click play on any reply)
                </span>
              </button>
            </div>
          </div>

          <div className="flex items-center justify-between gap-3 rounded-xl border border-[#2D313A] bg-[#141518] px-3 py-2.5">
            <div>
              <div className="text-[12px] font-medium text-[#ECEEF2]">Sparky Default Model</div>
              <div className="text-[11px] text-[#9AA2B1]">
                Brain used for Sparky replies and live monitoring
              </div>
            </div>
            <SparkyModelPicker
              model={sparkyModel}
              availableModels={availableModels}
              onChange={onChangeSparkyModel}
              placement="bottom"
              align="right"
              ariaLabel="Sparky settings default model"
            />
          </div>

          <div className="space-y-2 text-[12px] text-[#C5CBD6]">
            <label className="flex cursor-pointer items-center justify-between rounded-xl border border-[#2D313A] bg-[#141518] px-3 py-2">
              <div>
                <div className="font-medium text-[#ECEEF2]">Voice Conversation Mode</div>
                <div className="text-[11px] text-[#9AA2B1]">
                  Auto-listen after Sparky finishes speaking
                </div>
              </div>
              <input
                type="checkbox"
                checked={voicePrefs.conversation_mode}
                onChange={(e) =>
                  onUpdateVoicePrefs({ ...voicePrefs, conversation_mode: e.target.checked })
                }
                className="h-4 w-4 accent-sky-400"
              />
            </label>
            <label className="flex cursor-pointer items-center justify-between rounded-xl border border-[#2D313A] bg-[#141518] px-3 py-2">
              <div>
                <div className="font-medium text-[#ECEEF2]">Speak Proactive Alerts</div>
                <div className="text-[11px] text-[#9AA2B1]">
                  Read Antigravity and update alerts aloud automatically
                </div>
              </div>
              <input
                type="checkbox"
                checked={voicePrefs.speak_proactive_alerts}
                onChange={(e) =>
                  onUpdateVoicePrefs({ ...voicePrefs, speak_proactive_alerts: e.target.checked })
                }
                className="h-4 w-4 accent-sky-400"
              />
            </label>
          </div>
        </div>

        <div className="space-y-4 rounded-2xl border border-[#2D313A] bg-[#181B22] p-4">
          <div className="flex items-center justify-between">
            <div className="flex items-center gap-2 text-[13.5px] font-semibold text-[#ECEEF2]">
              <Sliders className="h-4 w-4 text-sky-400" />
              <span>Audio Sculpting Studio</span>
            </div>
            <button
              type="button"
              onClick={handleResetAudio}
              className="inline-flex items-center gap-1 rounded-md border border-[#2D313A] bg-[#141518] px-2 py-1 text-[11px] text-[#9AA2B1] transition hover:text-[#ECEEF2]"
            >
              <RotateCcw className="h-3 w-3" />
              <span>Reset Audio</span>
            </button>
          </div>

          <div className="grid grid-cols-2 gap-1.5 sm:grid-cols-4">
            {AUDIO_PROFILES.map((profile) => (
              <button
                key={profile.id}
                type="button"
                title={profile.desc}
                onClick={() => onUpdateVoicePrefs({ ...voicePrefs, audio_profile: profile.id })}
                className={`rounded-lg border px-2.5 py-2 text-left text-[11.5px] font-medium transition ${
                  voicePrefs.audio_profile === profile.id
                    ? "border-sky-500/50 bg-sky-500/15 text-sky-100"
                    : "border-[#2D313A] bg-[#141518] text-[#9AA2B1] hover:text-[#ECEEF2]"
                }`}
              >
                {profile.label}
              </button>
            ))}
          </div>

          <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
            <div className="rounded-xl border border-[#2D313A] bg-[#141518] p-2.5">
              <div className="flex justify-between text-[11.5px] text-[#C5CBD6]">
                <span>Speed</span>
                <span className="font-mono text-sky-300">
                  {(1 + voicePrefs.rate_percent / 100).toFixed(2)}x
                </span>
              </div>
              <input
                type="range"
                min={-30}
                max={40}
                step={5}
                value={voicePrefs.rate_percent}
                onChange={(e) =>
                  onUpdateVoicePrefs({ ...voicePrefs, rate_percent: Number(e.target.value) })
                }
                className="mt-1.5 w-full accent-sky-400"
              />
            </div>

            <div className="rounded-xl border border-[#2D313A] bg-[#141518] p-2.5">
              <div className="flex justify-between text-[11.5px] text-[#C5CBD6]">
                <span>Pitch / Depth</span>
                <span className="font-mono text-sky-300">
                  {voicePrefs.pitch_semitones > 0
                    ? `+${voicePrefs.pitch_semitones} st`
                    : `${voicePrefs.pitch_semitones} st`}
                </span>
              </div>
              <input
                type="range"
                min={-4}
                max={4}
                step={1}
                value={voicePrefs.pitch_semitones}
                onChange={(e) =>
                  onUpdateVoicePrefs({ ...voicePrefs, pitch_semitones: Number(e.target.value) })
                }
                className="mt-1.5 w-full accent-sky-400"
              />
            </div>

            <div className="rounded-xl border border-[#2D313A] bg-[#141518] p-2.5">
              <div className="flex justify-between text-[11.5px] text-[#C5CBD6]">
                <span>Bass Warmth</span>
                <span className="font-mono text-sky-300">
                  {voicePrefs.bass_db > 0 ? `+${voicePrefs.bass_db} dB` : `${voicePrefs.bass_db} dB`}
                </span>
              </div>
              <input
                type="range"
                min={-6}
                max={6}
                step={1}
                value={voicePrefs.bass_db}
                onChange={(e) =>
                  onUpdateVoicePrefs({ ...voicePrefs, bass_db: Number(e.target.value) })
                }
                className="mt-1.5 w-full accent-sky-400"
              />
            </div>

            <div className="rounded-xl border border-[#2D313A] bg-[#141518] p-2.5">
              <div className="flex justify-between text-[11.5px] text-[#C5CBD6]">
                <span>Presence / Clarity</span>
                <span className="font-mono text-sky-300">
                  {voicePrefs.presence_db > 0
                    ? `+${voicePrefs.presence_db} dB`
                    : `${voicePrefs.presence_db} dB`}
                </span>
              </div>
              <input
                type="range"
                min={-6}
                max={6}
                step={1}
                value={voicePrefs.presence_db}
                onChange={(e) =>
                  onUpdateVoicePrefs({ ...voicePrefs, presence_db: Number(e.target.value) })
                }
                className="mt-1.5 w-full accent-sky-400"
              />
            </div>
          </div>

          <div className="rounded-xl border border-[#2D313A] bg-[#141518] p-2.5">
            <div className="flex justify-between text-[11.5px] text-[#C5CBD6]">
              <span>Master Volume</span>
              <span className="font-mono text-sky-300">{voicePrefs.volume_percent}%</span>
            </div>
            <input
              type="range"
              min={10}
              max={100}
              step={5}
              value={voicePrefs.volume_percent}
              onChange={(e) =>
                onUpdateVoicePrefs({ ...voicePrefs, volume_percent: Number(e.target.value) })
              }
              className="mt-1.5 w-full accent-sky-400"
            />
          </div>
        </div>
      </div>

      <div className="space-y-3 rounded-2xl border border-[#2D313A] bg-[#181B22] p-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2 text-[13.5px] font-semibold text-[#ECEEF2]">
            <Volume2 className="h-4 w-4 text-sky-400" />
            <span>100% Local Voice Library ({availableVoices.length} Voices)</span>
          </div>
          <div className="flex items-center gap-1.5">
            {(["all", "kokoro", "piper"] as const).map((tab) => (
              <button
                key={tab}
                type="button"
                onClick={() => setVoiceFilter(tab)}
                className={`rounded-lg px-2.5 py-1 text-[11.5px] font-medium transition ${
                  voiceFilter === tab
                    ? "bg-sky-500/20 text-sky-200 ring-1 ring-sky-500/40"
                    : "bg-[#141518] text-[#9AA2B1] hover:text-[#ECEEF2]"
                }`}
              >
                {tab === "all"
                  ? "All Local"
                  : tab === "kokoro"
                    ? "Kokoro-82M (11 Ready)"
                    : "Piper HD (4 Optional)"}
              </button>
            ))}
          </div>
        </div>

        {!voiceStatus?.installed && (
          <div className="rounded-xl border border-amber-500/35 bg-amber-500/10 p-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="text-[12px] text-amber-100">
                Base Local Voice Pack (Kokoro-82M + Whisper.cpp) is not installed yet.
              </div>
              <button
                type="button"
                disabled={voicePackInstalling}
                onClick={onInstallVoicePack}
                className="rounded-lg bg-sky-500 px-3 py-1.5 text-[11.5px] font-semibold text-white transition hover:bg-sky-400 disabled:opacity-60"
              >
                {voicePackInstalling
                  ? `${voicePackProgress?.percent ?? 0}% — Downloading...`
                  : "Install Local Voice Pack (~495 MB, $0 Offline)"}
              </button>
            </div>
          </div>
        )}

        {voicePackInstalling && voicePackProgress && (
          <div className="rounded-xl border border-sky-500/35 bg-sky-500/10 p-2.5 text-[11.5px] text-sky-100">
            <div className="flex justify-between">
              <span>{voicePackProgress.message}</span>
              <span className="font-mono">{voicePackProgress.percent}%</span>
            </div>
            <div className="mt-1.5 h-1.5 w-full overflow-hidden rounded-full bg-black/40">
              <div
                className="h-full rounded-full bg-sky-400 transition-all duration-150"
                style={{ width: `${Math.max(4, voicePackProgress.percent)}%` }}
              />
            </div>
          </div>
        )}

        <div className="grid grid-cols-1 gap-2 md:grid-cols-2 xl:grid-cols-3">
          {filteredVoices.map((voice) => {
            const isPiper = voice.id.startsWith("piper:");
            const isInstalled = !isPiper
              ? Boolean(voiceStatus?.tts_installed)
              : installedPiperSet.has(voice.id);
            const isSelected = voicePrefs.voice_id === voice.id;
            return (
              <div
                key={voice.id}
                className={`flex items-center justify-between gap-2 rounded-xl border p-2.5 transition ${
                  isSelected
                    ? "border-emerald-500/50 bg-emerald-500/10"
                    : "border-[#2D313A] bg-[#141518]"
                }`}
              >
                <div className="min-w-0">
                  <div className="truncate text-[12px] font-medium text-[#ECEEF2]">
                    {voice.name}
                  </div>
                  <div className="mt-0.5 flex items-center gap-1.5 text-[10.5px] text-[#9AA2B1]">
                    <span>{voice.locale}</span>
                    <span>·</span>
                    <span>{voice.gender}</span>
                    <span>·</span>
                    <span className="text-sky-300">{voice.style}</span>
                  </div>
                </div>
                <div className="flex shrink-0 items-center gap-1">
                  {isInstalled ? (
                    <>
                      <button
                        type="button"
                        onClick={() => onPreviewVoice(voice.id)}
                        title={`Preview ${voice.name}`}
                        className="flex h-7 w-7 items-center justify-center rounded-lg border border-[#2D313A] bg-[#1C1F26] text-sky-300 transition hover:bg-sky-500/20"
                      >
                        <Play className="h-3 w-3" />
                      </button>
                      <button
                        type="button"
                        onClick={() => onUpdateVoicePrefs({ ...voicePrefs, voice_id: voice.id })}
                        className={`inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium transition ${
                          isSelected
                            ? "bg-emerald-500/25 text-emerald-200"
                            : "bg-[#202329] text-[#C5CBD6] hover:bg-[#2A2F3A] hover:text-white"
                        }`}
                      >
                        {isSelected ? <Check className="h-3 w-3" /> : null}
                        <span>{isSelected ? "Active" : "Use"}</span>
                      </button>
                    </>
                  ) : isPiper ? (
                    <button
                      type="button"
                      disabled={voicePackInstalling || !voiceStatus?.tts_installed}
                      onClick={() => onInstallPiperVoice(voice.id)}
                      className="inline-flex items-center gap-1 rounded-lg border border-sky-500/35 bg-sky-500/15 px-2.5 py-1 text-[11px] font-medium text-sky-200 transition hover:bg-sky-500/25 disabled:opacity-50"
                    >
                      {voicePackInstalling ? (
                        <Loader2 className="h-3 w-3 animate-spin" />
                      ) : (
                        <Download className="h-3 w-3" />
                      )}
                      <span>Download</span>
                    </button>
                  ) : (
                    <span className="text-[10.5px] text-amber-300">Install Pack</span>
                  )}
                </div>
              </div>
            );
          })}
        </div>
      </div>

      <div className="grid w-full grid-cols-1 gap-4 xl:grid-cols-2">
        <div className="space-y-3 rounded-2xl border border-[#2D313A] bg-[#181B22] p-4">
          <div className="flex items-center gap-2 text-[13.5px] font-semibold text-[#ECEEF2]">
            <Brain className="h-4 w-4 text-emerald-400" />
            <span>Continuous Self-Learning &amp; Optional Monitoring</span>
          </div>
          <div className="space-y-2 text-[12px]">
            <label className="flex cursor-pointer items-center justify-between rounded-xl border border-[#2D313A] bg-[#141518] px-3 py-2">
              <div>
                <div className="font-medium text-[#ECEEF2]">Auto-Learn Preferences &amp; Rules</div>
                <div className="text-[11px] text-[#9AA2B1]">
                  Automatically saves &ldquo;remember...&rdquo;, &ldquo;always...&rdquo;,
                  &ldquo;never...&rdquo;, &ldquo;I prefer...&rdquo; to MEMORY.md / RULES.md
                </div>
              </div>
              <input
                type="checkbox"
                checked={voicePrefs.auto_learn}
                onChange={(e) =>
                  onUpdateVoicePrefs({ ...voicePrefs, auto_learn: e.target.checked })
                }
                className="h-4 w-4 accent-emerald-400"
              />
            </label>
            <label className="flex cursor-pointer items-center justify-between rounded-xl border border-[#2D313A] bg-[#141518] px-3 py-2">
              <div>
                <div className="font-medium text-[#ECEEF2]">Auto-Tune Voice &amp; Audio Settings</div>
                <div className="text-[11px] text-[#9AA2B1]">
                  Say &ldquo;speak slower&rdquo;, &ldquo;sound deeper&rdquo;, &ldquo;more
                  bass&rdquo;, &ldquo;chat mode&rdquo;, or &ldquo;use Ryan voice&rdquo; to adapt
                  instantly
                </div>
              </div>
              <input
                type="checkbox"
                checked={voicePrefs.auto_tune_audio}
                onChange={(e) =>
                  onUpdateVoicePrefs({ ...voicePrefs, auto_tune_audio: e.target.checked })
                }
                className="h-4 w-4 accent-emerald-400"
              />
            </label>
            <label className="flex cursor-pointer items-center justify-between rounded-xl border border-[#2D313A] bg-[#141518] px-3 py-2">
              <div>
                <div className="font-medium text-[#ECEEF2]">Monitor External Coding Agents</div>
                <div className="text-[11px] text-[#9AA2B1]">
                  Optional: watch local Antigravity, Claude Code, and Codex CLI sessions in Radar
                  and alert when they finish (off by default)
                </div>
              </div>
              <input
                type="checkbox"
                checked={voicePrefs.monitor_external_agents}
                onChange={(e) =>
                  onUpdateVoicePrefs({
                    ...voicePrefs,
                    monitor_external_agents: e.target.checked,
                  })
                }
                className="h-4 w-4 accent-violet-400"
              />
            </label>
          </div>

          <div className="space-y-1.5">
            <div className="flex items-center justify-between text-[11.5px] font-medium text-[#C5CBD6]">
              <span>Auto-Learned Items ({learnedItems.length})</span>
              <span className="text-[10.5px] text-[#687080]">Stored locally in .md</span>
            </div>
            {learnedItems.length === 0 ? (
              <div className="rounded-xl border border-dashed border-[#2D313A] bg-[#141518] p-3 text-[11.5px] text-[#687080]">
                No auto-learned preferences yet. Tell Sparky things like &ldquo;Remember I prefer
                short bullet summaries&rdquo; or &ldquo;From now on always check CI before
                merging&rdquo;.
              </div>
            ) : (
              <div className="max-h-48 space-y-1.5 overflow-y-auto pr-1">
                {learnedItems.map((item) => (
                  <div
                    key={`${item.fileId}-${item.bullet}`}
                    className="flex items-center justify-between gap-2 rounded-lg border border-[#2D313A] bg-[#141518] px-2.5 py-1.5 text-[11.5px] text-[#DCE4F0]"
                  >
                    <div className="min-w-0">
                      <span className="mr-1.5 rounded bg-emerald-500/15 px-1.5 py-0.5 font-mono text-[9.5px] uppercase text-emerald-300">
                        {item.fileId}
                      </span>
                      <span>{item.bullet}</span>
                    </div>
                    <button
                      type="button"
                      onClick={() => void handleRemoveLearned(item.fileId, item.bullet)}
                      title="Remove learned item"
                      className="shrink-0 rounded p-1 text-[#687080] hover:bg-rose-500/15 hover:text-rose-300"
                    >
                      <Trash2 className="h-3.5 w-3.5" />
                    </button>
                  </div>
                ))}
              </div>
            )}
          </div>
        </div>

        <div className="space-y-3 rounded-2xl border border-[#2D313A] bg-[#181B22] p-4">
          <div className="flex items-center justify-between gap-2">
            <div className="flex items-center gap-2 text-[13.5px] font-semibold text-[#ECEEF2]">
              <FileText className="h-4 w-4 text-amber-300" />
              <span>Sparky Persona & Memory Files</span>
            </div>
            <div className="flex items-center gap-1">
              {personaFiles.map((file) => (
                <button
                  key={file.id}
                  type="button"
                  onClick={() => setActivePersonaId(file.id)}
                  className={`rounded-md px-2 py-1 font-mono text-[11px] transition ${
                    activePersona?.id === file.id
                      ? "bg-amber-500/20 text-amber-200 ring-1 ring-amber-500/40"
                      : "bg-[#141518] text-[#9AA2B1] hover:text-[#ECEEF2]"
                  }`}
                >
                  {file.filename}
                </button>
              ))}
            </div>
          </div>

          {activePersona && (
            <>
              <div className="flex items-center justify-between gap-2">
                <span className="text-[11px] text-[#9AA2B1]">{activePersona.description}</span>
                <div className="flex shrink-0 items-center rounded-lg border border-[#2D313A] bg-[#141518] p-0.5 text-[10.5px]">
                  <button
                    type="button"
                    onClick={() => setPersonaEditMode(false)}
                    className={`rounded-md px-2 py-0.5 font-medium transition ${
                      !personaEditMode
                        ? "bg-sky-500/20 text-sky-200"
                        : "text-[#9AA2B1] hover:text-[#ECEEF2]"
                    }`}
                  >
                    Formatted
                  </button>
                  <button
                    type="button"
                    onClick={() => setPersonaEditMode(true)}
                    className={`rounded-md px-2 py-0.5 font-medium transition ${
                      personaEditMode
                        ? "bg-amber-500/20 text-amber-200"
                        : "text-[#9AA2B1] hover:text-[#ECEEF2]"
                    }`}
                  >
                    Edit .md
                  </button>
                </div>
              </div>
              {personaEditMode ? (
                <textarea
                  rows={9}
                  value={currentPersonaText}
                  onChange={(e) =>
                    setPersonaDrafts((prev) => ({ ...prev, [activePersona.id]: e.target.value }))
                  }
                  className="w-full rounded-xl border border-[#2D313A] bg-[#141518] p-3 font-mono text-[11.5px] leading-relaxed text-[#DCE4F0] outline-none focus:border-sky-500/50"
                />
              ) : (
                <div className="max-h-64 overflow-y-auto rounded-xl border border-[#2D313A] bg-[#141518] p-3.5 text-[12.5px]">
                  <MarkdownBlock text={currentPersonaText} />
                </div>
              )}
              <div className="flex items-center justify-between gap-2">
                <span className="truncate font-mono text-[10px] text-[#687080]">
                  {activePersona.path}
                </span>
                <div className="flex shrink-0 items-center gap-1.5">
                  <button
                    type="button"
                    onClick={() => void onResetPersonaFile(activePersona.id)}
                    className="rounded-lg border border-[#2D313A] bg-[#141518] px-2.5 py-1 text-[11px] text-[#9AA2B1] hover:text-[#ECEEF2]"
                  >
                    Reset Default
                  </button>
                  {personaEditMode && (
                    <button
                      type="button"
                      disabled={savingPersona}
                      onClick={() => void handleSaveActivePersona()}
                      className="inline-flex items-center gap-1 rounded-lg bg-sky-500 px-3 py-1 text-[11px] font-semibold text-white hover:bg-sky-400 disabled:opacity-50"
                    >
                      <Sparkles className="h-3 w-3" />
                      <span>{savingPersona ? "Saving..." : `Save ${activePersona.filename}`}</span>
                    </button>
                  )}
                </div>
              </div>
            </>
          )}
        </div>
      </div>
    </div>
  );
}
