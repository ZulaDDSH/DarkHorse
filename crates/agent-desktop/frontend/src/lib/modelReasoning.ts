export const MODEL_REASONING_STORAGE_KEY = "darkhorse.model.reasoning.v1";

export interface ReasoningLevelOption {
  id: string;
  label: string;
  shortLabel: string;
  description: string;
}

export interface ModelReasoningSpec {
  systemLabel: string;
  levels: readonly ReasoningLevelOption[];
  defaultLevel: string;
}

const OPT_NONE: ReasoningLevelOption = {
  id: "none",
  label: "None",
  shortLabel: "None",
  description: "No reasoning tokens",
};

const OPT_OFF: ReasoningLevelOption = {
  id: "off",
  label: "Off",
  shortLabel: "Off",
  description: "Standard response without extended thinking",
};

const OPT_FAST: ReasoningLevelOption = {
  id: "fast",
  label: "Fast",
  shortLabel: "Fast",
  description: "Claude Fast Mode — lowest latency",
};

const OPT_MINIMAL: ReasoningLevelOption = {
  id: "minimal",
  label: "Minimal",
  shortLabel: "Min",
  description: "Minimal reasoning for quick tasks",
};

const OPT_LOW: ReasoningLevelOption = {
  id: "low",
  label: "Low",
  shortLabel: "Low",
  description: "Light reasoning, faster turnaround",
};

const OPT_MEDIUM: ReasoningLevelOption = {
  id: "medium",
  label: "Medium",
  shortLabel: "Med",
  description: "Balanced reasoning depth and speed",
};

const OPT_HIGH: ReasoningLevelOption = {
  id: "high",
  label: "High",
  shortLabel: "High",
  description: "Deep reasoning for complex coding",
};

const OPT_XHIGH: ReasoningLevelOption = {
  id: "xhigh",
  label: "Extra High",
  shortLabel: "XHigh",
  description: "Extended deep reasoning budget",
};

const OPT_MAX: ReasoningLevelOption = {
  id: "max",
  label: "Max",
  shortLabel: "Max",
  description: "Maximum provider reasoning depth",
};

const OPT_ULTRACODE: ReasoningLevelOption = {
  id: "ultracode",
  label: "Ultracode (Max)",
  shortLabel: "Ultracode",
  description: "Maximum Claude deep thinking (--effort max / 32k budget)",
};

export function getReasoningSpecForModel(modelId: string | null | undefined): ModelReasoningSpec | null {
  const raw = (modelId ?? "").trim();
  if (!raw) return null;
  const lower = raw.toLowerCase();

  if (lower.startsWith("freebuff/") || lower === "freebuff") {
    return null;
  }

  if (
    lower.startsWith("opencode/") ||
    lower.startsWith("opencode-go/") ||
    lower.startsWith("opencode_go/")
  ) {
    const bare = lower.replace(/^opencode(?:[-_]go)?\//, "");
    if (bare.startsWith("deepseek")) {
      return {
        systemLabel: "OpenCode Variant",
        levels: [OPT_LOW, OPT_HIGH, OPT_MAX],
        defaultLevel: "high",
      };
    }
    if (bare.startsWith("hy4")) {
      return {
        systemLabel: "OpenCode Variant",
        levels: [OPT_NONE, OPT_HIGH],
        defaultLevel: "high",
      };
    }
    if (bare.startsWith("muse")) {
      return {
        systemLabel: "OpenCode Variant",
        levels: [OPT_MINIMAL, OPT_LOW, OPT_MEDIUM, OPT_HIGH],
        defaultLevel: "medium",
      };
    }
    if (
      bare.startsWith("gpt-5") ||
      bare.startsWith("gpt-6") ||
      bare.includes("codex") ||
      bare.includes("astra") ||
      bare.includes("terra") ||
      bare.includes("sol") ||
      bare.includes("luna")
    ) {
      return {
        systemLabel: "OpenCode Variant",
        levels: [OPT_MINIMAL, OPT_LOW, OPT_MEDIUM, OPT_HIGH, OPT_XHIGH],
        defaultLevel: "medium",
      };
    }
    return {
      systemLabel: "OpenCode Variant",
      levels: [OPT_LOW, OPT_MEDIUM, OPT_HIGH, OPT_MAX],
      defaultLevel: "medium",
    };
  }

  const normalized = lower.includes("/") ? lower.slice(lower.lastIndexOf("/") + 1) : lower;

  if (normalized.startsWith("claude")) {
    if (normalized.includes("haiku")) {
      return {
        systemLabel: "Claude Effort",
        levels: [OPT_OFF, OPT_LOW, OPT_MEDIUM, OPT_HIGH],
        defaultLevel: "low",
      };
    }
    if (normalized.endsWith("-fast")) {
      return {
        systemLabel: "Claude Speed & Effort",
        levels: [OPT_FAST, OPT_LOW, OPT_MEDIUM, OPT_HIGH],
        defaultLevel: "fast",
      };
    }
    if (
      normalized.includes("4-6") ||
      normalized.includes("4.6") ||
      normalized.includes("-5") ||
      normalized.includes("fable")
    ) {
      return {
        systemLabel: "Claude Effort & Ultracode",
        levels: [OPT_FAST, OPT_LOW, OPT_MEDIUM, OPT_HIGH, OPT_XHIGH, OPT_ULTRACODE],
        defaultLevel: "medium",
      };
    }
    return {
      systemLabel: "Claude Thinking",
      levels: [OPT_OFF, OPT_LOW, OPT_MEDIUM, OPT_HIGH, OPT_ULTRACODE],
      defaultLevel: "medium",
    };
  }

  if (
    normalized.startsWith("gpt-4o") ||
    normalized.startsWith("gpt-4.1") ||
    normalized.startsWith("gpt-4-")
  ) {
    return null;
  }

  if (normalized.includes("luna")) {
    return {
      systemLabel: "OpenAI Reasoning Effort",
      levels: [OPT_NONE, OPT_LOW, OPT_MEDIUM, OPT_HIGH],
      defaultLevel: "none",
    };
  }

  if (
    normalized.startsWith("gpt-5") ||
    normalized.startsWith("gpt-6") ||
    normalized.includes("codex") ||
    normalized.includes("astra") ||
    normalized.includes("terra") ||
    normalized.includes("sol") ||
    normalized.startsWith("chatgpt-5")
  ) {
    return {
      systemLabel: "OpenAI Reasoning Effort",
      levels: [OPT_MINIMAL, OPT_LOW, OPT_MEDIUM, OPT_HIGH, OPT_XHIGH],
      defaultLevel: "medium",
    };
  }

  if (
    normalized.startsWith("o1") ||
    normalized.startsWith("o3") ||
    normalized.startsWith("o4")
  ) {
    return {
      systemLabel: "OpenAI Reasoning Effort",
      levels: [OPT_LOW, OPT_MEDIUM, OPT_HIGH],
      defaultLevel: "medium",
    };
  }

  if (
    normalized.startsWith("gemini-2.5") ||
    normalized.startsWith("gemini-3") ||
    normalized.startsWith("gemini-4")
  ) {
    if (normalized.includes("flash")) {
      return {
        systemLabel: "Gemini Thinking",
        levels: [OPT_NONE, OPT_LOW, OPT_MEDIUM, OPT_HIGH],
        defaultLevel: "medium",
      };
    }
    return {
      systemLabel: "Gemini Thinking",
      levels: [OPT_LOW, OPT_MEDIUM, OPT_HIGH],
      defaultLevel: "medium",
    };
  }

  if (
    normalized.startsWith("deepseek-r1") ||
    normalized.startsWith("deepseek-reasoner") ||
    normalized.startsWith("deepseek-v4") ||
    normalized.startsWith("deepseek-flash")
  ) {
    return {
      systemLabel: "DeepSeek Reasoning",
      levels: [OPT_LOW, OPT_MEDIUM, OPT_HIGH, OPT_MAX],
      defaultLevel: "medium",
    };
  }

  if (
    normalized.startsWith("grok-3-mini") ||
    normalized.startsWith("grok-4") ||
    normalized.startsWith("grok-code")
  ) {
    return {
      systemLabel: "xAI Reasoning",
      levels: [OPT_LOW, OPT_HIGH],
      defaultLevel: "high",
    };
  }

  return null;
}

export type ReasoningPrefsMap = Record<string, string>;

export function loadModelReasoningPrefs(): ReasoningPrefsMap {
  if (typeof window === "undefined" || !window.localStorage) return {};
  try {
    const raw = window.localStorage.getItem(MODEL_REASONING_STORAGE_KEY);
    if (!raw) return {};
    const parsed = JSON.parse(raw);
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) return {};
    const out: ReasoningPrefsMap = {};
    for (const [k, v] of Object.entries(parsed as Record<string, unknown>)) {
      if (typeof v === "string" && v.trim().length > 0) {
        out[k] = v.trim();
      }
    }
    return out;
  } catch {
    return {};
  }
}

export function saveModelReasoningPrefs(prefs: ReasoningPrefsMap): void {
  if (typeof window === "undefined" || !window.localStorage) return;
  try {
    window.localStorage.setItem(MODEL_REASONING_STORAGE_KEY, JSON.stringify(prefs));
  } catch {
    void 0;
  }
}

export function resolveReasoningLevelForModel(
  modelId: string | null | undefined,
  prefs: ReasoningPrefsMap,
): string | null {
  const spec = getReasoningSpecForModel(modelId);
  if (!spec || !modelId) return null;
  const saved = prefs[modelId.trim()];
  if (saved && spec.levels.some((l) => l.id === saved)) {
    return saved;
  }
  return spec.defaultLevel;
}
