import { useCallback, useEffect, useMemo, useState } from "react";
import { deduplicateProjects } from "../components/NewThreadModal";
import {
  browserListTabs,
  createOfflineSnapshot,
  getSnapshot,
  isTauriRuntime,
  listenHarnessEvents,
} from "../lib/tauri";
import type { BrowserTab, SessionView, StudioSnapshot } from "../lib/types";

interface InitialSelection {
  selectedProjectId: string | null;
  selectedSessionId: string | null;
  selectedThreadId: string | null;
}

export function useStudioSnapshot(
  initial: InitialSelection,
  showToast: (message: string, isError?: boolean) => void,
  onConnectedModel?: (model: string) => void,
) {
  const [snapshot, setSnapshot] = useState<StudioSnapshot>(() => createOfflineSnapshot());
  const [selectedProjectId, setSelectedProjectId] = useState<string | null>(
    initial.selectedProjectId,
  );
  const [selectedSessionId, setSelectedSessionId] = useState<string | null>(
    initial.selectedSessionId,
  );
  const [selectedThreadId, setSelectedThreadId] = useState<string | null>(
    initial.selectedThreadId,
  );
  const [browserTabs, setBrowserTabs] = useState<BrowserTab[]>([]);
  const [activeBrowserTabId, setActiveBrowserTabId] = useState<string | null>(null);
  const [splashFading, setSplashFading] = useState(false);
  const [splashMounted, setSplashMounted] = useState(true);

  const applySnapshot = useCallback(
    (next: StudioSnapshot) => {
      setSnapshot(next);
      setSelectedThreadId((prev) => prev ?? next.threads[0]?.summary.thread_id ?? null);
      const unique = deduplicateProjects(next.hierarchy?.projects ?? []);
      const firstProj = unique[0];
      if (firstProj) {
        setSelectedProjectId((prev) => prev ?? firstProj.project.id);
        if (firstProj.sessions[0]) {
          setSelectedSessionId((prev) => prev ?? firstProj.sessions[0].session.id);
        }
      }
      const connectedModel = next.connectors.find((c) => c.connected && c.model)?.model;
      if (connectedModel) onConnectedModel?.(connectedModel);
    },
    [onConnectedModel],
  );

  const refreshSnapshot = useCallback(async () => {
    try {
      const next = await getSnapshot();
      applySnapshot(next);
    } catch (err) {
      showToast(err instanceof Error ? err.message : String(err), true);
    }
  }, [applySnapshot, showToast]);

  useEffect(() => {
    const minDelay = new Promise<void>((resolve) => {
      window.setTimeout(resolve, 650);
    });
    let fadeTimer: number | null = null;
    void Promise.all([refreshSnapshot(), minDelay]).then(() => {
      setSplashFading(true);
      fadeTimer = window.setTimeout(() => setSplashMounted(false), 300);
    });
    let unlisten: (() => void) | null = null;
    void listenHarnessEvents(applySnapshot).then((fn) => {
      unlisten = fn;
    });
    if (isTauriRuntime()) {
      void browserListTabs()
        .then(({ tabs: restoredTabs, active_tab_id: restoredActiveId }) => {
          if (restoredTabs.length > 0) {
            setBrowserTabs(restoredTabs);
            setActiveBrowserTabId((prev) =>
              prev ??
              (restoredActiveId && restoredTabs.some((t) => t.id === restoredActiveId)
                ? restoredActiveId
                : (restoredTabs[0]?.id ?? null)),
            );
          }
        })
        .catch(() => {});
    }
    return () => {
      if (fadeTimer !== null) window.clearTimeout(fadeTimer);
      if (unlisten) unlisten();
    };
  }, [applySnapshot, refreshSnapshot]);

  const uniqueProjects = useMemo(
    () => deduplicateProjects(snapshot.hierarchy?.projects ?? []),
    [snapshot.hierarchy],
  );

  const activeProject = useMemo(
    () =>
      uniqueProjects.find((p) => p.project.id === selectedProjectId) ??
      uniqueProjects[0] ??
      null,
    [uniqueProjects, selectedProjectId],
  );

  const activeSession = useMemo<SessionView | null>(() => {
    for (const pv of uniqueProjects) {
      for (const sv of pv.sessions) {
        if (sv.session.id === selectedSessionId) return sv;
      }
    }
    return activeProject?.sessions[0] ?? null;
  }, [uniqueProjects, selectedSessionId, activeProject]);

  const activeThread = useMemo(
    () =>
      snapshot.threads.find((t) => t.summary.thread_id === selectedThreadId) ??
      snapshot.threads[0] ??
      null,
    [snapshot.threads, selectedThreadId],
  );

  const availableModels = useMemo(
    () =>
      snapshot.connectors
        .map((c) => c.model)
        .filter((m): m is string => Boolean(m)),
    [snapshot.connectors],
  );

  const activeWorkspacePath =
    activeThread?.summary.workspace_dir ||
    activeProject?.project.workspace_root ||
    snapshot.workspace ||
    null;

  const inspectorActivityCount =
    (activeSession?.session.task_dag.nodes.length ?? 0) +
    snapshot.diffs.length +
    snapshot.pending_approvals.length;

  return {
    snapshot,
    selectedProjectId,
    setSelectedProjectId,
    selectedSessionId,
    setSelectedSessionId,
    selectedThreadId,
    setSelectedThreadId,
    browserTabs,
    activeBrowserTabId,
    setBrowserTabs,
    setActiveBrowserTabId,
    splashFading,
    splashMounted,
    refreshSnapshot,
    uniqueProjects,
    activeProject,
    activeSession,
    activeThread,
    availableModels,
    activeWorkspacePath,
    inspectorActivityCount,
  };
}
