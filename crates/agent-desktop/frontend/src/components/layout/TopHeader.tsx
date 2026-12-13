import { Copy, FileDiff, Folder, Minus, PanelLeftOpen, PanelRightOpen, Square, X } from "lucide-react";
import { folderBasename } from "../NewThreadModal";
import type { InspectorTab } from "../InspectorDrawer";

interface TopHeaderProps {
  headerTitle: string;
  sidebarCollapsed: boolean;
  onExpandSidebar: () => void;
  onOpenProjectPicker: () => void;
  activeWorkspacePath: string | null;
  inspectorOpen: boolean;
  inspectorTab: InspectorTab;
  onToggleInspectorTab: (tab: InspectorTab) => void;
  liveDiffCount: number;
  inspectorActivityCount: number;
  inTauri: boolean;
  isMaximized: boolean;
  onMinimize: () => void;
  onToggleMaximize: () => void;
  onCloseWindow: () => void;
}

export function TopHeader({
  headerTitle,
  sidebarCollapsed,
  onExpandSidebar,
  onOpenProjectPicker,
  activeWorkspacePath,
  inspectorOpen,
  inspectorTab,
  onToggleInspectorTab,
  liveDiffCount,
  inspectorActivityCount,
  inTauri,
  isMaximized,
  onMinimize,
  onToggleMaximize,
  onCloseWindow,
}: TopHeaderProps) {
  return (
    <header
      data-tauri-drag-region
      className="flex h-[44px] shrink-0 items-center justify-between gap-3 border-b border-[#2D313A] bg-[#141518] px-3 select-none"
    >
      <div data-tauri-drag-region className="flex min-w-0 flex-1 items-center gap-2.5">
        {sidebarCollapsed && (
          <button
            type="button"
            onClick={onExpandSidebar}
            title="Expand sidebar"
            className="rounded-md p-1.5 text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
          >
            <PanelLeftOpen className="h-4 w-4" />
          </button>
        )}
        <span className="truncate text-[14px] font-medium text-[#ECEEF2]">{headerTitle}</span>
        <button
          type="button"
          onClick={onOpenProjectPicker}
          title={activeWorkspacePath || "Open or switch project"}
          className="inline-flex max-w-[220px] items-center gap-1.5 rounded-md border border-[#2D313A] bg-[#191B1F] px-2 py-0.5 text-[12px] text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
        >
          <Folder className="h-3 w-3 shrink-0" />
          <span className="truncate">
            {activeWorkspacePath ? folderBasename(activeWorkspacePath) : "No project"}
          </span>
        </button>
      </div>

      <div className="flex shrink-0 items-center gap-1.5">
        <button
          type="button"
          onClick={() => onToggleInspectorTab("diffs")}
          title="Toggle live right-side Diff Drawer"
          className={`inline-flex items-center gap-1.5 rounded-md border px-2.5 py-1 text-[13px] font-medium transition ${
            inspectorOpen && inspectorTab === "diffs"
              ? "border-emerald-500/35 bg-emerald-500/15 text-emerald-200"
              : "border-[#2D313A] bg-[#191B1F] text-[#9AA2B1] hover:bg-[#262A32] hover:text-[#ECEEF2]"
          }`}
        >
          <FileDiff className="h-3.5 w-3.5" />
          <span>Diff Drawer</span>
          {liveDiffCount > 0 && (
            <span className="rounded-full bg-emerald-500/20 px-1.5 py-0.5 font-mono text-[10px] text-emerald-300">
              {liveDiffCount}
            </span>
          )}
        </button>
        <button
          type="button"
          onClick={() => onToggleInspectorTab("session")}
          title="Toggle Session Inspector"
          className={`inline-flex items-center gap-1.5 rounded-md border px-2.5 py-1 text-[13px] font-medium transition ${
            inspectorOpen && inspectorTab === "session"
              ? "border-[#4B5565] bg-[#262A32] text-[#ECEEF2]"
              : "border-[#2D313A] bg-[#191B1F] text-[#9AA2B1] hover:bg-[#262A32] hover:text-[#ECEEF2]"
          }`}
        >
          <PanelRightOpen className="h-3.5 w-3.5" />
          <span>Inspector</span>
          {inspectorActivityCount > 0 && (
            <span className="rounded-full bg-[#2D313A] px-1.5 py-0.2 font-mono text-[11px] text-[#ECEEF2]">
              {inspectorActivityCount}
            </span>
          )}
        </button>

        {inTauri && (
          <div className="ml-2 flex items-center gap-0.5 border-l border-[#2D313A] pl-2">
            <button
              type="button"
              onClick={onMinimize}
              aria-label="Minimize"
              className="flex h-7 w-7 items-center justify-center rounded-md text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
            >
              <Minus className="h-3.5 w-3.5" />
            </button>
            <button
              type="button"
              onClick={onToggleMaximize}
              aria-label={isMaximized ? "Restore" : "Maximize"}
              className="flex h-7 w-7 items-center justify-center rounded-md text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
            >
              {isMaximized ? <Copy className="h-3 w-3" /> : <Square className="h-3 w-3" />}
            </button>
            <button
              type="button"
              onClick={onCloseWindow}
              aria-label="Close"
              className="flex h-7 w-7 items-center justify-center rounded-md text-[#9AA2B1] transition hover:bg-rose-500/20 hover:text-rose-200"
            >
              <X className="h-3.5 w-3.5" />
            </button>
          </div>
        )}
      </div>
    </header>
  );
}
