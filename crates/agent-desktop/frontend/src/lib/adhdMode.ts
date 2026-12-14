export const ADHD_STORAGE_KEY = "darkhorse.adhd.prefs.v1";

export const ADHD_SKILL_TAG_OPEN = "[DarkHorse ADHD Communication Guide]";
export const ADHD_SKILL_TAG_CLOSE = "[/DarkHorse ADHD Communication Guide]";

export const DEFAULT_ADHD_SKILL_TEXT = `Follow these ADHD-friendly communication rules for every reply:
1. Answer first: Put the outcome or main point in the very first sentence.
2. Keep it short and scannable: Aim under 120 words and at most 5 flat bullets unless the user explicitly asks for a deep report.
3. Use plain everyday English: Avoid jargon walls, nested lists, and huge tables. Explain technical terms in a few simple words if needed.
4. One thing at a time: Group status cleanly into Done, Next, and Needs You.
5. At most one question: Only ask when a decision is needed, and include your clear recommendation.`;

export interface AdhdPrefs {
  enabled: boolean;
  reduceMotion: boolean;
  calmTopBar: boolean;
  injectAdhdSkill: boolean;
  customSkillText: string;
}

export function createDefaultAdhdPrefs(): AdhdPrefs {
  return {
    enabled: false,
    reduceMotion: true,
    calmTopBar: true,
    injectAdhdSkill: true,
    customSkillText: DEFAULT_ADHD_SKILL_TEXT,
  };
}

export function sanitizeAdhdPrefs(raw: unknown): AdhdPrefs {
  const defaults = createDefaultAdhdPrefs();
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) {
    return defaults;
  }
  const rec = raw as Record<string, unknown>;
  const custom =
    typeof rec.customSkillText === "string" && rec.customSkillText.trim().length > 0
      ? rec.customSkillText
      : defaults.customSkillText;
  return {
    enabled: rec.enabled === true,
    reduceMotion: rec.reduceMotion !== false,
    calmTopBar: rec.calmTopBar !== false,
    injectAdhdSkill: rec.injectAdhdSkill !== false,
    customSkillText: custom,
  };
}

export function loadAdhdPrefs(): AdhdPrefs {
  if (typeof window === "undefined" || !window.localStorage) {
    return createDefaultAdhdPrefs();
  }
  try {
    const raw = window.localStorage.getItem(ADHD_STORAGE_KEY);
    if (!raw) return createDefaultAdhdPrefs();
    return sanitizeAdhdPrefs(JSON.parse(raw));
  } catch {
    return createDefaultAdhdPrefs();
  }
}

export function saveAdhdPrefs(prefs: AdhdPrefs): void {
  if (typeof window === "undefined" || !window.localStorage) return;
  try {
    window.localStorage.setItem(ADHD_STORAGE_KEY, JSON.stringify(sanitizeAdhdPrefs(prefs)));
  } catch {
    void 0;
  }
}

export function applyAdhdDocumentAttributes(prefs: AdhdPrefs): void {
  if (typeof document === "undefined") return;
  const root = document.documentElement;
  if (prefs.enabled) {
    root.setAttribute("data-adhd", "true");
    if (prefs.reduceMotion) {
      root.setAttribute("data-adhd-reduce-motion", "true");
    } else {
      root.removeAttribute("data-adhd-reduce-motion");
    }
  } else {
    root.removeAttribute("data-adhd");
    root.removeAttribute("data-adhd-reduce-motion");
  }
}

export function applyAdhdPromptPrefix(prompt: string, prefs: AdhdPrefs): string {
  const trimmed = prompt.trim();
  if (!trimmed || !prefs.enabled || !prefs.injectAdhdSkill) {
    return prompt;
  }
  if (trimmed.includes(ADHD_SKILL_TAG_OPEN)) {
    return prompt;
  }
  const skill = prefs.customSkillText.trim() || DEFAULT_ADHD_SKILL_TEXT;
  return `${ADHD_SKILL_TAG_OPEN}\n${skill}\n${ADHD_SKILL_TAG_CLOSE}\n\n${prompt}`;
}
