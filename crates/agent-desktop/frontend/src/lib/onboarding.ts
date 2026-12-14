import type { ConnectorStatus, ProviderKind } from "./types";

export const ONBOARDING_STORAGE_KEY = "darkhorse.studio.onboarding.v1";

export type OnboardingStepId = "welcome" | "accounts" | "tour" | "sparky";

export const ONBOARDING_STEPS: readonly OnboardingStepId[] = [
  "welcome",
  "accounts",
  "tour",
  "sparky",
] as const;

export interface OnboardingState {
  version: 1;
  completed: boolean;
  skipped: boolean;
  completedAt: string | null;
}

export function createDefaultOnboardingState(): OnboardingState {
  return {
    version: 1,
    completed: false,
    skipped: false,
    completedAt: null,
  };
}

export function sanitizeOnboardingState(raw: unknown): OnboardingState {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) {
    return createDefaultOnboardingState();
  }
  const rec = raw as Record<string, unknown>;
  const completed = rec.completed === true;
  const skipped = completed && rec.skipped === true;
  const completedAt =
    completed && typeof rec.completedAt === "string" && rec.completedAt.trim().length > 0
      ? rec.completedAt
      : null;
  return {
    version: 1,
    completed,
    skipped,
    completedAt,
  };
}

export function loadOnboardingState(): OnboardingState {
  if (typeof window === "undefined" || !window.localStorage) {
    return createDefaultOnboardingState();
  }
  try {
    const raw = window.localStorage.getItem(ONBOARDING_STORAGE_KEY);
    if (!raw) return createDefaultOnboardingState();
    return sanitizeOnboardingState(JSON.parse(raw));
  } catch {
    return createDefaultOnboardingState();
  }
}

export function saveOnboardingState(state: OnboardingState): void {
  if (typeof window === "undefined" || !window.localStorage) return;
  try {
    window.localStorage.setItem(ONBOARDING_STORAGE_KEY, JSON.stringify(sanitizeOnboardingState(state)));
  } catch {
    void 0;
  }
}

export function markOnboardingCompleted(skipped = false): OnboardingState {
  const next: OnboardingState = {
    version: 1,
    completed: true,
    skipped,
    completedAt: new Date().toISOString(),
  };
  saveOnboardingState(next);
  return next;
}

export function resetOnboardingState(): OnboardingState {
  const next = createDefaultOnboardingState();
  saveOnboardingState(next);
  return next;
}

export function onboardingProviderKey(provider: ProviderKind): string {
  if (provider.kind === "custom") {
    const lowered = provider.name.trim().toLowerCase();
    return lowered === "github-mcp" ? "custom:github" : `custom:${lowered}`;
  }
  return provider.kind;
}

export function isProviderConnected(
  connectors: readonly ConnectorStatus[],
  provider: ProviderKind,
): boolean {
  const target = onboardingProviderKey(provider);
  return connectors.some((entry) => {
    if (onboardingProviderKey(entry.provider) !== target) return false;
    if (entry.connected) return true;
    return Array.isArray(entry.accounts) && entry.accounts.some((a) => a.active);
  });
}

export function countConnectedAccounts(connectors: readonly ConnectorStatus[]): number {
  const keys = new Set<string>();
  for (const entry of connectors) {
    const hasConnectedAccount =
      entry.connected ||
      (Array.isArray(entry.accounts) && entry.accounts.some((a) => a.active));
    if (hasConnectedAccount) {
      keys.add(onboardingProviderKey(entry.provider));
    }
  }
  return keys.size;
}
