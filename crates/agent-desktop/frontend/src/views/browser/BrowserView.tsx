import { useCallback, useEffect, useRef, useState } from "react";
import {
  browserCloseTab,
  browserDockActiveTab,
  browserFocusTab,
  browserListTabs,
  browserNavigateTab,
  browserOpenTab,
  browserReloadTab,
  browserSetMuted,
  isTauriRuntime,
} from "../../lib/tauri";
import type { BrowserViewportBounds } from "../../lib/types";
import { BrowserContextMenu } from "./BrowserContextMenu";
import {
  IS_MACOS,
  hostnameLabel,
  normalizeUrl,
  type BrowserViewProps,
  type ContextMenuState,
} from "./BrowserShared";
import { BrowserTabStrip } from "./BrowserTabStrip";
import { BrowserToolbar } from "./BrowserToolbar";
import { BrowserViewport } from "./BrowserViewport";

export type { BrowserViewProps } from "./BrowserShared";

export function BrowserView({
  tabs,
  activeTabId,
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
  const tabsRef = useRef(tabs);
  const activeTabIdRef = useRef(activeTabId);
  const dockSeqRef = useRef(0);

  useEffect(() => {
    tabsRef.current = tabs;
    activeTabIdRef.current = activeTabId;
  }, [tabs, activeTabId]);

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
      .catch(() => {});
  }, [onChangeTabs]);

  const syncViewportBounds = useCallback(async () => {
    if (!isTauriRuntime()) return;
    const el = viewportRef.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return;
    const currentTabs = tabsRef.current;
    const currentActiveId = activeTabIdRef.current;
    const effectiveActiveId =
      currentTabs.find((t) => t.id === currentActiveId)?.id ?? currentTabs[0]?.id ?? "";
    if (!effectiveActiveId) return;
    const bounds: BrowserViewportBounds = {
      x: rect.left,
      y: rect.top,
      width: rect.width,
      height: rect.height,
    };
    const key = `${effectiveActiveId}|${bounds.x}|${bounds.y}|${bounds.width}|${bounds.height}`;
    if (lastDockedBoundsRef.current === key) return;
    lastDockedBoundsRef.current = key;
    const seq = ++dockSeqRef.current;
    try {
      const docked = await browserDockActiveTab(bounds);
      if (seq !== dockSeqRef.current) return;
      if (docked.id !== effectiveActiveId) return;
      const latestTabs = tabsRef.current;
      if (!latestTabs.some((t) => t.id === docked.id)) return;
      const latestActiveId = activeTabIdRef.current;
      const stillActive =
        latestTabs.find((t) => t.id === latestActiveId)?.id ?? latestTabs[0]?.id ?? "";
      if (stillActive !== docked.id) return;
      onChangeTabs(
        latestTabs.map((t) => (t.id === docked.id ? docked : t)),
        latestActiveId,
      );
    } catch (err) {
      if (lastDockedBoundsRef.current === key) {
        lastDockedBoundsRef.current = "";
      }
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
      const nextMuted = !target.is_muted;
      try {
        const res = await browserSetMuted(tabId, nextMuted);
        onChangeTabs(
          tabs.map((t) => (t.id === tabId ? res : t)),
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

  const handleOpenTab = async (rawUrl = "https://docs.anthropic.com") => {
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

  const contextTab = contextMenu ? (tabs.find((t) => t.id === contextMenu.tabId) ?? null) : null;
  const openTab = () => void handleOpenTab();

  return (
    <div className="flex h-full w-full flex-col overflow-hidden bg-[#0b0c10]">
      <BrowserTabStrip
        tabs={tabs}
        activeTabId={activeTabId}
        onFocusTab={(id) => void handleFocusTab(id)}
        onCloseTab={(id) => void handleCloseTab(id)}
        onToggleMute={(id) => void handleToggleMute(id)}
        onOpenTab={openTab}
        onContextMenu={setContextMenu}
      />
      <BrowserToolbar
        activeTab={activeTab}
        urlInput={urlInput}
        onUrlInputChange={setUrlInput}
        reloading={reloading}
        onReload={() => {
          if (activeTab) void handleReloadTab(activeTab.id);
        }}
        onNavigate={() => void handleNavigate()}
        onToggleMute={(id) => void handleToggleMute(id)}
      />
      <BrowserViewport
        activeTab={activeTab}
        isTauri={isTauri}
        reloadNonce={reloadNonce}
        viewportRef={viewportRef}
        onOpenTab={openTab}
      />
      <BrowserContextMenu
        contextMenu={contextMenu}
        contextTab={contextTab}
        onClose={() => setContextMenu(null)}
        onToggleMute={(id) => void handleToggleMute(id)}
        onReloadTab={(id) => void handleReloadTab(id)}
        onCloseTab={(id) => void handleCloseTab(id)}
      />
    </div>
  );
}
