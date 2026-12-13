export const MODEL_PREFS_STORAGE_KEY = "darkhorse.modelPrefs.v1";

export interface ModelPrefs {
  favorites: string[];
  hidden: string[];
}

export const EMPTY_MODEL_PREFS: ModelPrefs = {
  favorites: [],
  hidden: [],
};

function sanitizeList(raw: unknown): string[] {
  if (!Array.isArray(raw)) return [];
  const seen = new Set<string>();
  const out: string[] = [];
  for (const item of raw) {
    if (typeof item !== "string") continue;
    const trimmed = item.trim();
    if (trimmed && !seen.has(trimmed)) {
      seen.add(trimmed);
      out.push(trimmed);
    }
  }
  return out;
}

export function loadModelPrefs(): ModelPrefs {
  if (typeof window === "undefined") {
    return { favorites: [], hidden: [] };
  }
  try {
    const storage = window.localStorage;
    if (!storage) return { favorites: [], hidden: [] };
    const raw = storage.getItem(MODEL_PREFS_STORAGE_KEY);
    if (!raw) return { favorites: [], hidden: [] };
    const parsed = JSON.parse(raw) as Partial<ModelPrefs>;
    return {
      favorites: sanitizeList(parsed.favorites),
      hidden: sanitizeList(parsed.hidden),
    };
  } catch {
    return { favorites: [], hidden: [] };
  }
}

export function saveModelPrefs(prefs: ModelPrefs): void {
  if (typeof window === "undefined") return;
  try {
    const storage = window.localStorage;
    if (!storage) return;
    storage.setItem(
      MODEL_PREFS_STORAGE_KEY,
      JSON.stringify({
        favorites: sanitizeList(prefs.favorites),
        hidden: sanitizeList(prefs.hidden),
      }),
    );
  } catch {
    void 0;
  }
}

export function toggleFavoriteModel(prefs: ModelPrefs, model: string): ModelPrefs {
  const trimmed = model.trim();
  if (!trimmed) return prefs;
  const exists = prefs.favorites.includes(trimmed);
  return {
    ...prefs,
    favorites: exists
      ? prefs.favorites.filter((m) => m !== trimmed)
      : [...prefs.favorites, trimmed],
  };
}

export function toggleHiddenModel(prefs: ModelPrefs, model: string): ModelPrefs {
  const trimmed = model.trim();
  if (!trimmed) return prefs;
  const exists = prefs.hidden.includes(trimmed);
  return {
    ...prefs,
    hidden: exists
      ? prefs.hidden.filter((m) => m !== trimmed)
      : [...prefs.hidden, trimmed],
  };
}

export function showAllModels(prefs: ModelPrefs): ModelPrefs {
  if (prefs.hidden.length === 0) return prefs;
  return { ...prefs, hidden: [] };
}

export function isModelFavorite(prefs: ModelPrefs, model: string): boolean {
  const trimmed = model.trim();
  return Boolean(trimmed) && prefs.favorites.includes(trimmed);
}

export function isModelHidden(prefs: ModelPrefs, model: string): boolean {
  const trimmed = model.trim();
  return Boolean(trimmed) && prefs.hidden.includes(trimmed);
}

export function getVisibleModels(
  allModels: readonly string[],
  prefs: ModelPrefs,
  alwaysInclude: ReadonlyArray<string | null | undefined> = [],
): string[] {
  const hiddenSet = new Set(prefs.hidden);
  const keepSet = new Set(
    alwaysInclude
      .map((m) => m?.trim() ?? "")
      .filter(Boolean),
  );
  const seen = new Set<string>();
  const out: string[] = [];
  for (const entry of allModels) {
    const trimmed = entry?.trim();
    if (!trimmed || seen.has(trimmed)) continue;
    if (hiddenSet.has(trimmed) && !keepSet.has(trimmed)) continue;
    seen.add(trimmed);
    out.push(trimmed);
  }
  return out;
}
