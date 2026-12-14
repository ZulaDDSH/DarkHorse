export type SparkyBrainSetupPath = "choose" | "google_ai_studio" | "own_model";

export interface SparkyFreeProviderPreset {
  id: "gemini" | "groq" | "openrouter";
  label: string;
  tagline: string;
  keyUrl: string;
  keyPlaceholder: string;
  baseUrl: string;
  defaultModel: string;
  providerName: string;
  privacyNote: string;
}

export const GOOGLE_AI_STUDIO_PRESET: SparkyFreeProviderPreset = {
  id: "gemini",
  label: "Google AI Studio (Free)",
  tagline: "Smart Gemini 2.5 Flash · 1M context · Free key, no credit card",
  keyUrl: "https://aistudio.google.com/apikey",
  keyPlaceholder: "AIzaSy...",
  baseUrl: "https://generativelanguage.googleapis.com/v1beta/openai",
  defaultModel: "gemini-2.5-flash",
  providerName: "gemini",
  privacyNote:
    "Google's free tier may use prompts to improve models. You can switch Sparky to any private or paid provider anytime.",
};

export const SECONDARY_FREE_PRESETS: SparkyFreeProviderPreset[] = [
  {
    id: "groq",
    label: "Groq Free",
    tagline: "Llama 3.3 70B · Ultra-fast voice replies · No credit card",
    keyUrl: "https://console.groq.com/keys",
    keyPlaceholder: "gsk_...",
    baseUrl: "https://api.groq.com/openai/v1",
    defaultModel: "groq/llama-3.3-70b-versatile",
    providerName: "groq",
    privacyNote: "Groq's free tier has daily token limits; great for short voice exchanges.",
  },
  {
    id: "openrouter",
    label: "OpenRouter Free",
    tagline: "Auto-picks free models · ~50 req/day",
    keyUrl: "https://openrouter.ai/keys",
    keyPlaceholder: "sk-or-v1-...",
    baseUrl: "https://openrouter.ai/api/v1",
    defaultModel: "openrouter/free",
    providerName: "openrouter",
    privacyNote: "Free unfunded OpenRouter accounts allow roughly 50 requests per day.",
  },
];

export const SPARKY_SETUP_SCRIPTS = {
  intro:
    "I can run on a free Google AI Studio key with no credit card, or switch to any model you already have in DarkHorse. Pick whichever path you want and I will walk you through it.",
  googleOpen:
    "I opened Google AI Studio in your browser. Sign in with Google, click Create API key, copy it, and paste it right here. I will switch myself over to Gemini 2.5 Flash automatically.",
  googleReady:
    "Paste your Google AI Studio key below and click Connect and Switch. I will save it and switch myself over right away.",
  ownModel:
    "Pick any connected model below and I will switch immediately, or connect another provider like Groq, OpenRouter, Claude, or OpenAI.",
  switched: (label: string) =>
    `Done. I have switched myself over to ${label} and I am ready whenever you are.`,
  connectedAndSwitched: (providerLabel: string, modelLabel: string) =>
    `${providerLabel} is connected. I have switched myself over to ${modelLabel} and I am ready whenever you are.`,
} as const;

export type SparkyBrainCommand =
  | { kind: "switch_model"; model: string }
  | { kind: "open_setup"; preferredPath: SparkyBrainSetupPath };

const SETUP_EXPLICIT_RE =
  /\b(?:set\s*up|setup|connect|configure|walk\s+me\s+through)\b.*\b(?:google\s*ai\s*studio|gemini|sparky(?:'s)?\s*(?:brain|model)|free\s*(?:brain|model|key)|groq|openrouter)\b/i;

const BRAIN_MENU_RE =
  /\b(?:change|switch|setup|set\s*up|configure)\s+(?:your|sparky(?:'s)?)\s+(?:brain|model|provider)\b/i;

const SWITCH_MODEL_RE =
  /^(?:please\s+)?(?:sparky[,:\s]+)?(?:switch|change|use|set)\s+(?:(?:your|sparky(?:'s)?|my|the)\s+)?(?:(?:model|brain)\s+(?:to\s+)?)?(?:to\s+)?(.+?)(?:\s+please)?[.!?]*$/i;

const NON_MODEL_TARGET_RE =
  /\b(?:branch|git|worktree|tab|window|view|theme|voice|mic|microphone|speaker|project|workspace|chat|thread|file|folder|dir|directory|main|master|dev)\b/i;

const KNOWN_MODEL_HINT_RE =
  /\b(?:gemini|google\s*ai\s*studio|ai\s*studio|claude|sonnet|haiku|opus|gpt|openai|codex|o1|o3|o4|deepseek|llama|meta|grok|xai|groq|openrouter|opencode|flash|mini)\b/i;

export function formatFriendlyModelName(model: string): string {
  const trimmed = model.trim();
  if (!trimmed) return "your model";
  const last = trimmed.includes("/") ? trimmed.split("/").pop() ?? trimmed : trimmed;
  return last
    .replace(/[-_]+/g, " ")
    .replace(/\b\w/g, (ch) => ch.toUpperCase())
    .replace(/\bGpt\b/g, "GPT")
    .replace(/\bXai\b/g, "xAI")
    .trim();
}

export function matchAvailableModel(
  query: string,
  availableModels: string[],
): string | null {
  const normalizedQuery = query
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9./\s-]/g, " ")
    .replace(/\s+/g, " ");
  if (!normalizedQuery || availableModels.length === 0) return null;

  const exact = availableModels.find(
    (m) => m.trim().toLowerCase() === normalizedQuery,
  );
  if (exact) return exact;

  const queryTokens = normalizedQuery
    .replace(/[-_./]+/g, " ")
    .split(/\s+/)
    .filter((tok) => tok.length > 0 && tok !== "model" && tok !== "please");
  if (queryTokens.length === 0) return null;

  let bestModel: string | null = null;
  let bestScore = 0;

  for (const candidate of availableModels) {
    const lower = candidate.trim().toLowerCase();
    const flat = lower.replace(/[-_./]+/g, " ");
    let score = 0;

    if (flat.includes(normalizedQuery.replace(/[-_./]+/g, " "))) {
      score += 10;
    }

    let matchedTokens = 0;
    for (const tok of queryTokens) {
      if (flat.includes(tok)) {
        matchedTokens += 1;
        score += tok.length >= 4 ? 3 : 2;
      }
    }

    if (matchedTokens === queryTokens.length) {
      score += 6;
    } else if (matchedTokens === 0) {
      continue;
    }

    // Prefer gemini-2.5-flash when user simply asks for "gemini" or "google ai studio"
    if (
      (normalizedQuery.includes("gemini") || normalizedQuery.includes("ai studio")) &&
      lower === "gemini-2.5-flash"
    ) {
      score += 4;
    }

    if (score > bestScore) {
      bestScore = score;
      bestModel = candidate;
    }
  }

  return bestScore >= 4 ? bestModel : null;
}

export function detectSparkyBrainCommand(
  prompt: string,
  availableModels: string[],
): SparkyBrainCommand | null {
  const trimmed = prompt.trim();
  if (!trimmed || trimmed.length > 140) return null;

  if (SETUP_EXPLICIT_RE.test(trimmed)) {
    const wantsGoogle = /google\s*ai\s*studio|gemini|free/i.test(trimmed);
    return {
      kind: "open_setup",
      preferredPath: wantsGoogle ? "google_ai_studio" : "own_model",
    };
  }

  const match = SWITCH_MODEL_RE.exec(trimmed);
  if (match) {
    const target = (match[1] ?? "").trim();
    if (target && !NON_MODEL_TARGET_RE.test(target) && KNOWN_MODEL_HINT_RE.test(target)) {
      const matched = matchAvailableModel(target, availableModels);
      if (matched) {
        return { kind: "switch_model", model: matched };
      }
      if (/google\s*ai\s*studio|ai\s*studio|gemini/i.test(target)) {
        return { kind: "open_setup", preferredPath: "google_ai_studio" };
      }
      return { kind: "open_setup", preferredPath: "own_model" };
    }
  }

  if (BRAIN_MENU_RE.test(trimmed)) {
    return { kind: "open_setup", preferredPath: "choose" };
  }

  return null;
}
