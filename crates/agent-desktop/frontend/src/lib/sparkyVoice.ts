export type VoiceProviderKind = "kokoro_local" | "edge_neural" | "local_fallback" | "external_command";

export interface VoiceDescriptor {
  id: string;
  name: string;
  locale: string;
  gender: string;
  style: string;
  provider: VoiceProviderKind;
}

export type SparkyResponseMode = "talk" | "chat";
export type SparkyAudioProfile = "clean" | "warm_radio" | "deep_broadcast" | "vault_clean";
export type SparkyVoiceEngineMode = "auto" | "gemini_live" | "local_only";

export interface GeminiLiveVoiceOption {
  id: string;
  name: string;
  vibe: string;
  gender: "Male" | "Female";
}

export const GEMINI_LIVE_VOICES: GeminiLiveVoiceOption[] = [
  { id: "Fenrir", name: "Fenrir", vibe: "Warm, grounded conversational male (Default)", gender: "Male" },
  { id: "Puck", name: "Puck", vibe: "Upbeat, lively, expressive male", gender: "Male" },
  { id: "Charon", name: "Charon", vibe: "Deep, calm control-room male", gender: "Male" },
  { id: "Orus", name: "Orus", vibe: "Steady, resonant studio male", gender: "Male" },
  { id: "Aoede", name: "Aoede", vibe: "Warm, natural expressive female", gender: "Female" },
  { id: "Kore", name: "Kore", vibe: "Clear, crisp, friendly female", gender: "Female" },
  { id: "Zephyr", name: "Zephyr", vibe: "Bright, relaxed conversational female", gender: "Female" },
];

export interface SparkyVoicePreferences {
  muted: boolean;
  speak_proactive_alerts: boolean;
  voice_id: string;
  rate_percent: number;
  conversation_mode: boolean;
  push_to_talk_hotkey: string;
  response_mode: SparkyResponseMode;
  audio_profile: SparkyAudioProfile;
  pitch_semitones: number;
  bass_db: number;
  presence_db: number;
  volume_percent: number;
  auto_learn: boolean;
  auto_tune_audio: boolean;
  monitor_external_agents: boolean;
  voice_engine: SparkyVoiceEngineMode;
  live_voice_name: string;
}

export interface SparkySynthesizedAudio {
  audio_base64: string;
  mime_type: string;
  provider_used: VoiceProviderKind;
  cleaned_text: string;
}

export type SttProviderKind = "whisper_local" | "whisper_cli";

export interface SparkyTranscribedSpeech {
  text: string;
  provider_used: SttProviderKind;
}

export interface SparkyVoiceStatus {
  installed: boolean;
  tts_installed: boolean;
  stt_installed: boolean;
  install_dir: string;
  tts_label: string;
  stt_provider: SttProviderKind;
  stt_label: string;
  installed_piper_voices: string[];
  has_gemini_key?: boolean;
}

export interface LocalVoicePackProgress {
  stage: string;
  message: string;
  downloaded_bytes: number;
  total_bytes: number;
  percent: number;
}

export interface SparkyInboxEntry {
  id: string;
  message: string;
  source: string;
  session_id?: string | null;
  title?: string | null;
  priority: "normal" | "urgent";
  created_at: string;
}

export type AntigravitySessionStatus = "active" | "finished" | "stalled" | "idle";

export interface AntigravitySessionSummary {
  conversation_id: string;
  source?: string;
  title: string;
  status: AntigravitySessionStatus;
  last_activity_at: string;
  last_activity_epoch_secs: number;
  last_event_summary: string;
  transcript_path: string;
}

export interface AntigravitySessionAlert {
  conversation_id: string;
  title: string;
  previous_status: AntigravitySessionStatus;
  status: AntigravitySessionStatus;
  message: string;
  detected_at: string;
}

export interface SparkyPersonaFile {
  id: string;
  filename: string;
  title: string;
  description: string;
  path: string;
  content: string;
}

export const DEFAULT_SPARKY_VOICE_PREFS: SparkyVoicePreferences = {
  muted: false,
  speak_proactive_alerts: false,
  voice_id: "kokoro:am_michael",
  rate_percent: 0,
  conversation_mode: false,
  push_to_talk_hotkey: "Alt+V",
  response_mode: "talk",
  audio_profile: "clean",
  pitch_semitones: 0,
  bass_db: 0,
  presence_db: 0,
  volume_percent: 100,
  auto_learn: true,
  auto_tune_audio: true,
  monitor_external_agents: false,
  voice_engine: "auto",
  live_voice_name: "Fenrir",
};

export const FALLBACK_NEURAL_VOICES: VoiceDescriptor[] = [
  {
    id: "kokoro:am_michael",
    name: "Michael (Deep, Calm American)",
    locale: "en-US",
    gender: "Male",
    style: "Natural",
    provider: "kokoro_local",
  },
  {
    id: "kokoro:am_adam",
    name: "Adam (Low, Measured American)",
    locale: "en-US",
    gender: "Male",
    style: "Measured",
    provider: "kokoro_local",
  },
  {
    id: "kokoro:am_fenrir",
    name: "Fenrir (Heavy Bass American)",
    locale: "en-US",
    gender: "Male",
    style: "Deep",
    provider: "kokoro_local",
  },
  {
    id: "kokoro:am_echo",
    name: "Echo (Crisp, Neutral American)",
    locale: "en-US",
    gender: "Male",
    style: "Neutral",
    provider: "kokoro_local",
  },
  {
    id: "kokoro:am_eric",
    name: "Eric (Relaxed American)",
    locale: "en-US",
    gender: "Male",
    style: "Conversational",
    provider: "kokoro_local",
  },
  {
    id: "kokoro:af_heart",
    name: "Heart (Warm, Natural American)",
    locale: "en-US",
    gender: "Female",
    style: "Natural",
    provider: "kokoro_local",
  },
  {
    id: "kokoro:af_sarah",
    name: "Sarah (Clear, Calm American)",
    locale: "en-US",
    gender: "Female",
    style: "Clear",
    provider: "kokoro_local",
  },
  {
    id: "kokoro:af_bella",
    name: "Bella (Smooth American)",
    locale: "en-US",
    gender: "Female",
    style: "Smooth",
    provider: "kokoro_local",
  },
  {
    id: "kokoro:af_nicole",
    name: "Nicole (Soft, Understated American)",
    locale: "en-US",
    gender: "Female",
    style: "Soft",
    provider: "kokoro_local",
  },
  {
    id: "kokoro:bm_lewis",
    name: "Lewis (Low British)",
    locale: "en-GB",
    gender: "Male",
    style: "British",
    provider: "kokoro_local",
  },
  {
    id: "kokoro:bm_george",
    name: "George (Formal British)",
    locale: "en-GB",
    gender: "Male",
    style: "British",
    provider: "kokoro_local",
  },
  {
    id: "piper:en_US-ryan-high",
    name: "Ryan High (Piper — Deep Studio American)",
    locale: "en-US",
    gender: "Male",
    style: "Piper HD",
    provider: "kokoro_local",
  },
  {
    id: "piper:en_US-joe-medium",
    name: "Joe (Piper — Calm, Grounded American)",
    locale: "en-US",
    gender: "Male",
    style: "Piper",
    provider: "kokoro_local",
  },
  {
    id: "piper:en_US-lessac-high",
    name: "Lessac High (Piper — Crisp Studio American)",
    locale: "en-US",
    gender: "Female",
    style: "Piper HD",
    provider: "kokoro_local",
  },
  {
    id: "piper:en_GB-northern_english_male-medium",
    name: "Northern Male (Piper — Deep Understated UK)",
    locale: "en-GB",
    gender: "Male",
    style: "Piper",
    provider: "kokoro_local",
  },
];

export function cleanTextForSpeech(raw: string): string {
  let text = raw
    .replace(/\[SPARKY_ALL_CHATS_CONTEXT\][\s\S]*?\[\/SPARKY_ALL_CHATS_CONTEXT\]/g, " ")
    .replace(/\[SPARKY_SIMPLE_CHAT\][\s\S]*?\[\/SPARKY_SIMPLE_CHAT\]/g, " ")
    .replace(/\[\/?SPARKY_[A-Z0-9_]+\]/g, " ");

  text = text.replace(/```[\s\S]*?```/g, " code snippet. ");
  text = text.replace(/~~~[\s\S]*?~~~/g, " code snippet. ");
  text = text.replace(/!\[[^\]]*\]\([^)]*\)/g, " ");
  text = text.replace(/\[([^\]]+)\]\(([^)]+)\)/g, "$1");
  text = text.replace(/https?:\/\/\S+/g, "a link");
  text = text.replace(/^#{1,6}\s+/gm, "");
  text = text.replace(/^>\s?/gm, "");
  text = text.replace(/^[\t ]*[-*+]\s+/gm, "");
  text = text.replace(/^[\t ]*\d+[.)]\s+/gm, "");
  text = text.replace(/[`*~|]/g, " ");
  text = text.replace(/__/g, "");
  return text.replace(/\s+/g, " ").trim().slice(0, 4000);
}

export function splitSpeechSentences(cleaned: string): string[] {
  const trimmed = cleaned.trim();
  if (!trimmed) return [];
  const parts = trimmed.split(/(?<=[.!?])\s+(?=[A-Z0-9"'])/);
  const out: string[] = [];
  for (const part of parts) {
    const s = part.trim();
    if (!s) continue;
    if (s.length <= 220) {
      out.push(s);
    } else {
      let buf = "";
      for (const word of s.split(/\s+/)) {
        if (buf && buf.length + 1 + word.length > 220) {
          out.push(buf.trim());
          buf = word;
        } else {
          buf = buf ? `${buf} ${word}` : word;
        }
      }
      if (buf.trim()) out.push(buf.trim());
    }
  }
  return out;
}

export function matchesHotkey(
  event: Pick<KeyboardEvent, "key" | "altKey" | "ctrlKey" | "metaKey" | "shiftKey">,
  hotkey: string,
): boolean {
  const parts = hotkey
    .split("+")
    .map((p) => p.trim().toLowerCase())
    .filter(Boolean);
  if (parts.length === 0) return false;
  const needAlt = parts.includes("alt");
  const needCtrl = parts.includes("ctrl") || parts.includes("control");
  const needMeta = parts.includes("meta") || parts.includes("cmd");
  const needShift = parts.includes("shift");
  const mainKey = parts.find(
    (p) => !["alt", "ctrl", "control", "meta", "cmd", "shift"].includes(p),
  );
  if (!mainKey) return false;
  return (
    event.altKey === needAlt &&
    event.ctrlKey === needCtrl &&
    event.metaKey === needMeta &&
    event.shiftKey === needShift &&
    event.key.toLowerCase() === mainKey
  );
}

export function extractReadyStreamingSentences(
  rawText: string,
  alreadyQueuedCount: number,
  flushAll: boolean,
): string[] {
  const cleaned = cleanTextForSpeech(rawText);
  if (!cleaned) return [];
  const all = splitSpeechSentences(cleaned);
  if (all.length === 0) return [];
  const completeCount = flushAll
    ? all.length
    : /[.!?]["')\]]*$/.test(cleaned)
      ? all.length
      : Math.max(0, all.length - 1);
  if (completeCount <= alreadyQueuedCount) return [];
  return all.slice(alreadyQueuedCount, completeCount);
}

export type SynthesizeFn = (
  text: string,
  voiceId?: string,
  ratePercent?: number,
) => Promise<SparkySynthesizedAudio>;

export class SparkyVoicePlayer {
  private generation = 0;
  private currentAudio: HTMLAudioElement | null = null;
  private speaking = false;
  private readonly synthesize: SynthesizeFn;
  private readonly onSpeakingChange?: (speaking: boolean) => void;
  private readonly onNaturalFinish?: () => void;
  private readonly onOutputLevel?: (level: number) => void;
  private streamQueue: string[] = [];
  private streamQueuedCount = 0;
  private streamFinalized = false;
  private streamRunning = false;
  private streamPrefs: (Partial<SparkyVoicePreferences> & Pick<SparkyVoicePreferences, "voice_id" | "rate_percent">) | null = null;

  constructor(opts: {
    synthesize: SynthesizeFn;
    onSpeakingChange?: (speaking: boolean) => void;
    onNaturalFinish?: () => void;
    onOutputLevel?: (level: number) => void;
  }) {
    this.synthesize = opts.synthesize;
    this.onSpeakingChange = opts.onSpeakingChange;
    this.onNaturalFinish = opts.onNaturalFinish;
    this.onOutputLevel = opts.onOutputLevel;
  }

  isSpeaking(): boolean {
    return this.speaking;
  }

  private audioCtx: AudioContext | null = null;
  private activeSource: AudioBufferSourceNode | null = null;

  stop(): void {
    this.generation += 1;
    this.streamQueue = [];
    this.streamQueuedCount = 0;
    this.streamFinalized = false;
    this.streamRunning = false;
    this.onOutputLevel?.(0);
    if (this.activeSource) {
      try {
        this.activeSource.stop();
        this.activeSource.disconnect();
      } catch {
        void 0;
      }
      this.activeSource = null;
    }
    if (this.currentAudio) {
      try {
        this.currentAudio.pause();
        this.currentAudio.src = "";
      } catch {
        void 0;
      }
      this.currentAudio = null;
    }
    if (this.speaking) {
      this.speaking = false;
      this.onSpeakingChange?.(false);
    }
  }

  startStreamingTurn(): void {
    this.stop();
    this.streamQueue = [];
    this.streamQueuedCount = 0;
    this.streamFinalized = false;
    this.streamRunning = false;
  }

  enqueueStreamingText(
    fullRawText: string,
    prefs: Partial<SparkyVoicePreferences> & Pick<SparkyVoicePreferences, "voice_id" | "rate_percent">,
    flushAll = false,
  ): void {
    this.streamPrefs = prefs;
    const ready = extractReadyStreamingSentences(fullRawText, this.streamQueuedCount, flushAll);
    if (ready.length > 0) {
      this.streamQueuedCount += ready.length;
      this.streamQueue.push(...ready);
    }
    if (flushAll) {
      this.streamFinalized = true;
    }
    if (!this.streamRunning && this.streamQueue.length > 0) {
      void this.drainStreamQueue(this.generation);
    } else if (flushAll && !this.streamRunning && this.streamQueue.length === 0 && this.speaking) {
      this.speaking = false;
      this.onSpeakingChange?.(false);
      this.onNaturalFinish?.();
    }
  }

  private async drainStreamQueue(myGen: number): Promise<void> {
    this.streamRunning = true;
    if (!this.speaking) {
      this.speaking = true;
      this.onSpeakingChange?.(true);
    }
    try {
      while (this.generation === myGen) {
        const nextSentence = this.streamQueue.shift();
        if (!nextSentence) {
          if (this.streamFinalized) break;
          await new Promise((r) => setTimeout(r, 45));
          continue;
        }
        const prefs = this.streamPrefs ?? { voice_id: DEFAULT_SPARKY_VOICE_PREFS.voice_id, rate_percent: 0 };
        const audioPayload = await this.synthesize(nextSentence, prefs.voice_id, prefs.rate_percent);
        if (this.generation !== myGen) return;
        await this.playAudioData(audioPayload, myGen, prefs);
      }
      if (this.generation === myGen) {
        this.streamRunning = false;
        this.speaking = false;
        this.onOutputLevel?.(0);
        this.onSpeakingChange?.(false);
        this.onNaturalFinish?.();
      }
    } catch {
      if (this.generation === myGen) {
        this.streamRunning = false;
        this.speaking = false;
        this.onOutputLevel?.(0);
        this.onSpeakingChange?.(false);
      }
    }
  }

  async speak(
    rawText: string,
    prefs: Partial<SparkyVoicePreferences> & Pick<SparkyVoicePreferences, "voice_id" | "rate_percent">,
  ): Promise<void> {
    const cleaned = cleanTextForSpeech(rawText);
    const sentences = splitSpeechSentences(cleaned);
    if (sentences.length === 0) return;

    this.stop();
    const myGen = this.generation;
    this.speaking = true;
    this.onSpeakingChange?.(true);

    try {
      let nextPromise: Promise<SparkySynthesizedAudio> | null = this.synthesize(
        sentences[0],
        prefs.voice_id,
        prefs.rate_percent,
      );

      for (let i = 0; i < sentences.length; i += 1) {
        if (this.generation !== myGen) return;
        const currentPromise = nextPromise;
        nextPromise =
          i + 1 < sentences.length
            ? this.synthesize(sentences[i + 1], prefs.voice_id, prefs.rate_percent)
            : null;
        if (!currentPromise) break;
        const audioPayload = await currentPromise;
        if (this.generation !== myGen) return;
        await this.playAudioData(audioPayload, myGen, prefs);
      }

      if (this.generation === myGen) {
        this.speaking = false;
        this.onSpeakingChange?.(false);
        this.onNaturalFinish?.();
      }
    } catch {
      if (this.generation === myGen) {
        this.speaking = false;
        this.onSpeakingChange?.(false);
      }
    }
  }

  private async playAudioData(
    payload: SparkySynthesizedAudio,
    myGen: number,
    prefs: Partial<SparkyVoicePreferences>,
  ): Promise<void> {
    if (this.generation !== myGen) return;
    const AudioCtxCtor =
      typeof window !== "undefined"
        ? window.AudioContext ??
          (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext
        : undefined;

    if (AudioCtxCtor && typeof atob === "function") {
      try {
        if (!this.audioCtx || this.audioCtx.state === "closed") {
          this.audioCtx = new AudioCtxCtor();
        }
        if (this.audioCtx.state === "suspended") {
          await this.audioCtx.resume();
        }
        const binary = atob(payload.audio_base64);
        const bytes = new Uint8Array(binary.length);
        for (let i = 0; i < binary.length; i += 1) {
          bytes[i] = binary.charCodeAt(i);
        }
        const decoded = await this.audioCtx.decodeAudioData(bytes.buffer.slice(0));
        if (this.generation !== myGen) return;

        await new Promise<void>((resolve) => {
          const ctx = this.audioCtx;
          if (!ctx || this.generation !== myGen) {
            resolve();
            return;
          }
          const source = ctx.createBufferSource();
          source.buffer = decoded;
          if (typeof source.detune !== "undefined" && prefs.pitch_semitones) {
            source.detune.value = Math.max(-4, Math.min(4, prefs.pitch_semitones)) * 100;
          }

          let profileBass = 0;
          let profilePresence = 0;
          let lowpassFreq = 16000;
          let highpassFreq = 60;
          if (prefs.audio_profile === "warm_radio") {
            profileBass = 3;
            profilePresence = 1.5;
            lowpassFreq = 7500;
            highpassFreq = 85;
          } else if (prefs.audio_profile === "deep_broadcast") {
            profileBass = 4.5;
            profilePresence = 2;
            lowpassFreq = 6500;
            highpassFreq = 75;
          } else if (prefs.audio_profile === "vault_clean") {
            profileBass = 2.5;
            profilePresence = 2.5;
            lowpassFreq = 4600;
            highpassFreq = 120;
          }

          const hp = ctx.createBiquadFilter();
          hp.type = "highpass";
          hp.frequency.value = highpassFreq;

          const lowShelf = ctx.createBiquadFilter();
          lowShelf.type = "lowshelf";
          lowShelf.frequency.value = 210;
          lowShelf.gain.value = Math.max(-8, Math.min(8, profileBass + (prefs.bass_db || 0)));

          const presence = ctx.createBiquadFilter();
          presence.type = "peaking";
          presence.frequency.value = 2400;
          presence.Q.value = 1.1;
          presence.gain.value = Math.max(
            -8,
            Math.min(8, profilePresence + (prefs.presence_db || 0)),
          );

          const lp = ctx.createBiquadFilter();
          lp.type = "lowpass";
          lp.frequency.value = lowpassFreq;

          const comp = ctx.createDynamicsCompressor();
          comp.threshold.value = -16;
          comp.knee.value = 16;
          comp.ratio.value = 2.4;
          comp.attack.value = 0.008;
          comp.release.value = 0.18;

          const gain = ctx.createGain();
          gain.gain.value = Math.max(0, Math.min(1, (prefs.volume_percent ?? 100) / 100));

          source.connect(hp);
          hp.connect(lowShelf);
          lowShelf.connect(presence);
          presence.connect(lp);
          lp.connect(comp);
          comp.connect(gain);
          gain.connect(ctx.destination);

          this.activeSource = source;
          source.onended = () => {
            if (this.activeSource === source) {
              this.activeSource = null;
            }
            resolve();
          };
          source.start(0);
        });
        return;
      } catch {
        void 0;
      }
    }

    await new Promise<void>((resolve) => {
      if (typeof Audio === "undefined" || this.generation !== myGen) {
        resolve();
        return;
      }
      const audio = new Audio(`data:${payload.mime_type};base64,${payload.audio_base64}`);
      this.currentAudio = audio;
      const done = () => {
        if (this.currentAudio === audio) {
          this.currentAudio = null;
        }
        resolve();
      };
      audio.onended = done;
      audio.onerror = done;
      audio.play().catch(done);
    });
  }
}

export interface SpeechSessionHandle {
  stop: () => void;
  cancel: () => void;
}

export function isMicCaptureSupported(): boolean {
  return (
    typeof navigator !== "undefined" &&
    typeof navigator.mediaDevices?.getUserMedia === "function" &&
    typeof window !== "undefined" &&
    typeof (window.AudioContext || (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext) === "function"
  );
}

export function encodeMonoPcm16Wav(
  chunks: Float32Array[],
  inputSampleRate: number,
  targetSampleRate = 16000,
): Uint8Array {
  let totalInput = 0;
  for (const c of chunks) totalInput += c.length;
  const merged = new Float32Array(totalInput);
  let offset = 0;
  for (const c of chunks) {
    merged.set(c, offset);
    offset += c.length;
  }

  let samples = merged;
  let rate = inputSampleRate;
  if (inputSampleRate > targetSampleRate && targetSampleRate > 0) {
    const ratio = inputSampleRate / targetSampleRate;
    const outLen = Math.max(1, Math.floor(merged.length / ratio));
    const downsampled = new Float32Array(outLen);
    for (let i = 0; i < outLen; i += 1) {
      const start = Math.floor(i * ratio);
      const end = Math.min(merged.length, Math.floor((i + 1) * ratio));
      let sum = 0;
      let count = 0;
      for (let j = start; j < end; j += 1) {
        sum += merged[j];
        count += 1;
      }
      downsampled[i] = count > 0 ? sum / count : 0;
    }
    samples = downsampled;
    rate = targetSampleRate;
  }

  const dataBytes = samples.length * 2;
  const buffer = new ArrayBuffer(44 + dataBytes);
  const view = new DataView(buffer);
  const writeAscii = (pos: number, str: string) => {
    for (let i = 0; i < str.length; i += 1) {
      view.setUint8(pos + i, str.charCodeAt(i));
    }
  };

  writeAscii(0, "RIFF");
  view.setUint32(4, 36 + dataBytes, true);
  writeAscii(8, "WAVE");
  writeAscii(12, "fmt ");
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true);
  view.setUint16(22, 1, true);
  view.setUint32(24, rate, true);
  view.setUint32(28, rate * 2, true);
  view.setUint16(32, 2, true);
  view.setUint16(34, 16, true);
  writeAscii(36, "data");
  view.setUint32(40, dataBytes, true);

  let pos = 44;
  for (let i = 0; i < samples.length; i += 1) {
    const clamped = Math.max(-1, Math.min(1, samples[i]));
    const int16 = clamped < 0 ? Math.round(clamped * 0x8000) : Math.round(clamped * 0x7fff);
    view.setInt16(pos, int16, true);
    pos += 2;
  }
  return new Uint8Array(buffer);
}

function uint8ToBase64(bytes: Uint8Array): string {
  const chunkSize = 0x8000;
  let binary = "";
  for (let i = 0; i < bytes.length; i += chunkSize) {
    const slice = bytes.subarray(i, Math.min(bytes.length, i + chunkSize));
    binary += String.fromCharCode(...slice);
  }
  return btoa(binary);
}

export function startAudioVoiceCapture(opts: {
  transcribe: (audioBase64: string) => Promise<SparkyTranscribedSpeech>;
  autoStopOnSilence?: boolean;
  onStatus?: (status: string) => void;
  onLevel?: (level: number) => void;
  onFinal: (text: string) => void;
  onError?: (message: string) => void;
  onEnd?: () => void;
}): SpeechSessionHandle | null {
  if (!isMicCaptureSupported()) return null;

  const AudioCtxCtor =
    window.AudioContext ||
    (window as unknown as { webkitAudioContext: typeof AudioContext }).webkitAudioContext;

  let stream: MediaStream | null = null;
  let audioCtx: AudioContext | null = null;
  let source: MediaStreamAudioSourceNode | null = null;
  let processor: ScriptProcessorNode | null = null;
  let silenceGain: GainNode | null = null;
  let maxTimer: number | null = null;

  const chunks: Float32Array[] = [];
  let sampleRate = 16000;
  let closed = false;
  let cancelled = false;
  let heardSpeech = false;
  let speechFrames = 0;
  let lastVoiceAt = 0;
  let lastLevelEmit = 0;
  let lastLevelValue = -1;

  const cleanupAudio = () => {
    if (maxTimer !== null) {
      window.clearTimeout(maxTimer);
      maxTimer = null;
    }
    try {
      processor?.disconnect();
    } catch {
      void 0;
    }
    try {
      source?.disconnect();
    } catch {
      void 0;
    }
    try {
      silenceGain?.disconnect();
    } catch {
      void 0;
    }
    processor = null;
    source = null;
    silenceGain = null;
    if (stream) {
      for (const track of stream.getTracks()) track.stop();
      stream = null;
    }
    if (audioCtx) {
      void audioCtx.close().catch(() => {});
      audioCtx = null;
    }
  };

  let ended = false;
  const emitEndOnce = () => {
    if (ended) return;
    ended = true;
    opts.onEnd?.();
  };

  const finishAndTranscribe = () => {
    if (closed) {
      if (cancelled) emitEndOnce();
      return;
    }
    closed = true;
    opts.onLevel?.(0);
    cleanupAudio();

    if (cancelled) {
      emitEndOnce();
      return;
    }

    if (chunks.length === 0) {
      opts.onError?.("No audio captured from microphone.");
      emitEndOnce();
      return;
    }

    opts.onStatus?.("Transcribing...");
    const wavBytes = encodeMonoPcm16Wav(chunks, sampleRate, 16000);
    const wavBase64 = uint8ToBase64(wavBytes);
    void opts
      .transcribe(wavBase64)
      .then((res) => {
        if (cancelled) return;
        const text = res.text.trim();
        if (text) {
          opts.onFinal(text);
        } else {
          opts.onError?.("Didn't catch any speech — try speaking a little closer to your mic.");
        }
      })
      .catch((err) => {
        if (cancelled) return;
        opts.onError?.(err instanceof Error ? err.message : String(err));
      })
      .finally(() => {
        emitEndOnce();
      });
  };

  opts.onStatus?.("Listening... speak now (click Mic to stop)");

  void navigator.mediaDevices
    .getUserMedia({
      audio: {
        echoCancellation: true,
        noiseSuppression: true,
        autoGainControl: true,
      },
    })
    .then((mediaStream) => {
      if (closed || cancelled) {
        for (const track of mediaStream.getTracks()) track.stop();
        return;
      }
      stream = mediaStream;
      audioCtx = new AudioCtxCtor();
      sampleRate = audioCtx.sampleRate || 48000;
      source = audioCtx.createMediaStreamSource(mediaStream);
      processor = audioCtx.createScriptProcessor(4096, 1, 1);
      silenceGain = audioCtx.createGain();
      silenceGain.gain.value = 0;

      processor.onaudioprocess = (ev) => {
        if (closed || cancelled) return;
        const input = ev.inputBuffer.getChannelData(0);
        const copy = new Float32Array(input.length);
        copy.set(input);
        chunks.push(copy);

        let sumSq = 0;
        for (let i = 0; i < input.length; i += 1) {
          sumSq += input[i] * input[i];
        }
        const rms = Math.sqrt(sumSq / Math.max(1, input.length));
        const now = Date.now();
        if (now - lastLevelEmit >= 160) {
          const nextLvl = Math.min(1, rms * 10);
          if (Math.abs(nextLvl - lastLevelValue) >= 0.06) {
            lastLevelEmit = now;
            lastLevelValue = nextLvl;
            opts.onLevel?.(nextLvl);
          }
        }
        if (rms > 0.016) {
          speechFrames += 1;
          lastVoiceAt = now;
          if (!heardSpeech && speechFrames >= 2) {
            heardSpeech = true;
            opts.onStatus?.("Hearing you... pause or click Mic to send");
          }
        } else if (
          opts.autoStopOnSilence &&
          heardSpeech &&
          lastVoiceAt > 0 &&
          now - lastVoiceAt >= 1800
        ) {
          finishAndTranscribe();
        }
      };

      source.connect(processor);
      processor.connect(silenceGain);
      silenceGain.connect(audioCtx.destination);
      maxTimer = window.setTimeout(() => {
        finishAndTranscribe();
      }, 30000);
    })
    .catch((err) => {
      if (closed) return;
      closed = true;
      cleanupAudio();
      const rawMsg = err instanceof Error ? err.message : String(err);
      opts.onError?.(`Microphone access failed: ${rawMsg}`);
      opts.onEnd?.();
    });

  return {
    stop: () => {
      finishAndTranscribe();
    },
    cancel: () => {
      cancelled = true;
      finishAndTranscribe();
    },
  };
}
