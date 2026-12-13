import type { BrowserTab } from "../../lib/types";

export interface BrowserViewProps {
  tabs: BrowserTab[];
  activeTabId: string | null;
  muteNewTabsByDefault: boolean;
  muteShortcutEnabled: boolean;
  onChangeTabs: (tabs: BrowserTab[], activeTabId: string | null) => void;
  onNotify: (message: string, isError?: boolean) => void;
}

export interface ContextMenuState {
  tabId: string;
  x: number;
  y: number;
}

export function normalizeUrl(raw: string): string {
  const trimmed = raw.trim();
  if (!trimmed) return "https://example.com";
  if (/^https?:\/\//i.test(trimmed)) return trimmed;
  return `https://${trimmed}`;
}

export function hostnameLabel(url: string): string {
  try {
    const parsed = new URL(url);
    return parsed.hostname.replace(/^www\./, "") || url;
  } catch {
    return url;
  }
}

export const IS_MACOS =
  typeof navigator !== "undefined" &&
  /Mac|iPhone|iPad/i.test(navigator.platform || navigator.userAgent || "");

export const MUTE_SHORTCUT_LABEL = IS_MACOS ? "Cmd+M" : "Ctrl+M";
