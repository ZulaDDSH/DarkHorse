import { useCallback, useEffect, useRef, useState } from "react";
import {
  ExternalLink,
  Globe,
  Plus,
  RefreshCw,
  Volume2,
  VolumeX,
  X,
} from "lucide-react";
import {
  browserCloseTab,
  browserDockActiveTab,
  browserFocusTab,
  browserHideAllTabs,
  browserListTabs,
  browserNavigateTab,
  browserOpenTab,
  browserReloadTab,
  browserSetMuted,
  isTauriRuntime,
  openExternalUrl,
} from "../lib/tauri";
import type { BrowserTab, BrowserViewportBounds } from "../lib/types";

interface BrowserViewProps {
  tabs: BrowserTab[];
  activeTabId: string | null;
  defaultHomeUrl?: string;
  maxOpenTabs?: number;
  muteNewTabsByDefault: boolean;
  muteShortcutEnabled: boolean;
  onChangeTabs: (tabs: BrowserTab[], activeTabId: string | null) => void;
  onNotify: (message: string, isError?: boolean) => void;
}

interface ContextMenuState {
  tabId: string;
  x: number;
  y: number;
}

function normalizeUrl(raw: string): string {
  const trimmed = raw.trim();
  if (!trimmed) return "https://example.com";
  if (/^https?:\/\//i.test(trimmed)) return trimmed;
  return `https://${trimmed}`;
}

function hostnameLabel(url: string): string {
  try {
    const parsed = new URL(url);
    return parsed.hostname.replace(/^www\./, "") || url;
  } catch {
    return url;
  }
}

const IS_MACOS =
  typeof navigator !== "undefined" &&
  /Mac|iPhone|iPad/i.test(navigator.platform || navigator.userAgent || "");

const MUTE_SHORTCUT_LABEL = IS_MACOS ? "Cmd+M" : "Ctrl+M";

export function BrowserView({
  tabs,
  activeTabId,
  defaultHomeUrl = "https://www.google.com",
  maxOpenTabs = 8,
  muteNewTabsByDefault,
  muteShortcutEnabled,
  onChangeTabs,
  onNotify,
}: BrowserViewProps) {
  const isTauri = isTauriRuntime();
  const activeTab = tabs.find((t) => t.id === activeTabId) ?? tabs[0] ?? null;
  const [urlInput, setUrlInput] = useState(activeTab?.url ?? "https://docs.anthropic.com");
  const [contextMenu, setContextMenu] = useState<ContextMenuState | null>(null);
  const [reloadNonce, setReloadNonce] = useState(0);
  const [reloading, setReloading] = useState(false);
  const syncedRef = useRef(false);
  const viewportRef = useRef<HTMLDivElement | null>(null);
  const lastDockedBoundsRef = useRef<string>("");
  const tabsRef = useRef<BrowserTab[]>(tabs);
  const activeTabIdRef = useRef<string | null>(activeTabId);
  tabsRef.current = tabs;
  activeTabIdRef.current = activeTabId;

  useEffect(() => {
    if (activeTab) {
      setUrlInput(activeTab.url);
    }
  }, [activeTab?.id, activeTab?.url]);

  useEffect(() => {
    if (syncedRef.current || !isTauriRuntime()) return;
    syncedRef.current = true;
    void browserListTabs()
      .then(({ tabs: remoteTabs, active_tab_id: remoteActiveId }) => {
        if (remoteTabs.length > 0) {
          const restoredActiveId =
            remoteActiveId && remoteTabs.some((t) => t.id === remoteActiveId)
              ? remoteActiveId
              : (remoteTabs[0]?.id ?? null);
          onChangeTabs(remoteTabs, restoredActiveId);
        }
      })
      .catch(() => {
      });
  }, [onChangeTabs]);

  const syncViewportBounds = useCallback(async () => {
    if (!isTauriRuntime()) return;
    const el = viewportRef.current;
    if (!el) return;
    const { left, top, width, height } = el.getBoundingClientRect();
    const rect = { left, top, width, height };
    if (rect.width <= 0 || rect.height <= 0) return;
    const bounds: BrowserViewportBounds = {
      x: rect.left,
      y: rect.top,
      width: rect.width,
      height: rect.height,
    };
    const effectiveActiveId =
      tabsRef.current.find((t) => t.id === activeTabIdRef.current)?.id ?? tabsRef.current[0]?.id ?? "";
    const key = `${effectiveActiveId}|${bounds.x}|${bounds.y}|${bounds.width}|${bounds.height}`;
    if (lastDockedBoundsRef.current === key) return;
    lastDockedBoundsRef.current = key;
    try {
      const docked = await browserDockActiveTab(bounds);
      const latestTabs = tabsRef.current;
      const latestActiveId = activeTabIdRef.current;
      onChangeTabs(
        latestTabs.map((t) => (t.id === docked.id ? docked : t)),
        latestTabs.some((t) => t.id === latestActiveId) ? (latestActiveId as string) : docked.id,
      );
    } catch (err) {
      lastDockedBoundsRef.current = "";
      onNotify(
        `Native WebView docking failed: ${err instanceof Error ? err.message : String(err)}`,
        true,
      );
    }
  }, [onChangeTabs, onNotify]);

  useEffect(() => {
    if (!isTauri || !activeTab) return;
    void syncViewportBounds();
  }, [isTauri, activeTab?.id, syncViewportBounds]);

  useEffect(() => {
    if (!isTauri) return;
    const el = viewportRef.current;
    if (!el) return;
    const observer = new ResizeObserver(() => {
      void syncViewportBounds();
    });
    observer.observe(el);
    window.addEventListener("resize", syncViewportBounds);
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", syncViewportBounds);
    };
  }, [isTauri, activeTab?.id, syncViewportBounds]);

  useEffect(() => {
    return () => {
      if (isTauriRuntime()) void browserHideAllTabs().catch(() => {});
    };
  }, []);

  useEffect(() => {
    if (!contextMenu) return;
    const close = () => setContextMenu(null);
    window.addEventListener("click", close);
    window.addEventListener("contextmenu", close);
    return () => {
      window.removeEventListener("click", close);
      window.removeEventListener("contextmenu", close);
    };
  }, [contextMenu]);

  const handleToggleMute = useCallback(
    async (tabId: string) => {
      const target = tabs.find((t) => t.id === tabId);
      if (!target) return;
      if (!isTauriRuntime()) {
        onNotify(
          "Native tab muting is unavailable in browser preview — mute only works in the desktop app and will not silence iframe audio.",
          true,
        );
        return;
      }
      const nextMuted = !target.is_muted;
      try {
        const res = await browserSetMuted(tabId, nextMuted);
        onChangeTabs(
          tabsRef.current.map((t) => (t.id === tabId ? res : t)),
          activeTab?.id ?? tabId,
        );
        onNotify(
          `${res.is_muted ? "Muted" : "Unmuted"} tab "${target.title || hostnameLabel(target.url)}"`,
        );
      } catch (err) {
        onNotify(
          `Native mute failed: ${err instanceof Error ? err.message : String(err)}`,
          true,
        );
      }
    },
    [activeTab?.id, onChangeTabs, onNotify, tabs],
  );

  useEffect(() => {
    if (!muteShortcutEnabled) return;
    const onKeyDown = (e: KeyboardEvent) => {
      const key = e.key.toLowerCase();
      const isShortcut = IS_MACOS
        ? e.metaKey && !e.ctrlKey && !e.altKey && key === "m"
        : e.ctrlKey && !e.metaKey && !e.altKey && key === "m";
      if (isShortcut && activeTab) {
        e.preventDefault();
        void handleToggleMute(activeTab.id);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [activeTab, handleToggleMute, muteShortcutEnabled]);

  const handleOpenTab = async (rawUrl = defaultHomeUrl) => {
    if (tabs.length >= maxOpenTabs) {
      onNotify(`Tab limit reached (${maxOpenTabs}). Close a tab or raise the limit in Settings -> Browser.`, true);
      return;
    }
    const url = normalizeUrl(rawUrl);
    try {
      let created = await browserOpenTab(url, hostnameLabel(url));
      if (muteNewTabsByDefault && !created.is_muted) {
        try {
          created = await browserSetMuted(created.id, true);
        } catch (muteErr) {
          onNotify(
            `Tab opened, but native mute failed: ${muteErr instanceof Error ? muteErr.message : String(muteErr)}`,
            true,
          );
        }
      }
      onChangeTabs([...tabs, created], created.id);
      setUrlInput(created.url);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    }
  };

  const handleCloseTab = async (tabId: string) => {
    try {
      await browserCloseTab(tabId);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
      return;
    }
    const nextTabs = tabs.filter((t) => t.id !== tabId);
    const nextActive =
      activeTab?.id === tabId
        ? (nextTabs[nextTabs.length - 1]?.id ?? null)
        : (activeTab?.id ?? null);
    onChangeTabs(nextTabs, nextActive);
  };

  const handleFocusTab = async (tabId: string) => {
    try {
      const focused = await browserFocusTab(tabId);
      if (focused) {
        onChangeTabs(
          tabs.map((t) => (t.id === tabId ? focused : t)),
          focused.id,
        );
      } else {
        onChangeTabs(tabs, tabId);
      }
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    }
  };

  const handleReloadTab = async (tabId: string) => {
    if (!isTauriRuntime()) {
      setReloadNonce((n) => n + 1);
      return;
    }
    setReloading(true);
    try {
      const reloaded = await browserReloadTab(tabId);
      onChangeTabs(
        tabs.map((t) => (t.id === reloaded.id ? reloaded : t)),
        activeTab?.id ?? reloaded.id,
      );
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setReloading(false);
    }
  };

  const handleNavigate = async () => {
    const url = normalizeUrl(urlInput);
    if (!activeTab) {
      setUrlInput(url);
      await handleOpenTab(url);
      return;
    }
    try {
      const navigated = await browserNavigateTab(activeTab.id, url);
      if (navigated) {
        onChangeTabs(
          tabs.map((t) => (t.id === activeTab.id ? navigated : t)),
          activeTab.id,
        );
        setUrlInput(navigated.url);
      } else {
        onChangeTabs(
          tabs.map((t) =>
            t.id === activeTab.id ? { ...t, url, title: hostnameLabel(url) } : t,
          ),
          activeTab.id,
        );
        setUrlInput(url);
      }
    } catch (err) {
      setUrlInput(activeTab.url);
      onNotify(err instanceof Error ? err.message : String(err), true);
    }
  };

  const contextTab = contextMenu
    ? tabs.find((t) => t.id === contextMenu.tabId) ?? null
    : null;

  return (
    <div className="flex h-full w-full flex-col overflow-hidden bg-[#0b0c10]">
      {/* Tab Strip */}
      <div className="flex w-full items-center gap-1 overflow-x-auto border-b border-white/[0.07] bg-[#0e1016] px-3 pt-2">
        {tabs.map((tab) => {
          const isActive = activeTab?.id === tab.id;
          return (
            <div
              key={tab.id}
              role="tab"
              aria-selected={isActive}
              onClick={() => void handleFocusTab(tab.id)}
              onContextMenu={(e) => {
                e.preventDefault();
                e.stopPropagation();
                setContextMenu({ tabId: tab.id, x: e.clientX, y: e.clientY });
              }}
              className={`group flex max-w-[260px] min-w-[155px] cursor-pointer items-center justify-between gap-2 rounded-t-lg border border-b-0 px-3 py-2 text-xs transition ${
                isActive
                  ? "border-white/[0.1] bg-[#141720] text-white"
                  : "border-transparent bg-transparent text-slate-400 hover:bg-[#141720]/60 hover:text-slate-200"
              }`}
            >
              <div className="flex min-w-0 items-center gap-2">
                <Globe className="h-3.5 w-3.5 shrink-0 text-sky-400" />
                <span className="truncate font-medium">
                  {tab.title || hostnameLabel(tab.url)}
                </span>
              </div>

              <div className="flex shrink-0 items-center gap-1">
                <button
                  type="button"
                  aria-label={tab.is_muted ? "Unmute tab" : "Mute tab"}
                  aria-pressed={tab.is_muted}
                  onClick={(e) => {
                    e.stopPropagation();
                    void handleToggleMute(tab.id);
                  }}
                  title={tab.is_muted ? `Unmute Tab (${MUTE_SHORTCUT_LABEL})` : `Mute Tab (${MUTE_SHORTCUT_LABEL})`}
                  className={`rounded p-0.5 transition ${
                    tab.is_muted
                      ? "bg-amber-500/20 text-amber-300 hover:bg-amber-500/30"
                      : tab.is_playing_audio
                        ? "bg-sky-500/15 text-sky-300 hover:bg-sky-500/25"
                        : "text-slate-400 hover:bg-white/[0.1] hover:text-white"
                  }`}
                >
                  {tab.is_muted ? (
                    <VolumeX className="h-3.5 w-3.5" />
                  ) : (
                    <Volume2 className="h-3.5 w-3.5" />
                  )}
                </button>

                <button
                  type="button"
                  onClick={(e) => {
                    e.stopPropagation();
                    void handleCloseTab(tab.id);
                  }}
                  title="Close tab"
                  className="rounded p-0.5 text-slate-500 opacity-70 transition hover:bg-white/[0.1] hover:text-white group-hover:opacity-100"
                >
                  <X className="h-3 w-3" />
                </button>
              </div>
            </div>
          );
        })}

        <button
          type="button"
          onClick={() => void handleOpenTab()}
          title="Open new browser tab"
          className="mb-1 inline-flex items-center gap-1 rounded-lg p-1.5 text-xs text-slate-400 transition hover:bg-[#1b1f2b] hover:text-white"
        >
          <Plus className="h-3.5 w-3.5" />
        </button>
      </div>

      {/* URL & Controls Toolbar */}
      <div className="flex w-full items-center gap-2 border-b border-white/[0.07] bg-[#141720] px-4 py-2">
        <button
          type="button"
          onClick={() => activeTab && void handleReloadTab(activeTab.id)}
          disabled={!activeTab || reloading}
          title="Reload tab"
          className="rounded-lg p-1.5 text-slate-400 transition hover:bg-[#1b1f2b] hover:text-white disabled:opacity-40"
        >
          <RefreshCw className={`h-3.5 w-3.5 ${reloading ? "animate-spin" : ""}`} />
        </button>

        <form
          className="flex min-w-0 flex-1 items-center gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            void handleNavigate();
          }}
        >
          <input
            type="text"
            value={urlInput}
            onChange={(e) => setUrlInput(e.target.value)}
            placeholder="https://..."
            className="w-full rounded-lg border border-white/[0.1] bg-[#0b0c10] px-3 py-1.5 font-mono text-xs text-slate-100 outline-none focus:border-indigo-500"
          />
          <button
            type="submit"
            className="shrink-0 rounded-lg bg-indigo-500 px-3 py-1.5 text-xs font-semibold text-white transition hover:bg-indigo-400"
          >
            Go
          </button>
        </form>

        {activeTab && (
          <>
            <button
              type="button"
              onClick={() => void handleToggleMute(activeTab.id)}
              title={
                activeTab.is_muted
                  ? `Unmute active tab (${MUTE_SHORTCUT_LABEL})`
                  : `Mute active tab (${MUTE_SHORTCUT_LABEL})`
              }
              className={`inline-flex shrink-0 items-center gap-1.5 rounded-lg border px-2.5 py-1.5 text-xs font-medium transition ${
                activeTab.is_muted
                  ? "border-amber-500/40 bg-amber-500/15 text-amber-200 hover:bg-amber-500/25"
                  : "border-white/[0.1] bg-[#1b1f2b] text-slate-200 hover:text-white"
              }`}
            >
              {activeTab.is_muted ? (
                <>
                  <VolumeX className="h-3.5 w-3.5" />
                  <span>Muted</span>
                </>
              ) : (
                <>
                  <Volume2 className="h-3.5 w-3.5" />
                  <span>Audio On</span>
                </>
              )}
            </button>

            <button
              type="button"
              onClick={() => void openExternalUrl(activeTab.url)}
              title="Open in system browser"
              className="rounded-lg border border-white/[0.1] bg-[#1b1f2b] p-1.5 text-slate-300 transition hover:text-white"
            >
              <ExternalLink className="h-3.5 w-3.5" />
            </button>
          </>
        )}
      </div>

      {/* Viewport Area */}
      <div className="relative min-h-0 w-full flex-1 overflow-hidden">
        {!activeTab ? (
          <div className="flex h-full w-full flex-col items-center justify-center p-8 text-center">
            <Globe className="h-8 w-8 text-slate-600" />
            <p className="mt-3 text-sm font-medium text-slate-200">No Open Browser Tabs</p>
            <p className="mt-1 text-xs text-slate-400">
              Open a built-in browser tab with per-tab mute control ({MUTE_SHORTCUT_LABEL}).
            </p>
            <button
              type="button"
              onClick={() => void handleOpenTab()}
              className="mt-4 inline-flex items-center gap-1.5 rounded-lg bg-indigo-500 px-3.5 py-2 text-xs font-semibold text-white hover:bg-indigo-400"
            >
              <Plus className="h-3.5 w-3.5" />
              New Tab
            </button>
          </div>
        ) : (
          <div className="flex h-full w-full flex-col">
            <div className="flex items-center justify-between border-b border-white/[0.05] bg-[#101218] px-4 py-1.5 text-[11px] text-slate-400">
              <span className="truncate font-mono">{activeTab.url}</span>
              <span className="shrink-0">
                {activeTab.is_muted
                  ? `Native WebView audio muted · Press ${MUTE_SHORTCUT_LABEL} to unmute`
                  : `Right-click any tab or press ${MUTE_SHORTCUT_LABEL} to mute`}
              </span>
            </div>
            {isTauri ? (
              <div
                ref={viewportRef}
                data-browser-viewport={activeTab.id}
                className="h-full w-full flex-1 bg-[#141720]"
              />
            ) : (
              <>
                <div
                  ref={viewportRef}
                  data-browser-viewport={activeTab.id}
                  className="flex h-full w-full flex-1 flex-col"
                >
                  <iframe
                    key={`${activeTab.id}-${reloadNonce}`}
                    src={activeTab.url}
                    title={activeTab.title}
                    sandbox="allow-scripts allow-same-origin allow-forms allow-popups"
                    className="h-full w-full flex-1 border-0 bg-white"
                  />
                </div>
                <p className="border-t border-white/[0.05] bg-[#101218] px-4 py-1.5 text-[11px] text-slate-500">
                  Inline preview — launch darkhorse-desktop for inline child WebViews ({MUTE_SHORTCUT_LABEL}).
                </p>
              </>
            )}
          </div>
        )}
      </div>

      {/* Tab Right-Click Context Menu */}
      {contextMenu && contextTab && (
        <div
          style={{ left: contextMenu.x, top: contextMenu.y }}
          className="fixed z-50 w-44 overflow-hidden rounded-lg border border-white/[0.12] bg-[#141720] py-1 text-xs shadow-2xl"
          onClick={(e) => e.stopPropagation()}
        >
          <button
            type="button"
            onClick={() => {
              setContextMenu(null);
              void handleToggleMute(contextTab.id);
            }}
            className="flex w-full items-center gap-2 px-3 py-2 text-left text-slate-200 transition hover:bg-[#1b1f2b]"
          >
            {contextTab.is_muted ? (
              <>
                <Volume2 className="h-3.5 w-3.5 text-sky-400" />
                <span>Unmute Tab</span>
              </>
            ) : (
              <>
                <VolumeX className="h-3.5 w-3.5 text-amber-400" />
                <span>Mute Tab</span>
              </>
            )}
          </button>
          <button
            type="button"
            onClick={() => {
              setContextMenu(null);
              void handleReloadTab(contextTab.id);
            }}
            className="flex w-full items-center gap-2 px-3 py-2 text-left text-slate-200 transition hover:bg-[#1b1f2b]"
          >
            <RefreshCw className="h-3.5 w-3.5 text-slate-400" />
            <span>Reload Tab</span>
          </button>
          <div className="my-1 border-t border-white/[0.06]" />
          <button
            type="button"
            onClick={() => {
              setContextMenu(null);
              void handleCloseTab(contextTab.id);
            }}
            className="flex w-full items-center gap-2 px-3 py-2 text-left text-rose-300 transition hover:bg-rose-500/15"
          >
            <X className="h-3.5 w-3.5" />
            <span>Close Tab</span>
          </button>
        </div>
      )}
    </div>
  );
}
