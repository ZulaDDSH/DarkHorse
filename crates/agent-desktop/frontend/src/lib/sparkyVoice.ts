export type VoiceProviderKind = "edge_neural" | "local_fallback" | "external_command";

export interface VoiceDescriptor {
  id: string;
  name: string;
  locale: string;
  gender: string;
  style: string;
  provider: VoiceProviderKind;
}

export interface SparkyVoicePreferences {
  muted: boolean;
  speak_proactive_alerts: boolean;
  voice_id: string;
  rate_percent: number;
  conversation_mode: boolean;
  push_to_talk_hotkey: string;
}

export interface SparkySynthesizedAudio {
  audio_base64: string;
  mime_type: string;
  provider_used: VoiceProviderKind;
  cleaned_text: string;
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
  speak_proactive_alerts: true,
  voice_id: "en-US-SteffanNeural",
  rate_percent: -8,
  conversation_mode: false,
  push_to_talk_hotkey: "Alt+V",
};

export const FALLBACK_NEURAL_VOICES: VoiceDescriptor[] = [
  {
    id: "en-US-SteffanNeural",
    name: "Steffan (Deep, Measured Control-Room)",
    locale: "en-US",
    gender: "Male",
    style: "Measured",
    provider: "edge_neural",
  },
  {
    id: "en-US-AndrewMultilingualNeural",
    name: "Andrew (Calm, Steady)",
    locale: "en-US",
    gender: "Male",
    style: "Conversational",
    provider: "edge_neural",
  },
  {
    id: "en-US-AvaMultilingualNeural",
    name: "Ava (Natural, Warm)",
    locale: "en-US",
    gender: "Female",
    style: "Conversational",
    provider: "edge_neural",
  },
  {
    id: "en-US-AriaNeural",
    name: "Aria (Friendly, Expressive)",
    locale: "en-US",
    gender: "Female",
    style: "Friendly",
    provider: "edge_neural",
  },
  {
    id: "en-US-GuyNeural",
    name: "Guy (Clear, Steady)",
    locale: "en-US",
    gender: "Male",
    style: "Clear",
    provider: "edge_neural",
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

  constructor(opts: {
    synthesize: SynthesizeFn;
    onSpeakingChange?: (speaking: boolean) => void;
    onNaturalFinish?: () => void;
  }) {
    this.synthesize = opts.synthesize;
    this.onSpeakingChange = opts.onSpeakingChange;
    this.onNaturalFinish = opts.onNaturalFinish;
  }

  isSpeaking(): boolean {
    return this.speaking;
  }

  private audioCtx: AudioContext | null = null;
  private activeSource: AudioBufferSourceNode | null = null;

  stop(): void {
    this.generation += 1;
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

  async speak(
    rawText: string,
    prefs: Pick<SparkyVoicePreferences, "voice_id" | "rate_percent">,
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
        await this.playAudioData(audioPayload, myGen);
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

  private async playAudioData(payload: SparkySynthesizedAudio, myGen: number): Promise<void> {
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

          const highpass = ctx.createBiquadFilter();
          highpass.type = "highpass";
          highpass.frequency.value = 115;

          const warmth = ctx.createBiquadFilter();
          warmth.type = "peaking";
          warmth.frequency.value = 260;
          warmth.Q.value = 1.1;
          warmth.gain.value = 2.6;

          const lowpass = ctx.createBiquadFilter();
          lowpass.type = "lowpass";
          lowpass.frequency.value = 5400;
          lowpass.Q.value = 0.7;

          const comp = ctx.createDynamicsCompressor();
          comp.threshold.value = -20;
          comp.knee.value = 12;
          comp.ratio.value = 3.2;
          comp.attack.value = 0.008;
          comp.release.value = 0.16;

          source.connect(highpass);
          highpass.connect(warmth);
          warmth.connect(lowpass);
          lowpass.connect(comp);
          comp.connect(ctx.destination);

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

interface SpeechRecognitionLike {
  continuous: boolean;
  interimResults: boolean;
  lang: string;
  onresult: ((ev: SpeechRecognitionEventLike) => void) | null;
  onerror: ((ev: { error?: string }) => void) | null;
  onend: (() => void) | null;
  start(): void;
  stop(): void;
}

interface SpeechRecognitionEventLike {
  resultIndex: number;
  results: {
    length: number;
    [index: number]: {
      isFinal: boolean;
      [alt: number]: { transcript?: string };
    };
  };
}

type SpeechRecognitionCtor = new () => SpeechRecognitionLike;

function getSpeechRecognitionCtor(): SpeechRecognitionCtor | null {
  if (typeof window === "undefined") return null;
  const w = window as unknown as {
    SpeechRecognition?: SpeechRecognitionCtor;
    webkitSpeechRecognition?: SpeechRecognitionCtor;
  };
  return w.SpeechRecognition ?? w.webkitSpeechRecognition ?? null;
}

export function isWebSpeechSupported(): boolean {
  return getSpeechRecognitionCtor() !== null;
}

export interface SpeechSessionHandle {
  stop: () => void;
}

export function startWebSpeechCapture(opts: {
  onInterim?: (text: string) => void;
  onFinal: (text: string) => void;
  onError?: (message: string) => void;
  onEnd?: () => void;
}): SpeechSessionHandle | null {
  const Ctor = getSpeechRecognitionCtor();
  if (!Ctor) return null;
  const rec = new Ctor();
  rec.continuous = false;
  rec.interimResults = true;
  rec.lang = "en-US";

  let finalTranscript = "";
  let delivered = false;

  rec.onresult = (ev) => {
    let interim = "";
    for (let i = ev.resultIndex; i < ev.results.length; i += 1) {
      const res = ev.results[i];
      const text = res?.[0]?.transcript ?? "";
      if (res?.isFinal) {
        finalTranscript += text;
      } else {
        interim += text;
      }
    }
    opts.onInterim?.((finalTranscript + interim).trim());
    if (finalTranscript.trim() && !delivered) {
      delivered = true;
      opts.onFinal(finalTranscript.trim());
    }
  };

  rec.onerror = (ev) => {
    opts.onError?.(ev.error || "Speech recognition error");
  };

  rec.onend = () => {
    if (finalTranscript.trim() && !delivered) {
      delivered = true;
      opts.onFinal(finalTranscript.trim());
    }
    opts.onEnd?.();
  };

  try {
    rec.start();
  } catch (err) {
    opts.onError?.(err instanceof Error ? err.message : String(err));
    return null;
  }

  return {
    stop: () => {
      try {
        rec.stop();
      } catch {
        void 0;
      }
    },
  };
}
