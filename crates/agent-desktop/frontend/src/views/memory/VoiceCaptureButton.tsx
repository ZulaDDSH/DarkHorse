import { useCallback, useEffect, useRef, useState } from "react";
import { AlertCircle, Loader2, Mic, Square, X } from "lucide-react";
import type { MemoryVoiceIngestResult } from "../../lib/types";

interface VoiceCaptureButtonProps {
  projectId?: string | null;
  onIngestVoice: (payload: {
    audio_base64: string;
    mime_type: string;
    project_id?: string | null;
  }) => Promise<MemoryVoiceIngestResult>;
  onCaptured?: (result: MemoryVoiceIngestResult) => void;
}

export function VoiceCaptureButton({
  projectId,
  onIngestVoice,
  onCaptured,
}: VoiceCaptureButtonProps) {
  const [recording, setRecording] = useState(false);
  const [uploading, setUploading] = useState(false);
  const [transcript, setTranscript] = useState<string | null>(null);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const recorderRef = useRef<MediaRecorder | null>(null);
  const chunksRef = useRef<Blob[]>([]);

  const stopRecording = useCallback(() => {
    const rec = recorderRef.current;
    if (rec && rec.state !== "inactive") {
      rec.stop();
    }
    setRecording(false);
  }, []);

  const startRecording = useCallback(async () => {
    setErrorMsg(null);
    setTranscript(null);
    if (!navigator.mediaDevices?.getUserMedia || typeof MediaRecorder === "undefined") {
      setErrorMsg("Microphone capture is unavailable in this webview environment.");
      return;
    }
    try {
      const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
      const mimeType = MediaRecorder.isTypeSupported("audio/webm") ? "audio/webm" : "";
      const recorder = mimeType ? new MediaRecorder(stream, { mimeType }) : new MediaRecorder(stream);
      chunksRef.current = [];

      recorder.ondataavailable = (ev) => {
        if (ev.data.size > 0) chunksRef.current.push(ev.data);
      };

      recorder.onstop = async () => {
        stream.getTracks().forEach((t) => t.stop());
        const blob = new Blob(chunksRef.current, { type: recorder.mimeType || "audio/webm" });
        if (blob.size === 0) return;
        setUploading(true);
        try {
          const buf = await blob.arrayBuffer();
          const bytes = new Uint8Array(buf);
          let binary = "";
          for (let i = 0; i < bytes.length; i += 1) {
            binary += String.fromCharCode(bytes[i]);
          }
          const audio_base64 = btoa(binary);
          const result = await onIngestVoice({
            audio_base64,
            mime_type: blob.type || "audio/webm",
            project_id: projectId ?? null,
          });
          setTranscript(result.transcript);
          onCaptured?.(result);
        } catch (err) {
          setErrorMsg(err instanceof Error ? err.message : String(err));
        } finally {
          setUploading(false);
        }
      };

      recorderRef.current = recorder;
      recorder.start();
      setRecording(true);
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : String(err));
    }
  }, [onCaptured, onIngestVoice, projectId]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.altKey && e.key.toLowerCase() === "v") {
        e.preventDefault();
        if (recording) stopRecording();
        else void startRecording();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [recording, startRecording, stopRecording]);

  return (
    <div className="relative">
      <button
        type="button"
        disabled={uploading}
        onClick={() => (recording ? stopRecording() : void startRecording())}
        title="Capture voice note (Alt+V)"
        className={`inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1.5 text-xs font-medium transition ${
          recording
            ? "border-rose-500/50 bg-rose-500/20 text-rose-200"
            : "border-white/[0.1] bg-[#191B21] text-slate-300 hover:bg-[#22252F] hover:text-white"
        }`}
      >
        {uploading ? (
          <Loader2 className="h-3.5 w-3.5 animate-spin" />
        ) : recording ? (
          <Square className="h-3.5 w-3.5 fill-current" />
        ) : (
          <Mic className="h-3.5 w-3.5 text-emerald-400" />
        )}
        {uploading ? "Transcribing..." : recording ? "Stop Rec" : "Voice"}
      </button>

      {(errorMsg || transcript) && (
        <div className="absolute top-10 right-0 z-30 w-80 rounded-xl border border-white/[0.12] bg-[#181A22] p-3 text-xs shadow-2xl">
          <div className="flex items-start justify-between gap-2">
            {errorMsg ? (
              <div className="flex items-start gap-2 text-amber-200">
                <AlertCircle className="mt-0.5 h-4 w-4 shrink-0 text-amber-400" />
                <span>{errorMsg}</span>
              </div>
            ) : (
              <div>
                <p className="font-semibold text-emerald-300">Voice note saved</p>
                <p className="mt-1 line-clamp-4 text-slate-300">{transcript}</p>
              </div>
            )}
            <button
              type="button"
              onClick={() => {
                setErrorMsg(null);
                setTranscript(null);
              }}
              className="rounded p-0.5 text-slate-400 hover:text-white"
            >
              <X className="h-3.5 w-3.5" />
            </button>
          </div>
        </div>
      )}
    </div>
  );
}
