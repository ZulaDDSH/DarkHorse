import { useEffect, useRef, useState } from "react";
import { EyeOff, GripHorizontal, Mic, MicOff, Square, X } from "lucide-react";
import { SparkyAvatar } from "./SparkyAvatar";
import type { SparkyRadarSummary } from "../lib/sparkyMonitor";

const POSITION_STORAGE_KEY = "darkhorse.sparky.position.v1";
const WIDGET_SIZE = 96;
const VIEWPORT_MARGIN = 14;

export interface SparkyPosition {
  x: number;
  y: number;
}

function defaultPosition(): SparkyPosition {
  if (typeof window === "undefined") return { x: 24, y: 24 };
  return {
    x: Math.max(VIEWPORT_MARGIN, window.innerWidth - WIDGET_SIZE - 24),
    y: Math.max(VIEWPORT_MARGIN, window.innerHeight - WIDGET_SIZE - 28),
  };
}

function clampPosition(pos: SparkyPosition): SparkyPosition {
  if (typeof window === "undefined") return pos;
  const maxX = Math.max(VIEWPORT_MARGIN, window.innerWidth - WIDGET_SIZE - VIEWPORT_MARGIN);
  const maxY = Math.max(VIEWPORT_MARGIN, window.innerHeight - WIDGET_SIZE - VIEWPORT_MARGIN);
  return {
    x: Math.min(maxX, Math.max(VIEWPORT_MARGIN, Math.round(pos.x))),
    y: Math.min(maxY, Math.max(VIEWPORT_MARGIN, Math.round(pos.y))),
  };
}

function loadSavedPosition(): SparkyPosition {
  if (typeof window === "undefined" || !window.localStorage) return defaultPosition();
  try {
    const raw = window.localStorage.getItem(POSITION_STORAGE_KEY);
    if (!raw) return defaultPosition();
    const parsed = JSON.parse(raw) as Partial<SparkyPosition>;
    if (typeof parsed.x === "number" && typeof parsed.y === "number") {
      return clampPosition({ x: parsed.x, y: parsed.y });
    }
  } catch {
    void 0;
  }
  return defaultPosition();
}

export function clearSavedSparkyPosition(): void {
  if (typeof window === "undefined" || !window.localStorage) return;
  try {
    window.localStorage.removeItem(POSITION_STORAGE_KEY);
  } catch {
    void 0;
  }
}

export interface SparkySpeechBubble {
  id: string;
  text: string;
  threadId?: string | null;
}

interface SparkyCompanionProps {
  visible: boolean;
  resetSignal: number;
  radar: SparkyRadarSummary;
  speechBubble: SparkySpeechBubble | null;
  onDismissBubble: () => void;
  onClickBubble?: (threadId: string) => void;
  onOpenDrawer: () => void;
  onHide: () => void;
  voiceSpeaking?: boolean;
  voiceListening?: boolean;
  onToggleListening?: () => void;
  onStopSpeaking?: () => void;
}

export function SparkyCompanion({
  visible,
  resetSignal,
  radar,
  speechBubble,
  onDismissBubble,
  onClickBubble,
  onOpenDrawer,
  onHide,
  voiceSpeaking = false,
  voiceListening = false,
  onToggleListening,
  onStopSpeaking,
}: SparkyCompanionProps) {
  const [pos, setPos] = useState<SparkyPosition>(() => loadSavedPosition());
  const [dragging, setDragging] = useState(false);
  const dragStateRef = useRef<{
    pointerId: number;
    startX: number;
    startY: number;
    originX: number;
    originY: number;
    moved: boolean;
  } | null>(null);

  useEffect(() => {
    if (resetSignal > 0) {
      clearSavedSparkyPosition();
      setPos(defaultPosition());
    }
  }, [resetSignal]);

  useEffect(() => {
    const onResize = () => setPos((prev) => clampPosition(prev));
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, []);

  if (!visible) return null;

  const isNearLeft =
    typeof window !== "undefined" && pos.x < window.innerWidth / 2;
  const isNearTop = pos.y < 140;

  const handlePointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if ((e.target as HTMLElement).closest("[data-sparky-no-drag]")) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    dragStateRef.current = {
      pointerId: e.pointerId,
      startX: e.clientX,
      startY: e.clientY,
      originX: pos.x,
      originY: pos.y,
      moved: false,
    };
  };

  const handlePointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    const st = dragStateRef.current;
    if (!st || st.pointerId !== e.pointerId) return;
    const dx = e.clientX - st.startX;
    const dy = e.clientY - st.startY;
    if (!st.moved && Math.hypot(dx, dy) > 8) {
      st.moved = true;
      setDragging(true);
    }
    if (st.moved) {
      setPos(clampPosition({ x: st.originX + dx, y: st.originY + dy }));
    }
  };

  const handlePointerUp = (e: React.PointerEvent<HTMLDivElement>) => {
    const st = dragStateRef.current;
    if (!st || st.pointerId !== e.pointerId) return;
    if (e.currentTarget.hasPointerCapture(e.pointerId)) {
      e.currentTarget.releasePointerCapture(e.pointerId);
    }
    dragStateRef.current = null;
    if (st.moved) {
      setDragging(false);
      const next = clampPosition({
        x: st.originX + (e.clientX - st.startX),
        y: st.originY + (e.clientY - st.startY),
      });
      setPos(next);
      try {
        window.localStorage.setItem(POSITION_STORAGE_KEY, JSON.stringify(next));
      } catch {
        void 0;
      }
    } else {
      onOpenDrawer();
    }
  };

  const handlePointerCancel = () => {
    dragStateRef.current = null;
    setDragging(false);
  };

  return (
    <div
      style={{ left: `${pos.x}px`, top: `${pos.y}px` }}
      className="fixed z-40 select-none"
    >
      {speechBubble && !dragging && (
        <div
          className={`absolute w-64 rounded-xl border border-[#2D313A] bg-[#191B1F]/95 px-3 py-2 text-[12px] text-[#ECEEF2] shadow-2xl shadow-black/60 backdrop-blur-md transition ${
            isNearTop ? "top-[102px]" : "bottom-[102px]"
          } ${isNearLeft ? "left-0" : "right-0"}`}
        >
          <div className="flex items-start justify-between gap-2">
            <button
              type="button"
              onClick={() => {
                if (speechBubble.threadId && onClickBubble) {
                  onClickBubble(speechBubble.threadId);
                } else {
                  onOpenDrawer();
                }
                onDismissBubble();
              }}
              className="text-left leading-snug text-[#ECEEF2] transition hover:text-sky-300"
            >
              {speechBubble.text}
            </button>
            <div className="flex shrink-0 items-center gap-0.5">
              {voiceSpeaking && onStopSpeaking && (
                <button
                  type="button"
                  onClick={onStopSpeaking}
                  title="Stop speaking"
                  className="rounded p-0.5 text-rose-300 transition hover:bg-rose-500/20"
                >
                  <Square className="h-3 w-3" />
                </button>
              )}
              <button
                type="button"
                onClick={onDismissBubble}
                title="Dismiss"
                className="rounded p-0.5 text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
              >
                <X className="h-3 w-3" />
              </button>
            </div>
          </div>
        </div>
      )}

      <div
        onPointerDown={handlePointerDown}
        onPointerMove={handlePointerMove}
        onPointerUp={handlePointerUp}
        onPointerCancel={handlePointerCancel}
        title={`Sparky · ${radar.statusLine} (click to open, drag to move)`}
        className={`group relative flex h-24 w-24 items-center justify-center bg-transparent transition ${
          dragging
            ? "cursor-grabbing scale-105"
            : "cursor-grab hover:scale-105"
        }`}
      >
        <SparkyAvatar
          mood={radar.mood}
          className="h-24 w-24"
          enableGlow={false}
          trackCursor={!dragging}
          showShadow={false}
        />

        {radar.badgeText && (
          <span
            style={{ backgroundColor: radar.badgeColor }}
            className="pointer-events-none absolute top-1 right-1 flex h-5 min-w-[20px] items-center justify-center rounded-full px-1.5 text-[11px] font-bold text-white shadow-md ring-2 ring-[#141518]"
          >
            {radar.badgeText}
          </span>
        )}

        <span className="pointer-events-none absolute -bottom-1 flex items-center justify-center rounded-full border border-[#2D313A] bg-[#141518]/90 px-1.5 py-0.5 text-[#9AA2B1] opacity-0 transition group-hover:opacity-100">
          <GripHorizontal className="h-3 w-3" />
        </span>

        <button
          type="button"
          data-sparky-no-drag="true"
          onClick={(e) => {
            e.stopPropagation();
            onHide();
          }}
          title="Hide floating Sparky (re-enable anytime from top of sidebar)"
          className="absolute top-0 left-0 flex h-6 w-6 items-center justify-center rounded-full border border-[#2D313A] bg-[#141518]/95 text-[#9AA2B1] opacity-0 shadow transition hover:bg-[#262A32] hover:text-[#ECEEF2] group-hover:opacity-100"
        >
          <EyeOff className="h-3.5 w-3.5" />
        </button>

        {onToggleListening && (
          <button
            type="button"
            data-sparky-no-drag="true"
            onClick={(e) => {
              e.stopPropagation();
              onToggleListening();
            }}
            title={voiceListening ? "Stop listening" : "Talk to Sparky (Alt+V)"}
            className={`absolute right-0 bottom-0 flex h-7 w-7 items-center justify-center rounded-full border shadow transition ${
              voiceListening
                ? "animate-pulse border-emerald-400 bg-emerald-500 text-white opacity-100"
                : "border-[#2D313A] bg-[#141518]/95 text-sky-300 opacity-0 hover:bg-[#262A32] group-hover:opacity-100"
            }`}
          >
            {voiceListening ? <MicOff className="h-3.5 w-3.5" /> : <Mic className="h-3.5 w-3.5" />}
          </button>
        )}
      </div>
    </div>
  );
}
