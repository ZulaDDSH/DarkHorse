import {
  Bug,
  Code2,
  Cpu,
  Database,
  Folder,
  Globe,
  Heart,
  MessageSquare,
  Rocket,
  Shield,
  Sparkles,
  Terminal,
  type LucideIcon,
} from "lucide-react";

export type EntityColor =
  | "default"
  | "indigo"
  | "rose"
  | "emerald"
  | "amber"
  | "sky"
  | "violet"
  | "pink";

export type EntityIcon =
  | "folder"
  | "message"
  | "code"
  | "rocket"
  | "terminal"
  | "sparkles"
  | "database"
  | "globe"
  | "shield"
  | "bug"
  | "cpu"
  | "heart";

export interface EntityMeta {
  customName?: string;
  color?: EntityColor;
  icon?: EntityIcon;
  archived?: boolean;
  archivedAt?: string;
  restoredHighlight?: boolean;
}

export type EntityMetaKind = "project" | "thread";

export type EntityMetaStore = {
  projects: Record<string, EntityMeta>;
  threads: Record<string, EntityMeta>;
};

export const ENTITY_META_STORAGE_KEY = "darkhorse.studio.entityMeta.v1";

export const ENTITY_COLORS: { id: EntityColor; label: string; dotClass: string; hex: string; textClass: string; bgClass: string }[] = [
  { id: "default", label: "Default", dotClass: "bg-[#687080]", hex: "#687080", textClass: "text-[#9AA2B1]", bgClass: "bg-[#687080]" },
  { id: "indigo", label: "Indigo", dotClass: "bg-indigo-400", hex: "#818cf8", textClass: "text-indigo-300", bgClass: "bg-indigo-400" },
  { id: "rose", label: "Rose", dotClass: "bg-rose-400", hex: "#fb7185", textClass: "text-rose-300", bgClass: "bg-rose-400" },
  { id: "emerald", label: "Emerald", dotClass: "bg-emerald-400", hex: "#34d399", textClass: "text-emerald-300", bgClass: "bg-emerald-400" },
  { id: "amber", label: "Amber", dotClass: "bg-amber-400", hex: "#fbbf24", textClass: "text-amber-300", bgClass: "bg-amber-400" },
  { id: "sky", label: "Sky", dotClass: "bg-sky-400", hex: "#38bdf8", textClass: "text-sky-300", bgClass: "bg-sky-400" },
  { id: "violet", label: "Violet", dotClass: "bg-violet-400", hex: "#a78bfa", textClass: "text-violet-300", bgClass: "bg-violet-400" },
  { id: "pink", label: "Pink", dotClass: "bg-pink-400", hex: "#f472b6", textClass: "text-pink-300", bgClass: "bg-pink-400" },
];

export const ENTITY_ICONS: { id: EntityIcon; label: string; Icon: LucideIcon }[] = [
  { id: "folder", label: "Folder", Icon: Folder },
  { id: "message", label: "Message", Icon: MessageSquare },
  { id: "code", label: "Code", Icon: Code2 },
  { id: "rocket", label: "Rocket", Icon: Rocket },
  { id: "terminal", label: "Terminal", Icon: Terminal },
  { id: "sparkles", label: "Sparkles", Icon: Sparkles },
  { id: "database", label: "Database", Icon: Database },
  { id: "globe", label: "Globe", Icon: Globe },
  { id: "shield", label: "Shield", Icon: Shield },
  { id: "bug", label: "Bug", Icon: Bug },
  { id: "cpu", label: "CPU", Icon: Cpu },
  { id: "heart", label: "Heart", Icon: Heart },
];

const COLOR_IDS: ReadonlySet<string> = new Set(ENTITY_COLORS.map((c) => c.id));
const ICON_IDS: ReadonlySet<string> = new Set(ENTITY_ICONS.map((i) => i.id));

export function sanitizeEntityMeta(raw: unknown): EntityMeta | undefined {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return undefined;
  const source = raw as Record<string, unknown>;
  const meta: EntityMeta = {};
  if (typeof source.customName === "string" && source.customName.trim()) {
    meta.customName = source.customName.trim().slice(0, 120);
  }
  if (typeof source.color === "string" && COLOR_IDS.has(source.color) && source.color !== "default") {
    meta.color = source.color as EntityColor;
  } else if (source.color === "default") {
    meta.color = "default";
  }
  if (typeof source.icon === "string" && ICON_IDS.has(source.icon)) {
    meta.icon = source.icon as EntityIcon;
  }
  if (source.archived === true) {
    meta.archived = true;
    if (typeof source.archivedAt === "string" && source.archivedAt.trim()) {
      meta.archivedAt = source.archivedAt.trim();
    }
  }
  if (source.restoredHighlight === true) {
    meta.restoredHighlight = true;
  }
  return Object.keys(meta).length > 0 ? meta : undefined;
}

function sanitizeStore(raw: unknown): EntityMetaStore {
  const empty: EntityMetaStore = { projects: {}, threads: {} };
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return empty;
  const source = raw as Record<string, unknown>;
  const result: EntityMetaStore = { projects: {}, threads: {} };
  for (const kind of ["projects", "threads"] as const) {
    const bucket = source[kind];
    if (!bucket || typeof bucket !== "object" || Array.isArray(bucket)) continue;
    for (const [id, value] of Object.entries(bucket as Record<string, unknown>)) {
      if (!id) continue;
      const meta = sanitizeEntityMeta(value);
      if (meta) result[kind][id] = meta;
    }
  }
  return result;
}

export function loadEntityMetaStore(): EntityMetaStore {
  if (typeof window === "undefined" || !window.localStorage) return { projects: {}, threads: {} };
  try {
    const raw = window.localStorage.getItem(ENTITY_META_STORAGE_KEY);
    if (!raw) return { projects: {}, threads: {} };
    return sanitizeStore(JSON.parse(raw) as unknown);
  } catch {
    return { projects: {}, threads: {} };
  }
}

export function saveEntityMetaStore(store: EntityMetaStore): void {
  if (typeof window === "undefined" || !window.localStorage) return;
  try {
    window.localStorage.setItem(ENTITY_META_STORAGE_KEY, JSON.stringify(sanitizeStore(store)));
  } catch {
    return;
  }
}

const listeners = new Set<(store: EntityMetaStore) => void>();
let cachedStore: EntityMetaStore | null = null;

function getCachedStore(): EntityMetaStore {
  if (!cachedStore) cachedStore = loadEntityMetaStore();
  return cachedStore;
}

export function getEntityMetaSnapshot(): EntityMetaStore {
  return getCachedStore();
}

export function subscribeEntityMeta(listener: (store: EntityMetaStore) => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function setEntityMeta(kind: EntityMetaKind, id: string, meta: EntityMeta): EntityMetaStore {
  const trimmedName = meta.customName?.trim();
  const clean: EntityMeta = {};
  if (trimmedName) clean.customName = trimmedName.slice(0, 120);
  if (meta.color && COLOR_IDS.has(meta.color)) clean.color = meta.color;
  if (meta.icon && ICON_IDS.has(meta.icon)) clean.icon = meta.icon;
  if (meta.archived === true) {
    clean.archived = true;
    if (meta.archivedAt?.trim()) clean.archivedAt = meta.archivedAt.trim();
  }
  if (meta.restoredHighlight === true) {
    clean.restoredHighlight = true;
  }
  const bucket = kind === "project" ? "projects" : "threads";
  const prev = getCachedStore();
  const nextBucket = { ...prev[bucket] };
  if (Object.keys(clean).length === 0) {
    delete nextBucket[id];
  } else {
    nextBucket[id] = clean;
  }
  const next: EntityMetaStore = { ...prev, [bucket]: nextBucket };
  cachedStore = next;
  saveEntityMetaStore(next);
  for (const listener of listeners) listener(next);
  return next;
}

export function clearEntityMeta(kind: EntityMetaKind, id: string): EntityMetaStore {
  return setEntityMeta(kind, id, {});
}

export function getEntityMeta(store: EntityMetaStore, kind: EntityMetaKind, id: string): EntityMeta | undefined {
  return kind === "project" ? store.projects[id] : store.threads[id];
}

export function displayNameFor(store: EntityMetaStore, kind: EntityMetaKind, id: string, fallback: string): string {
  const custom = getEntityMeta(store, kind, id)?.customName?.trim();
  return custom ? custom : fallback;
}

export function getEntityColorDef(color?: EntityColor) {
  return ENTITY_COLORS.find((c) => c.id === color) ?? ENTITY_COLORS[0];
}

export function getEntityIconDef(icon?: EntityIcon) {
  return ENTITY_ICONS.find((i) => i.id === icon);
}
