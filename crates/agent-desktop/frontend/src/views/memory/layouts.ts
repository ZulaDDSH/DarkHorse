import type { GraphNode, GraphSnapshot, MemoryKind } from "../../lib/types.ts";

export type LayoutMode = "clusters" | "folders" | "timeline" | "wheel";

export interface Point2D {
  x: number;
  y: number;
}

export interface LayoutRegionLabel {
  id: string;
  label: string;
  x: number;
  y: number;
  color: string;
  width?: number;
  height?: number;
}

export interface ComputedLayout {
  positions: Record<string, Point2D>;
  labels: LayoutRegionLabel[];
  orbitRadius?: number;
}

const PROJECT_PALETTE = [
  "#7C8CF8",
  "#5BB5A2",
  "#D99B52",
  "#C77DBA",
  "#68A3E5",
  "#8FBC7A",
  "#D87A7A",
  "#9B8CE8",
];

const KIND_COLORS: Record<MemoryKind, string> = {
  note: "#94A3B8",
  decision: "#818CF8",
  voice: "#34D399",
  session_distill: "#F59E0B",
  commitment: "#F472B6",
};

export function hashString(input: string): number {
  let h = 2166136261;
  for (let i = 0; i < input.length; i += 1) {
    h ^= input.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  return h >>> 0;
}

export function nodeColor(node: GraphNode): string {
  if (node.project_id) {
    return PROJECT_PALETTE[hashString(node.project_id) % PROJECT_PALETTE.length];
  }
  return KIND_COLORS[node.kind] ?? "#94A3B8";
}

export function lerpPoint(a: Point2D, b: Point2D, t: number): Point2D {
  const clamped = Math.max(0, Math.min(1, t));
  return {
    x: a.x + (b.x - a.x) * clamped,
    y: a.y + (b.y - a.y) * clamped,
  };
}

export function computeLayout(
  snapshot: GraphSnapshot,
  mode: LayoutMode,
  width: number,
  height: number,
): ComputedLayout {
  const safeW = Math.max(width, 320);
  const safeH = Math.max(height, 240);
  switch (mode) {
    case "clusters":
      return computeClustersLayout(snapshot, safeW, safeH);
    case "folders":
      return computeFoldersLayout(snapshot, safeW, safeH);
    case "timeline":
      return computeTimelineLayout(snapshot, safeW, safeH);
    case "wheel":
      return computeWheelLayout(snapshot, safeW, safeH);
  }
}

function computeClustersLayout(
  snapshot: GraphSnapshot,
  width: number,
  height: number,
): ComputedLayout {
  const cx = width / 2;
  const cy = height / 2;
  const minDim = Math.min(width, height);
  const innerRadius = minDim * 0.28;
  const orbitRadius = minDim * 0.43;

  const connected: GraphNode[] = [];
  const inbox: GraphNode[] = [];
  for (const node of snapshot.nodes) {
    if (node.link_count === 0 && !node.project_id) {
      inbox.push(node);
    } else {
      connected.push(node);
    }
  }

  const positions: Record<string, Point2D> = {};
  const projectKeys = Array.from(
    new Set(connected.map((n) => n.project_id ?? "__linked__")),
  ).sort();
  const clusterCenters = new Map<string, Point2D>();
  projectKeys.forEach((key, idx) => {
    const angle = (idx / Math.max(1, projectKeys.length)) * Math.PI * 2 - Math.PI / 2;
    const dist = projectKeys.length === 1 ? 0 : innerRadius * 0.65;
    clusterCenters.set(key, {
      x: cx + Math.cos(angle) * dist,
      y: cy + Math.sin(angle) * dist,
    });
  });

  const groupIndex = new Map<string, number>();
  for (const node of connected) {
    const key = node.project_id ?? "__linked__";
    const center = clusterCenters.get(key) ?? { x: cx, y: cy };
    const localIdx = groupIndex.get(key) ?? 0;
    groupIndex.set(key, localIdx + 1);
    const goldenAngle = localIdx * 2.399963229728653;
    const r = Math.min(innerRadius * 0.55, 16 + Math.sqrt(localIdx + 1) * 18);
    positions[node.id] = {
      x: center.x + Math.cos(goldenAngle) * r,
      y: center.y + Math.sin(goldenAngle) * r,
    };
  }

  if (connected.length > 1 && connected.length <= 600) {
    const edgeList = snapshot.edges.filter(
      (e) => positions[e.src_id] !== undefined && positions[e.dst_id] !== undefined,
    );
    const iterations = connected.length > 200 ? 12 : 24;
    for (let iter = 0; iter < iterations; iter += 1) {
      for (const edge of edgeList) {
        const a = positions[edge.src_id];
        const b = positions[edge.dst_id];
        const dx = b.x - a.x;
        const dy = b.y - a.y;
        const dist = Math.hypot(dx, dy) || 1;
        const target = edge.kind === "same_project" ? 68 : 48;
        const pull = ((dist - target) / dist) * 0.08 * Math.max(0.2, edge.weight);
        a.x += dx * pull;
        a.y += dy * pull;
        b.x -= dx * pull;
        b.y -= dy * pull;
      }
      for (const node of connected) {
        const p = positions[node.id];
        const dx = p.x - cx;
        const dy = p.y - cy;
        const dist = Math.hypot(dx, dy);
        const maxInner = orbitRadius * 0.78;
        if (dist > maxInner) {
          const scale = maxInner / dist;
          p.x = cx + dx * scale;
          p.y = cy + dy * scale;
        }
      }
    }
  }

  inbox.forEach((node, idx) => {
    const angle = (idx / Math.max(1, inbox.length)) * Math.PI * 2 - Math.PI / 2;
    positions[node.id] = {
      x: cx + Math.cos(angle) * orbitRadius,
      y: cy + Math.sin(angle) * orbitRadius,
    };
  });

  const labels: LayoutRegionLabel[] = [];
  if (inbox.length > 0) {
    labels.push({
      id: "inbox-ring",
      label: `Inbox Orbit (${inbox.length})`,
      x: cx,
      y: cy - orbitRadius - 14,
      color: "#6B7280",
    });
  }

  return { positions, labels, orbitRadius };
}

function computeFoldersLayout(
  snapshot: GraphSnapshot,
  width: number,
  height: number,
): ComputedLayout {
  const padX = 48;
  const padY = 56;
  const usableW = Math.max(200, width - padX * 2);
  const usableH = Math.max(160, height - padY * 2);

  const groups = new Map<string, { label: string; color: string; nodes: GraphNode[] }>();
  for (const proj of snapshot.projects) {
    groups.set(proj.id, {
      label: proj.name,
      color: PROJECT_PALETTE[hashString(proj.id) % PROJECT_PALETTE.length],
      nodes: [],
    });
  }

  for (const node of snapshot.nodes) {
    const key = node.project_id ?? "__inbox__";
    let group = groups.get(key);
    if (!group) {
      group = {
        label: node.project_name ?? (key === "__inbox__" ? "Inbox / Global" : key),
        color:
          key === "__inbox__"
            ? "#64748B"
            : PROJECT_PALETTE[hashString(key) % PROJECT_PALETTE.length],
        nodes: [],
      };
      groups.set(key, group);
    }
    group.nodes.push(node);
  }

  const ordered = Array.from(groups.entries())
    .filter(([, g]) => g.nodes.length > 0)
    .sort(([aKey, a], [bKey, b]) => {
      if (aKey === "__inbox__") return 1;
      if (bKey === "__inbox__") return -1;
      return a.label.localeCompare(b.label);
    });

  const count = Math.max(1, ordered.length);
  const cols = Math.max(1, Math.ceil(Math.sqrt(count * (usableW / usableH))));
  const rows = Math.max(1, Math.ceil(count / cols));
  const cellW = usableW / cols;
  const cellH = usableH / rows;

  const positions: Record<string, Point2D> = {};
  const labels: LayoutRegionLabel[] = [];

  ordered.forEach(([key, group], idx) => {
    const col = idx % cols;
    const row = Math.floor(idx / cols);
    const x0 = padX + col * cellW;
    const y0 = padY + row * cellH;
    const innerW = Math.max(40, cellW - 28);
    const innerH = Math.max(40, cellH - 42);

    labels.push({
      id: key,
      label: `${group.label} (${group.nodes.length})`,
      x: x0 + 12,
      y: y0 + 18,
      color: group.color,
      width: cellW - 14,
      height: cellH - 14,
    });

    const sortedNodes = [...group.nodes].sort((a, b) =>
      (a.topic ?? "").localeCompare(b.topic ?? "") || a.title.localeCompare(b.title),
    );
    const subCols = Math.max(1, Math.ceil(Math.sqrt(sortedNodes.length)));
    const subRows = Math.max(1, Math.ceil(sortedNodes.length / subCols));

    sortedNodes.forEach((node, nIdx) => {
      const sc = nIdx % subCols;
      const sr = Math.floor(nIdx / subCols);
      positions[node.id] = {
        x: x0 + 20 + ((sc + 0.5) / subCols) * innerW,
        y: y0 + 34 + ((sr + 0.5) / subRows) * innerH,
      };
    });
  });

  return { positions, labels };
}

function computeTimelineLayout(
  snapshot: GraphSnapshot,
  width: number,
  height: number,
): ComputedLayout {
  const padLeft = 140;
  const padRight = 48;
  const padTop = 52;
  const padBottom = 42;
  const usableW = Math.max(120, width - padLeft - padRight);
  const usableH = Math.max(120, height - padTop - padBottom);

  const laneKeys: string[] = [];
  const laneNames = new Map<string, string>();
  for (const node of snapshot.nodes) {
    const key = node.project_id ?? "__inbox__";
    if (!laneNames.has(key)) {
      laneNames.set(key, node.project_name ?? (key === "__inbox__" ? "Inbox / Global" : key));
      laneKeys.push(key);
    }
  }
  laneKeys.sort((a, b) => {
    if (a === "__inbox__") return 1;
    if (b === "__inbox__") return -1;
    return (laneNames.get(a) ?? a).localeCompare(laneNames.get(b) ?? b);
  });

  const times = snapshot.nodes.map((n) => Date.parse(n.created_at) || 0);
  const minT = times.length > 0 ? Math.min(...times) : 0;
  const maxT = times.length > 0 ? Math.max(...times) : 1;
  const span = Math.max(1, maxT - minT);

  const positions: Record<string, Point2D> = {};
  const labels: LayoutRegionLabel[] = [];
  const laneH = usableH / Math.max(1, laneKeys.length);

  laneKeys.forEach((key, idx) => {
    const laneY = padTop + (idx + 0.5) * laneH;
    labels.push({
      id: key,
      label: laneNames.get(key) ?? key,
      x: 18,
      y: laneY,
      color:
        key === "__inbox__"
          ? "#64748B"
          : PROJECT_PALETTE[hashString(key) % PROJECT_PALETTE.length],
    });
  });

  const laneIndexMap = new Map<string, number>();
  laneKeys.forEach((k, i) => laneIndexMap.set(k, i));

  snapshot.nodes.forEach((node, idx) => {
    const key = node.project_id ?? "__inbox__";
    const laneIdx = laneIndexMap.get(key) ?? 0;
    const t = Date.parse(node.created_at) || minT;
    const ratio = maxT === minT ? (idx + 0.5) / Math.max(1, snapshot.nodes.length) : (t - minT) / span;
    const jitter = ((hashString(node.id) % 100) / 100 - 0.5) * Math.min(22, laneH * 0.35);
    positions[node.id] = {
      x: padLeft + ratio * usableW,
      y: padTop + (laneIdx + 0.5) * laneH + jitter,
    };
  });

  return { positions, labels };
}

function computeWheelLayout(
  snapshot: GraphSnapshot,
  width: number,
  height: number,
): ComputedLayout {
  const cx = width / 2;
  const cy = height / 2;
  const maxR = Math.min(width, height) * 0.42;
  const minR = Math.min(width, height) * 0.08;

  const sliceKeys: string[] = [];
  const sliceNames = new Map<string, string>();
  for (const node of snapshot.nodes) {
    const key = node.project_id ?? "__inbox__";
    if (!sliceNames.has(key)) {
      sliceNames.set(key, node.project_name ?? (key === "__inbox__" ? "Inbox" : key));
      sliceKeys.push(key);
    }
  }
  sliceKeys.sort((a, b) => {
    if (a === "__inbox__") return 1;
    if (b === "__inbox__") return -1;
    return (sliceNames.get(a) ?? a).localeCompare(sliceNames.get(b) ?? b);
  });

  const times = snapshot.nodes.map((n) => Date.parse(n.created_at) || 0);
  const minT = times.length > 0 ? Math.min(...times) : 0;
  const maxT = times.length > 0 ? Math.max(...times) : 1;
  const span = Math.max(1, maxT - minT);

  const sliceCount = Math.max(1, sliceKeys.length);
  const sliceAngle = (Math.PI * 2) / sliceCount;
  const sliceMap = new Map<string, number>();
  sliceKeys.forEach((k, i) => sliceMap.set(k, i));

  const positions: Record<string, Point2D> = {};
  const labels: LayoutRegionLabel[] = [];

  sliceKeys.forEach((key, idx) => {
    const midAngle = idx * sliceAngle + sliceAngle * 0.5 - Math.PI / 2;
    labels.push({
      id: key,
      label: sliceNames.get(key) ?? key,
      x: cx + Math.cos(midAngle) * (maxR + 24),
      y: cy + Math.sin(midAngle) * (maxR + 24),
      color:
        key === "__inbox__"
          ? "#64748B"
          : PROJECT_PALETTE[hashString(key) % PROJECT_PALETTE.length],
    });
  });

  snapshot.nodes.forEach((node) => {
    const key = node.project_id ?? "__inbox__";
    const sIdx = sliceMap.get(key) ?? 0;
    const t = Date.parse(node.created_at) || minT;
    const ageRatio = maxT === minT ? 0.5 : (t - minT) / span;
    const r = minR + ageRatio * (maxR - minR);
    const angularJitter = ((hashString(node.id) % 1000) / 1000) * 0.72 + 0.14;
    const angle = sIdx * sliceAngle + angularJitter * sliceAngle - Math.PI / 2;
    positions[node.id] = {
      x: cx + Math.cos(angle) * r,
      y: cy + Math.sin(angle) * r,
    };
  });

  return { positions, labels, orbitRadius: maxR };
}
