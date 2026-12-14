import { useCallback, useEffect, useMemo, useState } from "react";
import {
  Brain,
  Check,
  ChevronDown,
  ChevronRight,
  Download,
  FileText,
  FolderPlus,
  Loader2,
  MessageSquare,
  Mic,
  PhoneCall,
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
  DEFAULT_SPARKY_LEARNING_PREFS,
  sparkyLearningDelete,
  sparkyLearningGetPrefs,
  sparkyLearningList,
  sparkyLearningReflectNow,
  sparkyLearningSetPrefs,
  sparkyProjectsListBriefs,
  sparkyProjectsScan,
  type SparkyLearningEntry,
  type SparkyLearningPrefs,
  type SparkyProjectBrief,
} from "../lib/sparkyMemory";
import {
  GEMINI_LIVE_VOICES,
  type LocalVoicePackProgress,
  type SparkyAudioProfile,
  type SparkyPersonaFile,
  type SparkyVoicePreferences,
  type SparkyVoiceStatus,
  type VoiceDescriptor,
} from "../lib/sparkyVoice";

type SparkySettingsTab = "voice" | "projects" | "learning" | "memory";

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
  { id: "clean", label: "Clean Studio", desc: "Pure neural audio" },
  { id: "warm_radio", label: "Warm Radio", desc: "Smooth bass warmth" },
  { id: "deep_broadcast", label: "Deep Broadcast", desc: "Richer low-end body" },
  { id: "vault_clean", label: "Vault Clean", desc: "Focused control-room tone" },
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
  const [activeTab, setActiveTab] = useState<SparkySettingsTab>("voice");
  const [showAudioTuning, setShowAudioTuning] = useState(false);
  const [voiceFilter, setVoiceFilter] = useState<"all" | "kokoro" | "piper">("all");
  const [activePersonaId, setActivePersonaId] = useState<string>("soul");
  const [personaDrafts, setPersonaDrafts] = useState<Record<string, string>>({});
  const [personaEditMode, setPersonaEditMode] = useState(false);
  const [savingPersona, setSavingPersona] = useState(false);
  const [learningPrefs, setLearningPrefs] = useState<SparkyLearningPrefs>(
    DEFAULT_SPARKY_LEARNING_PREFS,
  );
  const [learningHistory, setLearningHistory] = useState<SparkyLearningEntry[]>([]);
  const [projectBriefs, setProjectBriefs] = useState<SparkyProjectBrief[]>([]);
  const [reflectingNow, setReflectingNow] = useState(false);
  const [scanningProjects, setScanningProjects] = useState(false);
  const [learningStatusNote, setLearningStatusNote] = useState<string | null>(null);

  const refreshLearningData = useCallback(async () => {
    try {
      const [prefs, entries, briefs] = await Promise.all([
        sparkyLearningGetPrefs().catch(() => DEFAULT_SPARKY_LEARNING_PREFS),
        sparkyLearningList().catch(() => []),
        sparkyProjectsListBriefs().catch(() => []),
      ]);
      setLearningPrefs(prefs);
      setLearningHistory(entries);
      setProjectBriefs(briefs);
    } catch {
      return;
    }
  }, []);

  useEffect(() => {
    void refreshLearningData();
  }, [refreshLearningData]);

  const handleUpdateLearningPrefs = async (next: SparkyLearningPrefs) => {
    setLearningPrefs(next);
    try {
      const saved = await sparkyLearningSetPrefs(next);
      setLearningPrefs(saved);
    } catch {
      return;
    }
  };

  const handleReflectNow = async () => {
    setReflectingNow(true);
    setLearningStatusNote(null);
    try {
      const res = await sparkyLearningReflectNow();
      await refreshLearningData();
      setLearningStatusNote(
        res.added_count > 0
          ? `Sparky reflected and added ${res.added_count} new learning${res.added_count === 1 ? "" : "s"}${res.synced_second_brain ? " (synced to Second Brain)" : ""}.`
          : "Sparky reviewed recent Ask transcripts — already up to date.",
      );
    } catch (err) {
      setLearningStatusNote(err instanceof Error ? err.message : String(err));
    } finally {
      setReflectingNow(false);
    }
  };

  const handleScanProjectsNow = async () => {
    if (projectLocations.length === 0) {
      setLearningStatusNote("Add at least one Project Location first so Sparky can learn it.");
      return;
    }
    setScanningProjects(true);
    setLearningStatusNote(null);
    try {
      const briefs = await sparkyProjectsScan(
        projectLocations.map((p) => ({ name: p.name, path: p.path })),
      );
      setProjectBriefs(briefs);
      setLearningStatusNote(
        `Scanned ${briefs.length} project${briefs.length === 1 ? "" : "s"} and updated Sparky's memory + Second Brain.`,
      );
    } catch (err) {
      setLearningStatusNote(err instanceof Error ? err.message : String(err));
    } finally {
      setScanningProjects(false);
    }
  };

  const handleDeleteLearningEntry = async (entryId: string) => {
    setLearningStatusNote(null);
    try {
      await sparkyLearningDelete(entryId);
      setLearningHistory((prev) => prev.filter((item) => item.id !== entryId));
    } catch (err) {
      setLearningStatusNote(
        `Could not remove learning entry — try again: ${err instanceof Error ? err.message : String(err)}`,
      );
    }
  };

  const isLocalOnly = voicePrefs.voice_engine === "local_only";

  const installedPiperSet = useMemo(
    () => new Set(voiceStatus?.installed_piper_voices ?? []),
    [voiceStatus?.installed_piper_voices],
  );

  const filteredLocalVoices = useMemo(() => {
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
          <SparkyAvatar className="h-11 w-11" enableGlow={false} showShadow={false} />
          <div>
            <h2 className="text-[16px] font-semibold text-[#ECEEF2]">Sparky &amp; Voice</h2>
            <p className="text-[12.5px] text-[#9AA2B1]">
              {isLocalOnly
                ? "Offline Local Voice mode — 100% on your machine."
                : voiceStatus?.has_gemini_key
                  ? `Live Phone Call ready (${voicePrefs.live_voice_name || "Fenrir"}) with automatic offline backup.`
                  : "Connect a free Google Gemini key for Live Call, or use Offline Local Voice."}
            </p>
          </div>
        </div>
        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={onToggleListening}
            className="inline-flex items-center gap-1.5 rounded-lg bg-emerald-500 px-3.5 py-1.5 text-[12px] font-semibold text-[#0B0E14] transition hover:bg-emerald-400"
          >
            <PhoneCall className="h-3.5 w-3.5" />
            <span>{voiceListening ? "Stop Listening" : "Start Live Call"}</span>
          </button>
          {isLocalOnly && (
            <button
              type="button"
              onClick={onTestVoice}
              className="inline-flex items-center gap-1.5 rounded-lg border border-sky-500/35 bg-sky-500/15 px-3 py-1.5 text-[12px] font-medium text-sky-200 transition hover:bg-sky-500/25"
            >
              <Volume2 className="h-3.5 w-3.5" />
              <span>{voiceSpeaking ? "Speaking…" : "Test Local Voice"}</span>
            </button>
          )}
        </div>
      </div>

      <div className="flex items-center gap-1.5 rounded-xl border border-[#2D313A] bg-[#14161C] p-1">
        {(
          [
            { id: "voice", label: "Voice & Call", icon: PhoneCall },
            { id: "projects", label: `Projects & Brain (${projectLocations.length})`, icon: FolderPlus },
            { id: "learning", label: `Learning (${learningHistory.length})`, icon: Sparkles },
            { id: "memory", label: "Memory & Rules", icon: Brain },
          ] as const
        ).map((tabItem) => {
          const Icon = tabItem.icon;
          const active = activeTab === tabItem.id;
          return (
            <button
              key={tabItem.id}
              type="button"
              onClick={() => setActiveTab(tabItem.id)}
              className={`flex flex-1 items-center justify-center gap-2 rounded-lg px-3 py-2 text-[12.5px] font-medium transition ${
                active
                  ? "bg-[#222631] text-[#ECEEF2] shadow-sm"
                  : "text-[#9AA2B1] hover:text-[#ECEEF2]"
              }`}
            >
              <Icon className="h-3.5 w-3.5" />
              <span>{tabItem.label}</span>
            </button>
          );
        })}
      </div>

      {activeTab === "voice" && (
        <div className="space-y-4">
          <div className="space-y-3 rounded-2xl border border-[#2D313A] bg-[#181B22] p-4">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="text-[13.5px] font-semibold text-[#ECEEF2]">
                1. Choose How Sparky Speaks
              </div>
              <span
                className={`rounded-full px-2.5 py-0.5 text-[11px] font-semibold ${
                  !isLocalOnly && voiceStatus?.has_gemini_key
                    ? "bg-emerald-500/20 text-emerald-300"
                    : "bg-[#262A32] text-[#9AA2B1]"
                }`}
              >
                {!isLocalOnly && voiceStatus?.has_gemini_key
                  ? "Gemini Live Connected"
                  : "Local Offline Ready"}
              </span>
            </div>

            <div className="grid grid-cols-1 gap-3 md:grid-cols-2">
              <button
                type="button"
                onClick={() => onUpdateVoicePrefs({ ...voicePrefs, voice_engine: "auto" })}
                className={`rounded-xl border p-3.5 text-left transition ${
                  !isLocalOnly
                    ? "border-sky-500/60 bg-sky-500/15"
                    : "border-[#2D313A] bg-[#141518] hover:border-[#3D4350]"
                }`}
              >
                <div className="flex items-center justify-between gap-2">
                  <span className="text-[13px] font-semibold text-[#ECEEF2]">
                    Gemini Live Phone Call (Recommended)
                  </span>
                  {!isLocalOnly && <Check className="h-4 w-4 text-sky-300" />}
                </div>
                <p className="mt-1 text-[11.5px] text-[#9AA2B1]">
                  Real-time natural human voice with instant interruption using your free Google
                  Gemini key. Automatically falls back to Offline Local Voice if offline.
                </p>
              </button>

              <button
                type="button"
                onClick={() => onUpdateVoicePrefs({ ...voicePrefs, voice_engine: "local_only" })}
                className={`rounded-xl border p-3.5 text-left transition ${
                  isLocalOnly
                    ? "border-emerald-500/60 bg-emerald-500/15"
                    : "border-[#2D313A] bg-[#141518] hover:border-[#3D4350]"
                }`}
              >
                <div className="flex items-center justify-between gap-2">
                  <span className="text-[13px] font-semibold text-[#ECEEF2]">
                    100% Offline Local Voice Only
                  </span>
                  {isLocalOnly && <Check className="h-4 w-4 text-emerald-300" />}
                </div>
                <p className="mt-1 text-[11.5px] text-[#9AA2B1]">
                  Runs completely on your machine (Kokoro-82M / Piper HD + Whisper.cpp) with zero
                  cloud audio calls.
                </p>
              </button>
            </div>
          </div>

          {!isLocalOnly ? (
            <div className="space-y-3 rounded-2xl border border-[#2D313A] bg-[#181B22] p-4">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div>
                  <div className="text-[13.5px] font-semibold text-[#ECEEF2]">
                    2. Pick Sparky&apos;s Live Voice
                  </div>
                  <p className="mt-0.5 text-[11.5px] text-[#9AA2B1]">
                    Clicking a voice saves it immediately — if you&apos;re already on a Live call,
                    Sparky reconnects with the new voice right away.
                  </p>
                </div>
                <span className="rounded-md bg-emerald-500/15 px-2.5 py-1 font-mono text-[11px] font-semibold text-emerald-200">
                  Active: {voicePrefs.live_voice_name || "Fenrir"}
                </span>
              </div>

              <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4">
                {GEMINI_LIVE_VOICES.map((gv) => {
                  const selected = (voicePrefs.live_voice_name || "Fenrir") === gv.id;
                  return (
                    <button
                      key={gv.id}
                      type="button"
                      onClick={() =>
                        onUpdateVoicePrefs({ ...voicePrefs, live_voice_name: gv.id })
                      }
                      className={`rounded-xl border p-3 text-left transition ${
                        selected
                          ? "border-emerald-500/60 bg-emerald-500/15"
                          : "border-[#2D313A] bg-[#141518] hover:border-[#3D4350]"
                      }`}
                    >
                      <div className="flex items-center justify-between gap-2">
                        <span className="text-[13px] font-semibold text-[#ECEEF2]">{gv.name}</span>
                        <span className="inline-flex items-center gap-1 text-[10.5px] text-[#9AA2B1]">
                          {selected && <Check className="h-3.5 w-3.5 text-emerald-300" />}
                          <span>{gv.gender}</span>
                        </span>
                      </div>
                      <div className="mt-1 text-[11px] text-[#9AA2B1]">{gv.vibe}</div>
                    </button>
                  );
                })}
              </div>
            </div>
          ) : (
            <div className="space-y-4">
              {!voiceStatus?.installed && (
                <div className="flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-amber-500/35 bg-amber-500/10 p-4">
                  <div>
                    <div className="text-[13px] font-semibold text-amber-200">
                      Install Local Voice Pack (~495 MB, $0 Offline)
                    </div>
                    <p className="mt-0.5 text-[11.5px] text-amber-100/80">
                      {voicePackInstalling && voicePackProgress
                        ? `${voicePackProgress.message} (${voicePackProgress.percent}%)`
                        : "One-time download for offline Kokoro-82M voices and Whisper.cpp mic transcription."}
                    </p>
                  </div>
                  <button
                    type="button"
                    disabled={voicePackInstalling}
                    onClick={onInstallVoicePack}
                    className="inline-flex items-center gap-1.5 rounded-lg bg-amber-400 px-3.5 py-1.5 text-[12px] font-semibold text-[#111318] transition hover:bg-amber-300 disabled:opacity-50"
                  >
                    {voicePackInstalling ? (
                      <Loader2 className="h-3.5 w-3.5 animate-spin" />
                    ) : (
                      <Download className="h-3.5 w-3.5" />
                    )}
                    <span>{voicePackInstalling ? "Installing…" : "Install Offline Pack"}</span>
                  </button>
                </div>
              )}

              <div className="space-y-3 rounded-2xl border border-[#2D313A] bg-[#181B22] p-4">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="text-[13.5px] font-semibold text-[#ECEEF2]">
                    2. Pick Offline Local Voice ({filteredLocalVoices.length})
                  </div>
                  <div className="flex items-center gap-1 rounded-lg border border-[#2D313A] bg-[#141518] p-0.5 text-[11px]">
                    {(
                      [
                        ["all", "All"],
                        ["kokoro", "Kokoro-82M"],
                        ["piper", "Piper HD"],
                      ] as const
                    ).map(([id, label]) => (
                      <button
                        key={id}
                        type="button"
                        onClick={() => setVoiceFilter(id)}
                        className={`rounded-md px-2.5 py-1 font-medium transition ${
                          voiceFilter === id
                            ? "bg-sky-500/20 text-sky-200"
                            : "text-[#9AA2B1] hover:text-[#ECEEF2]"
                        }`}
                      >
                        {label}
                      </button>
                    ))}
                  </div>
                </div>

                <div className="grid max-h-72 grid-cols-1 gap-2 overflow-y-auto pr-1 md:grid-cols-2 xl:grid-cols-3">
                  {filteredLocalVoices.map((voice) => {
                    const isSelected = voicePrefs.voice_id === voice.id;
                    const isPiper = voice.id.startsWith("piper:");
                    const isInstalled = isPiper
                      ? installedPiperSet.has(voice.id)
                      : Boolean(voiceStatus?.tts_installed);
                    return (
                      <div
                        key={voice.id}
                        className={`flex items-center justify-between gap-2 rounded-xl border px-3 py-2.5 ${
                          isSelected
                            ? "border-emerald-500/50 bg-emerald-500/10"
                            : "border-[#2D313A] bg-[#141518]"
                        }`}
                      >
                        <div className="min-w-0">
                          <div className="truncate text-[12px] font-medium text-[#ECEEF2]">
                            {voice.name}
                          </div>
                          <div className="text-[10.5px] text-[#9AA2B1]">
                            {voice.gender} · {voice.style}
                          </div>
                        </div>
                        <div className="flex shrink-0 items-center gap-1">
                          {isInstalled ? (
                            <>
                              <button
                                type="button"
                                onClick={() => onPreviewVoice(voice.id)}
                                title={`Preview ${voice.name}`}
                                className="flex h-7 w-7 items-center justify-center rounded-lg border border-[#2D313A] bg-[#1C1F26] text-sky-300 hover:bg-sky-500/20"
                              >
                                <Play className="h-3 w-3" />
                              </button>
                              <button
                                type="button"
                                onClick={() =>
                                  onUpdateVoicePrefs({ ...voicePrefs, voice_id: voice.id })
                                }
                                className={`rounded-lg px-2.5 py-1 text-[11px] font-medium ${
                                  isSelected
                                    ? "bg-emerald-500/25 text-emerald-200"
                                    : "bg-[#202329] text-[#C5CBD6] hover:text-white"
                                }`}
                              >
                                {isSelected ? "Active" : "Use"}
                              </button>
                            </>
                          ) : isPiper ? (
                            <button
                              type="button"
                              disabled={voicePackInstalling || !voiceStatus?.tts_installed}
                              onClick={() => onInstallPiperVoice(voice.id)}
                              className="inline-flex items-center gap-1 rounded-lg border border-sky-500/35 bg-sky-500/15 px-2.5 py-1 text-[11px] font-medium text-sky-200 disabled:opacity-50"
                            >
                              <Download className="h-3 w-3" />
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

              <div className="rounded-2xl border border-[#2D313A] bg-[#181B22]">
                <button
                  type="button"
                  onClick={() => setShowAudioTuning((v) => !v)}
                  className="flex w-full items-center justify-between px-4 py-3 text-[13px] font-semibold text-[#ECEEF2]"
                >
                  <span className="inline-flex items-center gap-2">
                    <Sliders className="h-4 w-4 text-sky-400" />
                    <span>Optional Offline Audio Tuning (Speed, Pitch, EQ)</span>
                  </span>
                  {showAudioTuning ? (
                    <ChevronDown className="h-4 w-4 text-[#9AA2B1]" />
                  ) : (
                    <ChevronRight className="h-4 w-4 text-[#9AA2B1]" />
                  )}
                </button>
                {showAudioTuning && (
                  <div className="space-y-3 border-t border-[#2D313A] p-4">
                    <div className="flex items-center justify-between">
                      <div className="grid flex-1 grid-cols-2 gap-2 md:grid-cols-4">
                        {AUDIO_PROFILES.map((p) => (
                          <button
                            key={p.id}
                            type="button"
                            onClick={() =>
                              onUpdateVoicePrefs({ ...voicePrefs, audio_profile: p.id })
                            }
                            className={`rounded-lg border px-2.5 py-1.5 text-left text-[11.5px] ${
                              voicePrefs.audio_profile === p.id
                                ? "border-sky-500/50 bg-sky-500/15 text-sky-200"
                                : "border-[#2D313A] bg-[#141518] text-[#9AA2B1]"
                            }`}
                          >
                            <div className="font-medium text-[#ECEEF2]">{p.label}</div>
                            <div className="text-[10px]">{p.desc}</div>
                          </button>
                        ))}
                      </div>
                      <button
                        type="button"
                        onClick={handleResetAudio}
                        className="ml-3 inline-flex items-center gap-1 rounded-lg border border-[#2D313A] bg-[#141518] px-2.5 py-1.5 text-[11px] text-[#9AA2B1] hover:text-white"
                      >
                        <RotateCcw className="h-3 w-3" />
                        <span>Reset</span>
                      </button>
                    </div>
                    <div className="grid grid-cols-1 gap-3 md:grid-cols-3">
                      <label className="space-y-1 text-[11.5px] text-[#C5CBD6]">
                        <div className="flex justify-between">
                          <span>Speed</span>
                          <span className="font-mono text-sky-300">
                            {(1 + voicePrefs.rate_percent / 100).toFixed(2)}x
                          </span>
                        </div>
                        <input
                          type="range"
                          min={-25}
                          max={35}
                          step={5}
                          value={voicePrefs.rate_percent}
                          onChange={(e) =>
                            onUpdateVoicePrefs({
                              ...voicePrefs,
                              rate_percent: Number(e.target.value),
                            })
                          }
                          className="w-full accent-sky-400"
                        />
                      </label>
                      <label className="space-y-1 text-[11.5px] text-[#C5CBD6]">
                        <div className="flex justify-between">
                          <span>Pitch / Depth</span>
                          <span className="font-mono text-sky-300">
                            {voicePrefs.pitch_semitones} st
                          </span>
                        </div>
                        <input
                          type="range"
                          min={-4}
                          max={4}
                          step={1}
                          value={voicePrefs.pitch_semitones}
                          onChange={(e) =>
                            onUpdateVoicePrefs({
                              ...voicePrefs,
                              pitch_semitones: Number(e.target.value),
                            })
                          }
                          className="w-full accent-sky-400"
                        />
                      </label>
                      <label className="space-y-1 text-[11.5px] text-[#C5CBD6]">
                        <div className="flex justify-between">
                          <span>Volume</span>
                          <span className="font-mono text-sky-300">
                            {voicePrefs.volume_percent}%
                          </span>
                        </div>
                        <input
                          type="range"
                          min={20}
                          max={100}
                          step={5}
                          value={voicePrefs.volume_percent}
                          onChange={(e) =>
                            onUpdateVoicePrefs({
                              ...voicePrefs,
                              volume_percent: Number(e.target.value),
                            })
                          }
                          className="w-full accent-sky-400"
                        />
                      </label>
                    </div>
                  </div>
                )}
              </div>
            </div>
          )}

          <div className="space-y-3 rounded-2xl border border-[#2D313A] bg-[#181B22] p-4">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div>
                <div className="text-[13.5px] font-semibold text-[#ECEEF2]">
                  Speaking Speed ({(1 + voicePrefs.rate_percent / 100).toFixed(2)}x)
                </div>
                <p className="mt-0.5 text-[11.5px] text-[#9AA2B1]">
                  Speed up or slow down how fast Sparky talks — applies immediately on Live Calls
                  and Offline Local Voice.
                </p>
              </div>
              <div className="flex items-center gap-1">
                {[
                  { label: "0.9x", pct: -10 },
                  { label: "1.0x", pct: 0 },
                  { label: "1.15x", pct: 15 },
                  { label: "1.3x", pct: 30 },
                ].map((preset) => (
                  <button
                    key={preset.label}
                    type="button"
                    onClick={() =>
                      onUpdateVoicePrefs({ ...voicePrefs, rate_percent: preset.pct })
                    }
                    className={`rounded-lg border px-2.5 py-1 text-[11px] font-medium transition ${
                      voicePrefs.rate_percent === preset.pct
                        ? "border-sky-500/55 bg-sky-500/20 text-sky-200"
                        : "border-[#2D313A] bg-[#141518] text-[#9AA2B1] hover:text-white"
                    }`}
                  >
                    {preset.label}
                  </button>
                ))}
              </div>
            </div>
            <input
              type="range"
              min={-25}
              max={40}
              step={5}
              value={voicePrefs.rate_percent}
              onChange={(e) =>
                onUpdateVoicePrefs({
                  ...voicePrefs,
                  rate_percent: Number(e.target.value),
                })
              }
              aria-label="Sparky speaking speed"
              className="w-full accent-sky-400"
            />
          </div>

          <div className="grid grid-cols-1 gap-3 rounded-2xl border border-[#2D313A] bg-[#181B22] p-4 md:grid-cols-2">
            <label className="flex cursor-pointer items-center justify-between rounded-xl border border-[#2D313A] bg-[#141518] px-3.5 py-2.5 text-[12px]">
              <div>
                <div className="font-medium text-[#ECEEF2]">Speak Finished-Chat Summaries</div>
                <div className="text-[11px] text-[#9AA2B1]">
                  Read a brief wrap-up aloud when a background chat finishes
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

            <div className="flex items-center justify-between rounded-xl border border-[#2D313A] bg-[#141518] px-3.5 py-2.5 text-[12px]">
              <div>
                <div className="font-medium text-[#ECEEF2]">Typed Chat Replies</div>
                <div className="text-[11px] text-[#9AA2B1]">
                  Choose if typed messages outside a Live call are spoken aloud
                </div>
              </div>
              <div className="flex items-center gap-1 rounded-lg border border-[#2D313A] bg-[#181B22] p-0.5 text-[11px]">
                <button
                  type="button"
                  onClick={() => onUpdateVoicePrefs({ ...voicePrefs, response_mode: "talk" })}
                  className={`inline-flex items-center gap-1 rounded-md px-2 py-1 font-medium ${
                    voicePrefs.response_mode === "talk"
                      ? "bg-sky-500/20 text-sky-200"
                      : "text-[#9AA2B1]"
                  }`}
                >
                  <Mic className="h-3 w-3" />
                  <span>Talk</span>
                </button>
                <button
                  type="button"
                  onClick={() => onUpdateVoicePrefs({ ...voicePrefs, response_mode: "chat" })}
                  className={`inline-flex items-center gap-1 rounded-md px-2 py-1 font-medium ${
                    voicePrefs.response_mode === "chat"
                      ? "bg-sky-500/20 text-sky-200"
                      : "text-[#9AA2B1]"
                  }`}
                >
                  <MessageSquare className="h-3 w-3" />
                  <span>Quiet</span>
                </button>
              </div>
            </div>
          </div>
        </div>
      )}

      {activeTab === "projects" && (
        <div className="space-y-4">
          <div className="flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-[#2D313A] bg-[#181B22] p-4">
            <div>
              <div className="text-[13.5px] font-semibold text-[#ECEEF2]">
                Sparky Text &amp; Fallback Brain Model
              </div>
              <p className="mt-0.5 text-[11.5px] text-[#9AA2B1]">
                Used when you type to Sparky outside a Live Call or when Offline Local Voice is
                active.
              </p>
            </div>
            <SparkyModelPicker
              model={sparkyModel}
              availableModels={availableModels}
              onChange={onChangeSparkyModel}
              placement="bottom"
              align="right"
              ariaLabel="Sparky default model"
            />
          </div>

          <div className="space-y-3 rounded-2xl border border-[#2D313A] bg-[#181B22] p-4">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div>
                <div className="flex items-center gap-2 text-[13.5px] font-semibold text-[#ECEEF2]">
                  <FolderPlus className="h-4 w-4 text-emerald-400" />
                  <span>Project Locations for Chats ({projectLocations.length})</span>
                </div>
                <p className="mt-0.5 text-[11.5px] text-[#9AA2B1]">
                  Link your project folders so Sparky knows where your repos live.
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
                repository folder for Sparky.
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
                      <div className="truncate font-mono text-[10.5px] text-[#687080]">
                        {proj.path}
                      </div>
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

          <label className="flex cursor-pointer items-center justify-between rounded-2xl border border-[#2D313A] bg-[#181B22] p-4 text-[12.5px]">
            <div>
              <div className="font-semibold text-[#ECEEF2]">
                Monitor External Coding Agents (Optional)
              </div>
              <div className="mt-0.5 text-[11.5px] text-[#9AA2B1]">
                Off by default. Turn on only if you want Radar to watch local Antigravity, Claude
                Code, or Codex CLI sessions.
              </div>
            </div>
            <input
              type="checkbox"
              checked={voicePrefs.monitor_external_agents}
              onChange={(e) =>
                onUpdateVoicePrefs({ ...voicePrefs, monitor_external_agents: e.target.checked })
              }
              className="h-4 w-4 accent-violet-400"
            />
          </label>
        </div>
      )}

      {activeTab === "learning" && (
        <div className="w-full space-y-4">
          <div className="flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-[#2D313A] bg-[#181B22] p-4">
            <div>
              <div className="flex items-center gap-2 text-[13.5px] font-semibold text-[#ECEEF2]">
                <Sparkles className="h-4 w-4 text-amber-300" />
                <span>Self-Improvement &amp; Second Brain Sync</span>
              </div>
              <p className="mt-0.5 text-[11.5px] text-[#9AA2B1]">
                Pre-configured with smart defaults so Sparky automatically saves Ask history,
                reflects on transcripts, scans accessible projects, and syncs with your Second Brain.
              </p>
            </div>
            <div className="flex flex-wrap items-center gap-2">
              <button
                type="button"
                disabled={reflectingNow}
                onClick={() => void handleReflectNow()}
                className="inline-flex items-center gap-1.5 rounded-lg bg-amber-400 px-3 py-1.5 text-[12px] font-semibold text-[#0B0E14] transition hover:bg-amber-300 disabled:opacity-60"
              >
                {reflectingNow ? (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                ) : (
                  <Sparkles className="h-3.5 w-3.5" />
                )}
                <span>Reflect &amp; Learn Now</span>
              </button>
              <button
                type="button"
                disabled={scanningProjects}
                onClick={() => void handleScanProjectsNow()}
                className="inline-flex items-center gap-1.5 rounded-lg border border-emerald-500/35 bg-emerald-500/15 px-3 py-1.5 text-[12px] font-medium text-emerald-200 transition hover:bg-emerald-500/25 disabled:opacity-60"
              >
                {scanningProjects ? (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                ) : (
                  <FolderPlus className="h-3.5 w-3.5" />
                )}
                <span>Scan Projects ({projectLocations.length})</span>
              </button>
            </div>
          </div>

          {learningStatusNote && (
            <div className="rounded-xl border border-emerald-500/30 bg-emerald-500/10 px-3.5 py-2 text-[12px] text-emerald-200">
              {learningStatusNote}
            </div>
          )}

          <div className="grid w-full grid-cols-1 gap-4 xl:grid-cols-2">
            <div className="space-y-3 rounded-2xl border border-[#2D313A] bg-[#181B22] p-4">
              <div className="text-[13px] font-semibold text-[#ECEEF2]">
                Learning Model &amp; Automatic Defaults
              </div>
              <div className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-[#2D313A] bg-[#141518] px-3 py-2.5 text-[12px]">
                <div>
                  <div className="font-medium text-[#ECEEF2]">Model Used for Learning</div>
                  <div className="text-[11px] text-[#9AA2B1]">
                    Auto uses your fast Sparky Brain model (0-token local fallback offline)
                  </div>
                </div>
                <select
                  aria-label="Learning model"
                  value={learningPrefs.learning_model}
                  onChange={(e) =>
                    void handleUpdateLearningPrefs({
                      ...learningPrefs,
                      learning_model: e.target.value,
                    })
                  }
                  className="rounded-lg border border-[#2D313A] bg-[#1C1F26] px-2.5 py-1.5 text-[12px] text-[#ECEEF2] outline-none"
                >
                  <option value="">Auto (Default — Sparky Brain / Local)</option>
                  {availableModels.map((m) => (
                    <option key={m} value={m}>
                      {m}
                    </option>
                  ))}
                </select>
              </div>

              {(
                [
                  {
                    key: "auto_learn_transcripts",
                    title: "Auto-Learn from Sparky Ask Transcripts",
                    desc: "Saves durable user preferences & rules from voice and typed Sparky chats.",
                  },
                  {
                    key: "auto_self_reflect",
                    title: "Automatic Self-Reflection",
                    desc: "Reviews corrections and recent turns after calls so Sparky improves over time.",
                  },
                  {
                    key: "auto_scan_projects",
                    title: "Learn from Accessible Project Folders (0 AI Tokens)",
                    desc: "Indexes AGENTS.md, README.md, stack, and git conventions for your linked folders.",
                  },
                  {
                    key: "sync_second_brain",
                    title: "Two-Way Sync with DarkHorse Second Brain",
                    desc: "Stores learnings & project briefs in MemoryStore so all chats and the Memory Graph share them.",
                  },
                ] as const
              ).map((item) => (
                <label
                  key={item.key}
                  className="flex cursor-pointer items-center justify-between gap-3 rounded-xl border border-[#2D313A] bg-[#141518] px-3 py-2 text-[12px]"
                >
                  <div>
                    <div className="font-medium text-[#ECEEF2]">{item.title}</div>
                    <div className="text-[11px] text-[#9AA2B1]">{item.desc}</div>
                  </div>
                  <input
                    type="checkbox"
                    checked={learningPrefs[item.key]}
                    onChange={(e) =>
                      void handleUpdateLearningPrefs({
                        ...learningPrefs,
                        [item.key]: e.target.checked,
                      })
                    }
                    className="h-4 w-4 accent-emerald-400"
                  />
                </label>
              ))}
            </div>

            <div className="space-y-3 rounded-2xl border border-[#2D313A] bg-[#181B22] p-4">
              <div className="flex items-center justify-between">
                <div className="text-[13px] font-semibold text-[#ECEEF2]">
                  Learned Project Knowledge ({projectBriefs.length})
                </div>
                <span className="text-[11px] text-[#8E96A5]">0 idle tokens</span>
              </div>
              {projectBriefs.length === 0 ? (
                <div className="rounded-xl border border-dashed border-[#2D313A] bg-[#141518] p-3 text-[12px] text-[#687080]">
                  No projects scanned yet. Click &ldquo;Scan Projects&rdquo; above or ask Sparky to
                  learn a project folder.
                </div>
              ) : (
                <div className="max-h-64 space-y-2 overflow-y-auto pr-1">
                  {projectBriefs.map((brief) => (
                    <div
                      key={brief.slug}
                      className="rounded-xl border border-[#2D313A] bg-[#141518] px-3 py-2"
                    >
                      <div className="flex items-center justify-between gap-2">
                        <span className="text-[12.5px] font-medium text-[#ECEEF2]">
                          {brief.name}
                        </span>
                        <span className="rounded-full bg-emerald-500/15 px-2 py-0.5 text-[10px] font-medium text-emerald-300">
                          {brief.second_brain_id ? "Second Brain Synced" : "Local Brief"}
                        </span>
                      </div>
                      <div className="mt-0.5 text-[11px] text-[#9AA2B1]">{brief.summary}</div>
                      <div className="mt-0.5 truncate font-mono text-[10px] text-[#687080]">
                        {brief.path}
                      </div>
                    </div>
                  ))}
                </div>
              )}
            </div>
          </div>

          <div className="space-y-3 rounded-2xl border border-[#2D313A] bg-[#181B22] p-4">
            <div className="flex items-center justify-between">
              <div className="text-[13px] font-semibold text-[#ECEEF2]">
                Learning &amp; Self-Reflection History ({learningHistory.length})
              </div>
              <span className="text-[11px] text-[#8E96A5]">
                Newest first · removing an item also removes it from Second Brain
              </span>
            </div>
            {learningHistory.length === 0 ? (
              <div className="rounded-xl border border-dashed border-[#2D313A] bg-[#141518] p-3 text-[12px] text-[#687080]">
                No learning or self-reflection entries recorded yet. Talk or chat with Sparky, then
                he will automatically reflect and log improvements here.
              </div>
            ) : (
              <div className="max-h-80 space-y-2 overflow-y-auto pr-1">
                {learningHistory.map((entry) => (
                  <div
                    key={entry.id}
                    className="flex items-start justify-between gap-3 rounded-xl border border-[#2D313A] bg-[#141518] px-3 py-2.5"
                  >
                    <div className="min-w-0 space-y-1">
                      <div className="flex flex-wrap items-center gap-1.5 text-[10.5px]">
                        <span className="rounded bg-amber-500/15 px-1.5 py-0.5 font-semibold uppercase text-amber-300">
                          {entry.source}
                        </span>
                        {entry.second_brain_id && (
                          <span className="rounded bg-sky-500/15 px-1.5 py-0.5 font-medium text-sky-300">
                            Second Brain
                          </span>
                        )}
                        {entry.project && (
                          <span className="rounded bg-emerald-500/15 px-1.5 py-0.5 font-medium text-emerald-300">
                            {entry.project}
                          </span>
                        )}
                        <span className="text-[#687080]">
                          {new Date(entry.timestamp).toLocaleString()}
                        </span>
                      </div>
                      <div className="text-[12.5px] font-medium text-[#ECEEF2]">
                        {entry.summary}
                      </div>
                      {entry.reflection && (
                        <div className="text-[11.5px] text-[#9AA2B1]">
                          Reflection: {entry.reflection}
                        </div>
                      )}
                    </div>
                    <button
                      type="button"
                      onClick={() => void handleDeleteLearningEntry(entry.id)}
                      title="Remove learning entry"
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
      )}

      {activeTab === "memory" && (
        <div className="grid w-full grid-cols-1 gap-4 xl:grid-cols-2">
          <div className="space-y-3 rounded-2xl border border-[#2D313A] bg-[#181B22] p-4">
            <div className="flex items-center gap-2 text-[13.5px] font-semibold text-[#ECEEF2]">
              <Brain className="h-4 w-4 text-emerald-400" />
              <span>Continuous Self-Learning</span>
            </div>
            <div className="space-y-2 text-[12px]">
              <label className="flex cursor-pointer items-center justify-between rounded-xl border border-[#2D313A] bg-[#141518] px-3 py-2">
                <div>
                  <div className="font-medium text-[#ECEEF2]">Auto-Learn Preferences &amp; Rules</div>
                  <div className="text-[11px] text-[#9AA2B1]">
                    Saves &ldquo;remember…&rdquo;, &ldquo;always…&rdquo;, &ldquo;never…&rdquo; into
                    MEMORY.md / RULES.md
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
                  <div className="font-medium text-[#ECEEF2]">Auto-Tune Voice From Feedback</div>
                  <div className="text-[11px] text-[#9AA2B1]">
                    Adapts voice settings when you ask Sparky to change tone or mode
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
            </div>

            <div className="space-y-1.5">
              <div className="text-[11.5px] font-medium text-[#C5CBD6]">
                Auto-Learned Items ({learnedItems.length})
              </div>
              {learnedItems.length === 0 ? (
                <div className="rounded-xl border border-dashed border-[#2D313A] bg-[#141518] p-3 text-[11.5px] text-[#687080]">
                  No auto-learned preferences yet.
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
                <span>Sparky Persona &amp; Memory Files</span>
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
                      className={`rounded-md px-2 py-0.5 font-medium ${
                        !personaEditMode ? "bg-sky-500/20 text-sky-200" : "text-[#9AA2B1]"
                      }`}
                    >
                      Formatted
                    </button>
                    <button
                      type="button"
                      onClick={() => setPersonaEditMode(true)}
                      className={`rounded-md px-2 py-0.5 font-medium ${
                        personaEditMode ? "bg-amber-500/20 text-amber-200" : "text-[#9AA2B1]"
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
                      <span>{savingPersona ? "Saving…" : `Save ${activePersona.filename}`}</span>
                    </button>
                  )}
                </div>
              </>
            )}
          </div>
        </div>
      )}
    </div>
  );
}
