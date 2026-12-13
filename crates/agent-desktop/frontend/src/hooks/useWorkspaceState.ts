import { useCallback, useEffect, useState } from "react";
import type { StudioViewId } from "../lib/types";
import { saveWorkspaceState, type PersistedWorkspaceState } from "../lib/workspaceState";

interface WorkspacePersistenceInput {
  selectedProjectId: string | null;
  selectedSessionId: string | null;
  selectedThreadId: string | null;
}

export function useWorkspacePersistence(
  initial: PersistedWorkspaceState,
  activeView: StudioViewId,
  selection: WorkspacePersistenceInput,
) {
  const [draftsByThread, setDraftsByThread] = useState(initial.draftsByThread);
  const [openTabs, setOpenTabs] = useState(initial.openTabs);

  useEffect(() => {
    if (selection.selectedThreadId) {
      setOpenTabs((prev) =>
        prev.includes(selection.selectedThreadId as string)
          ? prev
          : [...prev, selection.selectedThreadId as string],
      );
    }
  }, [selection.selectedThreadId]);

  const persist = useCallback(
    (settings: PersistedWorkspaceState["settings"]) => {
      saveWorkspaceState({
        version: 1,
        activeView,
        selectedProjectId: selection.selectedProjectId,
        selectedSessionId: selection.selectedSessionId,
        selectedThreadId: selection.selectedThreadId,
        openTabs,
        draftsByThread,
        settings,
      });
    },
    [
      activeView,
      draftsByThread,
      openTabs,
      selection.selectedProjectId,
      selection.selectedSessionId,
      selection.selectedThreadId,
    ],
  );

  return { draftsByThread, setDraftsByThread, openTabs, setOpenTabs, persist };
}
