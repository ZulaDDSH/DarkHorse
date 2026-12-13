import { useCallback, useState } from "react";
import type { StudioViewId } from "../lib/types";

export function useViewHistory(initialView: StudioViewId) {
  const [viewHistory, setViewHistory] = useState<StudioViewId[]>([initialView]);
  const [historyIndex, setHistoryIndex] = useState(0);
  const activeView = viewHistory[historyIndex] ?? initialView;

  const navigateView = useCallback(
    (view: StudioViewId) => {
      setViewHistory((prev) => {
        const sliced = prev.slice(0, historyIndex + 1);
        if (sliced[sliced.length - 1] === view) return sliced;
        const next = [...sliced, view];
        setHistoryIndex(next.length - 1);
        return next;
      });
    },
    [historyIndex],
  );

  const goBack = useCallback(() => {
    setHistoryIndex((idx) => Math.max(0, idx - 1));
  }, []);

  const goForward = useCallback(() => {
    setHistoryIndex((idx) => Math.min(viewHistory.length - 1, idx + 1));
  }, [viewHistory.length]);

  return {
    activeView,
    canGoBack: historyIndex > 0,
    canGoForward: historyIndex < viewHistory.length - 1,
    navigateView,
    goBack,
    goForward,
  };
}
