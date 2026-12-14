import {
  listenSparkyLiveAudio,
  listenSparkyLiveState,
  listenSparkyLiveTool,
  listenSparkyLiveTranscript,
  sparkyLiveSendAudio,
  sparkyLiveSendText,
  sparkyLiveStart,
  sparkyLiveStop,
  type SparkyLiveStateEvent,
  type SparkyLiveToolEvent,
  type SparkyLiveTranscriptEvent,
} from "./tauri";

export type LiveCallState =
  | "idle"
  | "connecting"
  | "listening"
  | "thinking"
  | "speaking"
  | "interrupted"
  | "closed";

export interface SparkyLiveClientCallbacks {
  onStateChange: (state: SparkyLiveStateEvent) => void;
  onTranscript: (event: SparkyLiveTranscriptEvent) => void;
  onToolEvent?: (event: SparkyLiveToolEvent) => void;
  onInputLevel: (level: number) => void;
  onOutputLevel: (level: number) => void;
  onError: (message: string) => void;
}

function bytesToBase64(bytes: Uint8Array): string {
  let binary = "";
  const chunk = 0x8000;
  for (let i = 0; i < bytes.length; i += chunk) {
    binary += String.fromCharCode(...bytes.subarray(i, i + chunk));
  }
  return btoa(binary);
}

function downsampleTo16kPcm16(samples: Float32Array, sourceRate: number): Uint8Array {
  const ratio = sourceRate / 16000;
  const outLen = Math.max(1, Math.floor(samples.length / ratio));
  const buf = new ArrayBuffer(outLen * 2);
  const view = new DataView(buf);
  for (let i = 0; i < outLen; i += 1) {
    const start = Math.floor(i * ratio);
    const end = Math.min(samples.length, Math.max(start + 1, Math.floor((i + 1) * ratio)));
    let sum = 0;
    for (let j = start; j < end; j += 1) {
      sum += samples[j];
    }
    const clamped = Math.max(-1, Math.min(1, sum / (end - start)));
    view.setInt16(i * 2, clamped < 0 ? clamped * 0x8000 : clamped * 0x7fff, true);
  }
  return new Uint8Array(buf);
}

function decodePcm16ToFloat32(base64: string): Float32Array<ArrayBuffer> {
  const binary = atob(base64);
  const byteLen = binary.length - (binary.length % 2);
  const samples = new Float32Array(new ArrayBuffer(byteLen * 2));
  for (let i = 0; i < samples.length; i += 1) {
    const lo = binary.charCodeAt(i * 2);
    const hi = binary.charCodeAt(i * 2 + 1);
    let val = (hi << 8) | lo;
    if (val >= 0x8000) val -= 0x10000;
    samples[i] = val / 32768;
  }
  return samples;
}

export class SparkyLiveClient {
  private readonly cb: SparkyLiveClientCallbacks;
  private active = false;
  private micMuted = false;
  private micStream: MediaStream | null = null;
  private micCtx: AudioContext | null = null;
  private micProc: ScriptProcessorNode | null = null;
  private outCtx: AudioContext | null = null;
  private activeSources = new Set<AudioBufferSourceNode>();
  private nextPlayTime = 0;
  private unlisteners: Array<() => void> = [];
  private lastInputEmit = 0;
  private lastOutputEmit = 0;
  private lastInputVal = 0;
  private lastOutputVal = 0;
  private playbackRate = 1;
  private pendingPcm: number[] = [];

  constructor(callbacks: SparkyLiveClientCallbacks) {
    this.cb = callbacks;
  }

  isActive(): boolean {
    return this.active;
  }

  setPlaybackRate(rate: number): void {
    const clamped = Math.max(0.75, Math.min(1.5, Number.isFinite(rate) ? rate : 1));
    this.playbackRate = clamped;
    for (const src of this.activeSources) {
      try {
        src.playbackRate.value = clamped;
      } catch {
        void 0;
      }
    }
  }

  setMicMuted(muted: boolean): void {
    this.micMuted = muted;
    if (muted) {
      this.cb.onInputLevel(0);
    }
  }

  interruptPlayback(): void {
    for (const src of this.activeSources) {
      try {
        src.stop();
        src.disconnect();
      } catch {
        void 0;
      }
    }
    this.activeSources.clear();
    if (this.outCtx) {
      this.nextPlayTime = this.outCtx.currentTime;
    }
    this.cb.onOutputLevel(0);
  }

  async start(
    voiceName: string,
    systemInstruction: string,
    knownProjects: Array<{ name: string; path: string }> = [],
    initialPlaybackRate = 1,
  ): Promise<void> {
    await this.stop();
    this.active = true;
    this.micMuted = false;
    this.playbackRate = Math.max(0.75, Math.min(1.5, Number.isFinite(initialPlaybackRate) ? initialPlaybackRate : 1));
    this.pendingPcm = [];

    const AudioCtxCtor =
      window.AudioContext ??
      (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
    if (!AudioCtxCtor || !navigator.mediaDevices?.getUserMedia) {
      this.active = false;
      throw new Error("Microphone streaming is not available in this WebView.");
    }

    const stream = await navigator.mediaDevices.getUserMedia({
      audio: {
        echoCancellation: true,
        noiseSuppression: true,
        autoGainControl: true,
      },
    });
    this.micStream = stream;
    const outCtx = new AudioCtxCtor({ sampleRate: 24000 });
    this.outCtx = outCtx;
    if (outCtx.state === "suspended") {
      await outCtx.resume().catch(() => {});
    }
    this.nextPlayTime = outCtx.currentTime;

    const micCtx = new AudioCtxCtor();
    this.micCtx = micCtx;
    if (micCtx.state === "suspended") {
      await micCtx.resume().catch(() => {});
    }

    const uAudio = await listenSparkyLiveAudio((ev) => {
      if (!this.active) return;
      this.scheduleOutputChunk(ev.pcm24_base64, ev.sample_rate || 24000);
    });
    const uTr = await listenSparkyLiveTranscript((ev) => {
      if (!this.active) return;
      this.cb.onTranscript(ev);
    });
    const uState = await listenSparkyLiveState((ev) => {
      if (!this.active) return;
      if (ev.state === "interrupted") {
        this.interruptPlayback();
      }
      this.cb.onStateChange(ev);
      if (ev.state === "closed") {
        void this.stop(true);
      }
    });
    const uTool = await listenSparkyLiveTool((ev) => {
      if (!this.active) return;
      this.cb.onToolEvent?.(ev);
    });
    this.unlisteners.push(uAudio, uTr, uState, uTool);

    try {
      const initial = await sparkyLiveStart(voiceName, systemInstruction, knownProjects);
      this.cb.onStateChange(initial);
    } catch (err) {
      await this.stop(true);
      const msg = err instanceof Error ? err.message : String(err);
      this.cb.onError(msg);
      throw err;
    }

    const src = micCtx.createMediaStreamSource(stream);
    const proc = micCtx.createScriptProcessor(2048, 1, 1);
    this.micProc = proc;
    const silentGain = micCtx.createGain();
    silentGain.gain.value = 0.00001;

    proc.onaudioprocess = (ev) => {
      if (!this.active || this.micMuted) return;
      const input = ev.inputBuffer.getChannelData(0);
      let sumSq = 0;
      for (let i = 0; i < input.length; i += 1) {
        sumSq += input[i] * input[i];
      }
      const rms = Math.min(1, Math.sqrt(sumSq / input.length) * 4.5);
      const now = performance.now();
      if (now - this.lastInputEmit > 180 && Math.abs(rms - this.lastInputVal) >= 0.08) {
        this.lastInputEmit = now;
        this.lastInputVal = rms;
        this.cb.onInputLevel(rms);
      }
      if (rms > 0.24 && this.activeSources.size > 0) {
        this.interruptPlayback();
      }
      const pcm = downsampleTo16kPcm16(input, micCtx.sampleRate);
      for (let i = 0; i < pcm.length; i += 1) {
        this.pendingPcm.push(pcm[i]);
      }
      if (this.pendingPcm.length >= 3200) {
        const chunk = new Uint8Array(this.pendingPcm);
        this.pendingPcm = [];
        void sparkyLiveSendAudio(bytesToBase64(chunk)).catch(() => {});
      }
    };

    src.connect(proc);
    proc.connect(silentGain);
    silentGain.connect(micCtx.destination);
  }

  async sendText(text: string): Promise<void> {
    if (!this.active) return;
    await sparkyLiveSendText(text);
  }

  private scheduleOutputChunk(base64: string, sampleRate: number): void {
    const ctx = this.outCtx;
    if (!ctx || !this.active) return;
    if (ctx.state === "suspended") {
      void ctx.resume();
    }
    const floats = decodePcm16ToFloat32(base64);
    if (floats.length === 0) return;

    let sumSq = 0;
    for (let i = 0; i < floats.length; i += 1) {
      sumSq += floats[i] * floats[i];
    }
    const rms = Math.min(1, Math.sqrt(sumSq / floats.length) * 3.8);
    const nowMs = performance.now();
    if (nowMs - this.lastOutputEmit > 180 && Math.abs(rms - this.lastOutputVal) >= 0.08) {
      this.lastOutputEmit = nowMs;
      this.lastOutputVal = rms;
      this.cb.onOutputLevel(rms);
    }

    const buffer = ctx.createBuffer(1, floats.length, sampleRate);
    buffer.copyToChannel(floats, 0);
    const src = ctx.createBufferSource();
    src.buffer = buffer;
    src.playbackRate.value = this.playbackRate;
    src.connect(ctx.destination);

    const startAt = Math.max(ctx.currentTime + 0.02, this.nextPlayTime);
    this.nextPlayTime = startAt + buffer.duration / this.playbackRate;
    this.activeSources.add(src);
    src.onended = () => {
      this.activeSources.delete(src);
      if (this.activeSources.size === 0) {
        this.cb.onOutputLevel(0);
      }
    };
    src.start(startAt);
  }

  async stop(skipBackend = false): Promise<void> {
    this.active = false;
    this.pendingPcm = [];
    this.interruptPlayback();
    for (const unlisten of this.unlisteners) {
      try {
        unlisten();
      } catch {
        void 0;
      }
    }
    this.unlisteners = [];
    if (this.micProc) {
      try {
        this.micProc.disconnect();
      } catch {
        void 0;
      }
      this.micProc = null;
    }
    if (this.micStream) {
      for (const track of this.micStream.getTracks()) {
        track.stop();
      }
      this.micStream = null;
    }
    if (this.micCtx) {
      try {
        await this.micCtx.close();
      } catch {
        void 0;
      }
      this.micCtx = null;
    }
    if (this.outCtx) {
      try {
        await this.outCtx.close();
      } catch {
        void 0;
      }
      this.outCtx = null;
    }
    this.cb.onInputLevel(0);
    this.cb.onOutputLevel(0);
    if (!skipBackend) {
      await sparkyLiveStop().catch(() => {});
    }
  }
}
