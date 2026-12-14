import { useEffect, useLayoutEffect, useRef, useState } from "react";
import {
  Archive,
  ArchiveRestore,
  ChevronRight,
  Clock,
  Copy,
  Download,
  Folder,
  GitFork,
  MessageSquare,
  MessageSquareDot,
  Pencil,
  Pin,
  PinOff,
  Plus,
  Terminal,
  Trash2,
} from "lucide-react";
import type { EntityMeta, EntityMetaKind } from "../lib/entityMeta";
import type { ThreadView } from "../lib/types";

export interface SidebarContextMenuState {
  kind: EntityMetaKind;
  id: string;
  x: number;
  y: number;
  title: string;
  projectId?: string | null;
  projectName?: string | null;
  workspacePath?: string | null;
  updatedAt?: string | null;
  isRunning?: boolean;
  thread?: ThreadView | null;
}

interface SidebarContextMenuProps {
  menu: SidebarContextMenuState;
  meta?: EntityMeta;
  projectMeta?: EntityMeta;
  onClose: () => void;
  onRename: () => void;
  onTogglePin: () => void;
  onTogglePinProject?: () => void;
  onToggleUnread?: () => void;
  onCopyText: (label: string, text: string) => void;
  onFork?: () => void;
  onExportMarkdown?: () => void;
  onCopyPath: () => void;
  onArchiveOrRestore: () => void;
  onDelete: () => void;
  onNewThreadInProject?: () => void;
  onNewConversationInProject?: () => void;
}

export function buildThreadMarkdown(title: string, thread?: ThreadView | null): string {
  const lines: string[] = [`# ${title}`, ""];
  if (thread?.summary.workspace_dir) {
    lines.push(`- **Workspace:** \`${thread.summary.workspace_dir}\``);
  }
  if (thread?.summary.thread_id) {
    lines.push(`- **Thread ID:** \`${thread.summary.thread_id}\``);
  }
  if (thread?.summary.updated_at) {
    lines.push(`- **Updated:** ${thread.summary.updated_at}`);
  }
  lines.push("");
  const items = thread?.items ?? [];
  for (const item of items) {
    if (item.kind === "user_message") {
      lines.push("## User", "", item.text.trim(), "");
    } else if (item.kind === "assistant_text") {
      lines.push("## Assistant", "", item.text.trim(), "");
    } else if (item.kind === "tool_call") {
      lines.push(`### Tool: \`${item.tool_name}\``, "");
      if (item.output?.stdout?.trim()) {
        lines.push("```", item.output.stdout.trim(), "```", "");
      }
    }
  }
  return lines.join("\n").trimEnd() + "\n";
}

function formatUpdatedClock(iso?: string | null): string | null {
  if (!iso) return null;
  const dt = new Date(iso);
  if (Number.isNaN(dt.getTime())) return null;
  return dt.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
}

export function SidebarContextMenu({
  menu,
  meta,
  projectMeta,
  onClose,
  onRename,
  onTogglePin,
  onTogglePinProject,
  onToggleUnread,
  onCopyText,
  onFork,
  onExportMarkdown,
  onCopyPath,
  onArchiveOrRestore,
  onDelete,
  onNewThreadInProject,
  onNewConversationInProject,
}: SidebarContextMenuProps) {
  const rootRef = useRef<HTMLDivElement | null>(null);
  const [pos, setPos] = useState({ left: menu.x, top: menu.y });
  const [copySubmenuOpen, setCopySubmenuOpen] = useState(false);

  useLayoutEffect(() => {
    const el = rootRef.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    const pad = 10;
    const maxLeft = Math.max(pad, window.innerWidth - rect.width - pad);
    const maxTop = Math.max(pad, window.innerHeight - rect.height - pad);
    setPos({
      left: Math.min(menu.x, maxLeft),
      top: Math.min(menu.y, maxTop),
    });
  }, [menu.x, menu.y]);

  useEffect(() => {
    const onPointerDown = (event: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(event.target as Node)) {
        onClose();
      }
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        onClose();
      }
    };
    const onScroll = () => onClose();
    document.addEventListener("mousedown", onPointerDown);
    document.addEventListener("keydown", onKeyDown);
    window.addEventListener("resize", onScroll);
    return () => {
      document.removeEventListener("mousedown", onPointerDown);
      document.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("resize", onScroll);
    };
  }, [onClose]);

  const isPinned = Boolean(meta?.pinned);
  const isProjectPinned = Boolean(projectMeta?.pinned);
  const isUnread = Boolean(meta?.unread);
  const isArchived = Boolean(meta?.archived);
  const updatedLabel = formatUpdatedClock(menu.updatedAt);

  const itemClass =
    "flex w-full items-center justify-between gap-2.5 rounded-lg px-2.5 py-1.5 text-left text-[12.5px] text-[#ECEEF2] transition hover:bg-[#262A32]";

  return (
    <div
      ref={rootRef}
      role="menu"
      aria-label={`${menu.kind === "project" ? "Project" : "Conversation"} actions`}
      style={{ left: `${pos.left}px`, top: `${pos.top}px` }}
      onContextMenu={(e) => e.preventDefault()}
      className="fixed z-50 w-[238px] select-none rounded-xl border border-[#2D313A] bg-[#181A1F] p-1.5 shadow-2xl shadow-black/70"
    >
      <div className="mb-1 rounded-lg border border-white/[0.06] bg-[#131519] px-2.5 py-2">
        <div className="truncate text-[12.5px] font-semibold text-[#ECEEF2]">{menu.title}</div>
        <div className="mt-1 space-y-0.5 text-[11px] text-[#8E96A5]">
          {menu.projectName && (
            <div className="flex items-center gap-1.5 truncate">
              <Folder className="h-3 w-3 shrink-0 text-[#687080]" />
              <span className="truncate">{menu.projectName}</span>
            </div>
          )}
          {updatedLabel && (
            <div className="flex items-center gap-1.5">
              <Clock className="h-3 w-3 shrink-0 text-[#687080]" />
              <span>Updated {updatedLabel}</span>
            </div>
          )}
          {menu.isRunning && (
            <div className="flex items-center gap-1.5 text-emerald-300">
              <Terminal className="h-3 w-3 shrink-0" />
              <span>1 task running</span>
            </div>
          )}
        </div>
      </div>

      <button
        type="button"
        role="menuitem"
        onClick={() => {
          onClose();
          onRename();
        }}
        className={itemClass}
      >
        <span className="flex items-center gap-2">
          <Pencil className="h-3.5 w-3.5 text-[#9AA2B1]" />
          <span>Rename</span>
        </span>
      </button>

      <button
        type="button"
        role="menuitem"
        onClick={() => {
          onTogglePin();
          onClose();
        }}
        className={itemClass}
      >
        <span className="flex items-center gap-2">
          {isPinned ? (
            <PinOff className="h-3.5 w-3.5 text-amber-300" />
          ) : (
            <Pin className="h-3.5 w-3.5 text-[#9AA2B1]" />
          )}
          <span>{isPinned ? "Unpin" : menu.kind === "project" ? "Pin Project" : "Pin"}</span>
        </span>
      </button>

      {menu.kind === "thread" && menu.projectId && onTogglePinProject && (
        <button
          type="button"
          role="menuitem"
          onClick={() => {
            onTogglePinProject();
            onClose();
          }}
          className={itemClass}
        >
          <span className="flex items-center gap-2">
            {isProjectPinned ? (
              <PinOff className="h-3.5 w-3.5 text-amber-300" />
            ) : (
              <Pin className="h-3.5 w-3.5 text-[#9AA2B1]" />
            )}
            <span>{isProjectPinned ? "Unpin Entire Project" : "Pin Entire Project"}</span>
          </span>
        </button>
      )}

      {menu.kind === "thread" && onToggleUnread && (
        <button
          type="button"
          role="menuitem"
          onClick={() => {
            onToggleUnread();
            onClose();
          }}
          className={itemClass}
        >
          <span className="flex items-center gap-2">
            <MessageSquareDot className="h-3.5 w-3.5 text-[#9AA2B1]" />
            <span>{isUnread ? "Mark Read" : "Mark Unread"}</span>
          </span>
        </button>
      )}

      {menu.kind === "project" && (onNewThreadInProject || onNewConversationInProject) && (
        <>
          <div className="my-1 border-t border-[#2D313A]" />
          {onNewThreadInProject && (
            <button
              type="button"
              role="menuitem"
              onClick={() => {
                onClose();
                onNewThreadInProject();
              }}
              className={itemClass}
            >
              <span className="flex items-center gap-2">
                <Plus className="h-3.5 w-3.5 text-[#9AA2B1]" />
                <span>New Thread</span>
              </span>
            </button>
          )}
          {onNewConversationInProject && (
            <button
              type="button"
              role="menuitem"
              onClick={() => {
                onClose();
                onNewConversationInProject();
              }}
              className={itemClass}
            >
              <span className="flex items-center gap-2">
                <MessageSquare className="h-3.5 w-3.5 text-[#9AA2B1]" />
                <span>New Conversation</span>
              </span>
            </button>
          )}
        </>
      )}

      {menu.kind === "thread" && (
        <>
          <div className="my-1 border-t border-[#2D313A]" />
          <div
            className="relative pr-1"
            onMouseEnter={() => setCopySubmenuOpen(true)}
            onMouseLeave={() => setCopySubmenuOpen(false)}
          >
            <button
              type="button"
              role="menuitem"
              aria-haspopup="menu"
              aria-expanded={copySubmenuOpen}
              onClick={() => setCopySubmenuOpen((v) => !v)}
              className={itemClass}
            >
              <span className="flex items-center gap-2">
                <Copy className="h-3.5 w-3.5 text-[#9AA2B1]" />
                <span>Copy</span>
              </span>
              <ChevronRight className="h-3.5 w-3.5 text-[#687080]" />
            </button>
            {copySubmenuOpen && (
              <div
                role="menu"
                className="absolute top-0 left-full w-[188px] rounded-xl border border-[#2D313A] bg-[#181A1F] p-1 shadow-2xl shadow-black/70"
              >
                <button
                  type="button"
                  role="menuitem"
                  onClick={() => {
                    onCopyText("Title", menu.title);
                    onClose();
                  }}
                  className={itemClass}
                >
                  <span>Copy Title</span>
                </button>
                <button
                  type="button"
                  role="menuitem"
                  onClick={() => {
                    onCopyText("Thread ID", menu.id);
                    onClose();
                  }}
                  className={itemClass}
                >
                  <span>Copy Thread ID</span>
                </button>
                <button
                  type="button"
                  role="menuitem"
                  onClick={() => {
                    onCopyText("Transcript", buildThreadMarkdown(menu.title, menu.thread));
                    onClose();
                  }}
                  className={itemClass}
                >
                  <span>Copy Transcript (MD)</span>
                </button>
              </div>
            )}
          </div>

          {onFork && (
            <button
              type="button"
              role="menuitem"
              onClick={() => {
                onClose();
                onFork();
              }}
              className={itemClass}
            >
              <span className="flex items-center gap-2">
                <GitFork className="h-3.5 w-3.5 text-[#9AA2B1]" />
                <span>Fork</span>
              </span>
            </button>
          )}

          {onExportMarkdown && (
            <button
              type="button"
              role="menuitem"
              onClick={() => {
                onExportMarkdown();
                onClose();
              }}
              className={itemClass}
            >
              <span className="flex items-center gap-2">
                <Download className="h-3.5 w-3.5 text-[#9AA2B1]" />
                <span>Export Markdown</span>
              </span>
            </button>
          )}

          <button
            type="button"
            role="menuitem"
            onClick={() => {
              onCopyPath();
              onClose();
            }}
            className={itemClass}
          >
            <span className="flex items-center gap-2">
              <Copy className="h-3.5 w-3.5 text-[#9AA2B1]" />
              <span>Copy conversation path</span>
            </span>
          </button>
        </>
      )}

      {menu.kind === "project" && menu.workspacePath && (
        <button
          type="button"
          role="menuitem"
          onClick={() => {
            onCopyPath();
            onClose();
          }}
          className={itemClass}
        >
          <span className="flex items-center gap-2">
            <Copy className="h-3.5 w-3.5 text-[#9AA2B1]" />
            <span>Copy project path</span>
          </span>
        </button>
      )}

      <div className="my-1 border-t border-[#2D313A]" />

      <button
        type="button"
        role="menuitem"
        onClick={() => {
          onArchiveOrRestore();
          onClose();
        }}
        className={itemClass}
      >
        <span className="flex items-center gap-2">
          {isArchived ? (
            <ArchiveRestore className="h-3.5 w-3.5 text-amber-300" />
          ) : (
            <Archive className="h-3.5 w-3.5 text-[#9AA2B1]" />
          )}
          <span>{isArchived ? "Restore" : "Archive"}</span>
        </span>
        {!isArchived && menu.kind === "thread" && (
          <span className="font-mono text-[10.5px] text-[#687080]">Ctrl+Alt+A</span>
        )}
      </button>

      <button
        type="button"
        role="menuitem"
        onClick={() => {
          onDelete();
          onClose();
        }}
        className="flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-left text-[12.5px] text-rose-300 transition hover:bg-rose-500/15 hover:text-rose-200"
      >
        <Trash2 className="h-3.5 w-3.5" />
        <span>Delete</span>
      </button>
    </div>
  );
}
