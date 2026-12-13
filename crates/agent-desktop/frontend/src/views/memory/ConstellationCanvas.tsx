import { useEffect, useMemo, useRef, useState } from "react";
import type { GraphNode, GraphSnapshot } from "../../lib/types";
import {
  computeLayout,
  lerpPoint,
  nodeColor,
  type LayoutMode,
  type Point2D,
} from "./layouts";

interface ConstellationCanvasProps {
  snapshot: GraphSnapshot;
  mode: LayoutMode;
  selectedNoteId: string | null;
  highlightedNoteIds: Set<string>;
  onSelectNote: (noteId: string) => void;
}

export function ConstellationCanvas({
  snapshot,
  mode,
  selectedNoteId,
  highlightedNoteIds,
  onSelectNote,
}: ConstellationCanvasProps) {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const [size, setSize] = useState({ width: 960, height: 640 });
  const [cameraTick, setCameraTick] = useState(0);
  const [hoveredId, setHoveredId] = useState<string | null>(null);
  const [tooltipPos, setTooltipPos] = useState<Point2D | null>(null);

  const cameraRef = useRef({ x: 0, y: 0, zoom: 1 });
  const dragRef = useRef<{ active: boolean; lastX: number; lastY: number; moved: boolean }>({
    active: false,
    lastX: 0,
    lastY: 0,
    moved: false,
  });
  const currentPosRef = useRef<Record<string, Point2D>>({});
  const hoveredRef = useRef<string | null>(null);
  hoveredRef.current = hoveredId;

  useEffect(() => {
    const el = containerRef.current;
    if (!el) return;
    const ro = new ResizeObserver((entries) => {
      const rect = entries[0]?.contentRect;
      if (rect && rect.width > 0 && rect.height > 0) {
        setSize({ width: Math.floor(rect.width), height: Math.floor(rect.height) });
      }
    });
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const targetLayout = useMemo(
    () => computeLayout(snapshot, mode, size.width, size.height),
    [snapshot, mode, size.width, size.height],
  );

  const nodeMap = useMemo(() => {
    const m = new Map<string, GraphNode>();
    for (const node of snapshot.nodes) m.set(node.id, node);
    return m;
  }, [snapshot.nodes]);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    let rafId = 0;
    const draw = () => {
      const dpr = Math.min(window.devicePixelRatio || 1, 2);
      const targetW = Math.floor(size.width * dpr);
      const targetH = Math.floor(size.height * dpr);
      if (canvas.width !== targetW || canvas.height !== targetH) {
        canvas.width = targetW;
        canvas.height = targetH;
      }

      const cur = currentPosRef.current;
      let moving = false;
      for (const node of snapshot.nodes) {
        const dst = targetLayout.positions[node.id] ?? { x: size.width / 2, y: size.height / 2 };
        const prev = cur[node.id];
        if (!prev) {
          cur[node.id] = { x: dst.x, y: dst.y };
        } else {
          const next = lerpPoint(prev, dst, 0.16);
          if (Math.hypot(next.x - dst.x, next.y - dst.y) > 0.4) {
            moving = true;
            cur[node.id] = next;
          } else {
            cur[node.id] = { x: dst.x, y: dst.y };
          }
        }
      }

      ctx.save();
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      ctx.fillStyle = "#141518";
      ctx.fillRect(0, 0, size.width, size.height);

      const cam = cameraRef.current;
      ctx.translate(size.width / 2 + cam.x, size.height / 2 + cam.y);
      ctx.scale(cam.zoom, cam.zoom);
      ctx.translate(-size.width / 2, -size.height / 2);

      if (mode === "clusters" && targetLayout.orbitRadius) {
        ctx.beginPath();
        ctx.arc(size.width / 2, size.height / 2, targetLayout.orbitRadius, 0, Math.PI * 2);
        ctx.strokeStyle = "rgba(148, 163, 184, 0.12)";
        ctx.setLineDash([4, 6]);
        ctx.lineWidth = 1;
        ctx.stroke();
        ctx.setLineDash([]);
      }

      if (mode === "wheel" && targetLayout.orbitRadius) {
        for (const frac of [0.35, 0.68, 1.0]) {
          ctx.beginPath();
          ctx.arc(size.width / 2, size.height / 2, targetLayout.orbitRadius * frac, 0, Math.PI * 2);
          ctx.strokeStyle = "rgba(148, 163, 184, 0.08)";
          ctx.lineWidth = 1;
          ctx.stroke();
        }
      }

      if (mode === "folders") {
        for (const region of targetLayout.labels) {
          if (region.width && region.height) {
            ctx.fillStyle = "rgba(255, 255, 255, 0.02)";
            ctx.strokeStyle = "rgba(255, 255, 255, 0.06)";
            ctx.lineWidth = 1;
            ctx.beginPath();
            ctx.roundRect(region.x - 10, region.y - 16, region.width, region.height, 10);
            ctx.fill();
            ctx.stroke();
          }
        }
      }

      const activeId = hoveredRef.current ?? selectedNoteId;
      for (const edge of snapshot.edges) {
        const a = cur[edge.src_id];
        const b = cur[edge.dst_id];
        if (!a || !b) continue;
        const isAdjacent = activeId === edge.src_id || activeId === edge.dst_id;
        ctx.beginPath();
        if (edge.kind === "supersedes") {
          const midX = (a.x + b.x) / 2;
          const midY = (a.y + b.y) / 2 - Math.max(24, Math.hypot(b.x - a.x, b.y - a.y) * 0.22);
          ctx.moveTo(a.x, a.y);
          ctx.quadraticCurveTo(midX, midY, b.x, b.y);
          ctx.strokeStyle = isAdjacent ? "rgba(245, 158, 11, 0.85)" : "rgba(245, 158, 11, 0.32)";
          ctx.lineWidth = isAdjacent ? 1.8 : 1.1;
        } else {
          ctx.moveTo(a.x, a.y);
          ctx.lineTo(b.x, b.y);
          const alpha =
            isAdjacent
              ? 0.65
              : edge.kind === "explicit"
                ? 0.28
                : edge.kind === "semantic"
                  ? 0.14
                  : 0.09;
          ctx.strokeStyle = `rgba(148, 163, 184, ${alpha})`;
          ctx.lineWidth = isAdjacent ? 1.4 : 0.85;
        }
        ctx.stroke();
      }

      for (const node of snapshot.nodes) {
        const pos = cur[node.id];
        if (!pos) continue;
        const isSelected = node.id === selectedNoteId;
        const isHovered = node.id === hoveredRef.current;
        const isCited = highlightedNoteIds.has(node.id);
        const radius =
          isSelected || isHovered ? 6.5 : isCited ? 5.8 : node.pinned ? 5.2 : Math.min(5.2, 3.2 + node.link_count * 0.45);
        const color = nodeColor(node);

        if (isSelected || isCited || isHovered) {
          ctx.beginPath();
          ctx.arc(pos.x, pos.y, radius + 5, 0, Math.PI * 2);
          ctx.fillStyle = isCited ? "rgba(129, 140, 248, 0.28)" : "rgba(255, 255, 255, 0.14)";
          ctx.fill();
        }

        ctx.beginPath();
        ctx.arc(pos.x, pos.y, radius, 0, Math.PI * 2);
        ctx.fillStyle = color;
        ctx.fill();

        if (node.pinned) {
          ctx.beginPath();
          ctx.arc(pos.x, pos.y, radius + 2, 0, Math.PI * 2);
          ctx.strokeStyle = "rgba(251, 191, 36, 0.75)";
          ctx.lineWidth = 1.1;
          ctx.stroke();
        }
      }

      ctx.font = "11px ui-monospace, SFMono-Regular, Menlo, monospace";
      for (const label of targetLayout.labels) {
        ctx.fillStyle = label.color;
        ctx.textAlign = mode === "clusters" || mode === "wheel" ? "center" : "left";
        ctx.fillText(label.label, label.x, label.y);
      }

      ctx.restore();
      if (moving) {
        rafId = window.requestAnimationFrame(draw);
      }
    };

    rafId = window.requestAnimationFrame(draw);
    return () => window.cancelAnimationFrame(rafId);
  }, [snapshot, targetLayout, mode, size, cameraTick, selectedNoteId, hoveredId, highlightedNoteIds]);

  const screenToWorld = (clientX: number, clientY: number): Point2D => {
    const rect = canvasRef.current?.getBoundingClientRect();
    if (!rect) return { x: 0, y: 0 };
    const sx = clientX - rect.left;
    const sy = clientY - rect.top;
    const cam = cameraRef.current;
    return {
      x: (sx - size.width / 2 - cam.x) / cam.zoom + size.width / 2,
      y: (sy - size.height / 2 - cam.y) / cam.zoom + size.height / 2,
    };
  };

  const hitTestNode = (world: Point2D): GraphNode | null => {
    const hitRadius = 11 / Math.max(0.5, cameraRef.current.zoom);
    let best: GraphNode | null = null;
    let bestDist = hitRadius;
    for (const node of snapshot.nodes) {
      const pos = currentPosRef.current[node.id];
      if (!pos) continue;
      const d = Math.hypot(pos.x - world.x, pos.y - world.y);
      if (d <= bestDist) {
        bestDist = d;
        best = node;
      }
    }
    return best;
  };

  const hoveredNode = hoveredId ? nodeMap.get(hoveredId) ?? null : null;

  return (
    <div ref={containerRef} className="relative h-full w-full overflow-hidden bg-[#141518]">
      <canvas
        ref={canvasRef}
        className="h-full w-full cursor-grab active:cursor-grabbing"
        onMouseDown={(e) => {
          dragRef.current = { active: true, lastX: e.clientX, lastY: e.clientY, moved: false };
        }}
        onMouseMove={(e) => {
          if (dragRef.current.active) {
            const dx = e.clientX - dragRef.current.lastX;
            const dy = e.clientY - dragRef.current.lastY;
            if (Math.abs(dx) > 2 || Math.abs(dy) > 2) dragRef.current.moved = true;
            dragRef.current.lastX = e.clientX;
            dragRef.current.lastY = e.clientY;
            cameraRef.current.x += dx;
            cameraRef.current.y += dy;
            setCameraTick((t) => t + 1);
            setHoveredId((prev) => (prev ? null : prev));
            return;
          }
          const world = screenToWorld(e.clientX, e.clientY);
          const hit = hitTestNode(world);
          setHoveredId(hit?.id ?? null);
          if (hit) {
            const rect = canvasRef.current?.getBoundingClientRect();
            setTooltipPos(rect ? { x: e.clientX - rect.left + 14, y: e.clientY - rect.top - 10 } : null);
          } else {
            setTooltipPos(null);
          }
        }}
        onMouseUp={(e) => {
          const wasMoved = dragRef.current.moved;
          dragRef.current.active = false;
          if (!wasMoved) {
            const hit = hitTestNode(screenToWorld(e.clientX, e.clientY));
            if (hit) onSelectNote(hit.id);
          }
        }}
        onMouseLeave={() => {
          dragRef.current.active = false;
          setHoveredId(null);
          setTooltipPos(null);
        }}
        onWheel={(e) => {
          e.preventDefault();
          const factor = e.deltaY < 0 ? 1.12 : 0.89;
          cameraRef.current.zoom = Math.max(0.35, Math.min(4.5, cameraRef.current.zoom * factor));
          setCameraTick((t) => t + 1);
        }}
      />

      {hoveredNode && tooltipPos && (
        <div
          style={{ left: Math.min(tooltipPos.x, size.width - 240), top: Math.max(8, tooltipPos.y) }}
          className="pointer-events-none absolute z-20 max-w-[230px] rounded-lg border border-white/[0.12] bg-[#181A20]/95 px-2.5 py-2 shadow-xl backdrop-blur-sm"
        >
          <p className="truncate text-xs font-semibold text-white">{hoveredNode.title}</p>
          <div className="mt-1 flex flex-wrap items-center gap-1.5 font-mono text-[10px] text-slate-400">
            <span>{hoveredNode.kind}</span>
            {hoveredNode.project_name && <span>· {hoveredNode.project_name}</span>}
            {hoveredNode.topic && <span>· #{hoveredNode.topic}</span>}
          </div>
        </div>
      )}

      {snapshot.nodes.length === 0 && (
        <div className="pointer-events-none absolute inset-0 flex items-center justify-center">
          <div className="rounded-xl border border-white/[0.08] bg-[#181A20]/90 px-6 py-4 text-center">
            <p className="text-sm font-medium text-slate-200">Your Second Brain constellation is empty</p>
            <p className="mt-1 text-xs text-slate-400">
              Create a note, capture a voice memo, or save memories from any coding thread.
            </p>
          </div>
        </div>
      )}
    </div>
  );
}
