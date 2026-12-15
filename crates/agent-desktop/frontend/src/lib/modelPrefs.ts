export const MODEL_PREFS_STORAGE_KEY = "darkhorse.modelPrefs.v1";

export interface ModelPrefs {
  favorites: string[];
  hidden: string[];
  shown?: string[];
}

export const EMPTY_MODEL_PREFS: ModelPrefs = {
  favorites: [],
  hidden: [],
  shown: [],
};

export function isLegacyModelByDefault(model: string): boolean {
  const raw = model.trim().toLowerCase();
  if (!raw) return false;
  const bare = raw.includes("/") ? raw.slice(raw.lastIndexOf("/") + 1) : raw;

  if (bare.startsWith("claude")) {
    if (
      bare.includes("5-5") ||
      bare.includes("5.5") ||
      bare.includes("fable-5-2") ||
      bare.includes("fable-5.2") ||
      bare.includes("-6-") ||
      bare.includes("-6.")
    ) {
      return false;
    }
    return true;
  }

  if (
    bare.startsWith("gpt-3") ||
    bare.startsWith("gpt-4") ||
    bare.startsWith("gpt-5") ||
    bare.startsWith("chatgpt-4") ||
    bare.startsWith("chatgpt-5") ||
    bare.startsWith("o1") ||
    bare.startsWith("o3") ||
    bare.startsWith("o4")
  ) {
    return true;
  }

  if (
    bare.startsWith("deepseek-v2") ||
    bare.startsWith("deepseek-v3") ||
    bare.startsWith("deepseek-r1") ||
    bare.startsWith("deepseek-coder")
  ) {
    return true;
  }

  if (
    bare.startsWith("gemini-1") ||
    bare.startsWith("gemini-2") ||
    bare === "gemini-pro" ||
    bare === "gemini-flash"
  ) {
    return true;
  }

  if (
    bare.startsWith("grok-2") ||
    bare.startsWith("grok-3") ||
    bare.startsWith("kimi-k2") ||
    bare.startsWith("glm-4") ||
    bare.startsWith("qwen2") ||
    bare === "big-pickle"
  ) {
    return true;
  }

  return false;
}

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
      shown: sanitizeList(parsed.shown),
    };
  } catch {
    return { favorites: [], hidden: [], shown: [] };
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
        shown: sanitizeList(prefs.shown),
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
  const shownList = prefs.shown ?? [];
  const currentlyHidden = isModelHidden(prefs, trimmed);
  if (currentlyHidden) {
    return {
      ...prefs,
      hidden: prefs.hidden.filter((m) => m !== trimmed),
      shown:
        isLegacyModelByDefault(trimmed) && !shownList.includes(trimmed)
          ? [...shownList, trimmed]
          : shownList,
    };
  }
  return {
    ...prefs,
    hidden: prefs.hidden.includes(trimmed) ? prefs.hidden : [...prefs.hidden, trimmed],
    shown: shownList.filter((m) => m !== trimmed),
  };
}

export function showAllModels(prefs: ModelPrefs, allModels: readonly string[] = []): ModelPrefs {
  const legacyToReveal = allModels
    .map((m) => m.trim())
    .filter((m) => Boolean(m) && isLegacyModelByDefault(m));
  const nextShown = sanitizeList([...(prefs.shown ?? []), ...legacyToReveal]);
  if (prefs.hidden.length === 0 && nextShown.length === (prefs.shown ?? []).length) return prefs;
  return { ...prefs, hidden: [], shown: nextShown };
}

export function isModelFavorite(prefs: ModelPrefs, model: string): boolean {
  const trimmed = model.trim();
  return Boolean(trimmed) && prefs.favorites.includes(trimmed);
}

export function isModelHidden(prefs: ModelPrefs, model: string): boolean {
  const trimmed = model.trim();
  if (!trimmed) return false;
  if (prefs.hidden.includes(trimmed)) return true;
  if ((prefs.shown ?? []).includes(trimmed)) return false;
  return isLegacyModelByDefault(trimmed);
}

export function getVisibleModels(
  allModels: readonly string[],
  prefs: ModelPrefs,
  alwaysInclude: ReadonlyArray<string | null | undefined> = [],
): string[] {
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
    if (isModelHidden(prefs, trimmed) && !keepSet.has(trimmed)) continue;
    seen.add(trimmed);
    out.push(trimmed);
  }
  return out;
}
