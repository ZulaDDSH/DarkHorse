import { useCallback, useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { isTauriRuntime } from "../lib/tauri";

export function useWindowControls() {
  const inTauri = isTauriRuntime();
  const [isMaximized, setIsMaximized] = useState(false);

  useEffect(() => {
    if (!inTauri) return;
    const win = getCurrentWindow();
    void win.isMaximized().then(setIsMaximized).catch(() => {});
  }, [inTauri]);

  const handleMinimize = useCallback(() => {
    if (inTauri) void getCurrentWindow().minimize();
  }, [inTauri]);

  const handleToggleMaximize = useCallback(async () => {
    if (!inTauri) return;
    const win = getCurrentWindow();
    await win.toggleMaximize();
    setIsMaximized(await win.isMaximized());
  }, [inTauri]);

  const handleCloseWindow = useCallback(() => {
    if (inTauri) void getCurrentWindow().close();
  }, [inTauri]);

  return { inTauri, isMaximized, handleMinimize, handleToggleMaximize, handleCloseWindow };
}
