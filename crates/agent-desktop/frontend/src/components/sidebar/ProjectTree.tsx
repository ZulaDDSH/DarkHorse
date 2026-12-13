import {
  ChevronDown,
  ChevronRight,
  CornerDownRight,
  Folder,
  FolderOpen,
  FolderPlus,
  Plus,
} from "lucide-react";
import { useState } from "react";
import { folderBasename } from "../NewThreadModal";
import type { StudioSnapshot } from "../../lib/types";
import { deriveThreadTitle, flattenThreadTree, formatRelativeTime } from "./SidebarShared";

interface ProjectTreeProps {
  snapshot: StudioSnapshot;
  projects: StudioSnapshot["hierarchy"]["projects"];
  selectedProjectId: string | null;
  selectedThreadId: string | null;
  showForkTree: boolean;
  onSelectProject: (projectId: string) => void;
  onSelectSession: (projectId: string, sessionId: string) => void;
  onSelectThread: (threadId: string) => void;
  onOpenNewProject: () => void;
  onNewThreadInProject: (projectId: string) => void;
  onNavigateToChat: () => void;
}

export function ProjectTree(props: ProjectTreeProps) {
  const [expandedProjects, setExpandedProjects] = useState<Record<string, boolean>>({});
  const isProjectOpen = (id: string) => expandedProjects[id] ?? true;
  const threadById = new Map(props.snapshot.threads.map((t) => [t.summary.thread_id, t]));

  return (
    <>
      <div className="mb-1 flex items-center justify-between px-2">
        <span className="text-[12px] font-medium text-[#687080]">Projects</span>
        <button
          type="button"
          onClick={props.onOpenNewProject}
          title="Open / Create Project"
          className="rounded p-1 text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
        >
          <FolderPlus className="h-3.5 w-3.5" />
        </button>
      </div>

      {props.projects.length === 0 ? (
        <button
          type="button"
          onClick={props.onOpenNewProject}
          className="mb-4 flex w-full items-center gap-2 rounded-lg border border-dashed border-[#2D313A] px-2.5 py-2 text-[13px] text-[#9AA2B1] transition hover:bg-[#202329] hover:text-[#ECEEF2]"
        >
          <FolderPlus className="h-3.5 w-3.5 text-[#687080]" />
          <span>Open a project folder</span>
        </button>
      ) : (
        <div className="mb-4 space-y-0.5">
          {props.projects.map((pv) => {
            const open = isProjectOpen(pv.project.id);
            const displayName = folderBasename(pv.project.workspace_root || pv.project.name);
            const projThreads = pv.sessions.flatMap((sv) =>
              sv.threads.map((th) => ({ thread: th, sessionId: sv.session.id })),
            );
            const projSelected = props.selectedProjectId === pv.project.id;

            return (
              <div key={pv.project.id}>
                <div
                  className={`group flex w-full items-center justify-between gap-1 rounded-lg px-2 py-1.5 text-[13px] transition ${
                    projSelected
                      ? "text-[#ECEEF2] hover:bg-[#202329]"
                      : "text-[#9AA2B1] hover:bg-[#202329] hover:text-[#ECEEF2]"
                  }`}
                >
                  <button
                    type="button"
                    onClick={() => {
                      setExpandedProjects((prev) => ({
                        ...prev,
                        [pv.project.id]: !open,
                      }));
                      props.onSelectProject(pv.project.id);
                      if (pv.sessions[0]) {
                        props.onSelectSession(pv.project.id, pv.sessions[0].session.id);
                      }
                    }}
                    className="flex min-w-0 flex-1 items-center gap-2 text-left"
                  >
                    {open ? (
                      <ChevronDown className="h-3.5 w-3.5 shrink-0 text-[#687080]" />
                    ) : (
                      <ChevronRight className="h-3.5 w-3.5 shrink-0 text-[#687080]" />
                    )}
                    {open ? (
                      <FolderOpen className="h-3.5 w-3.5 shrink-0 text-[#9AA2B1]" />
                    ) : (
                      <Folder className="h-3.5 w-3.5 shrink-0 text-[#9AA2B1]" />
                    )}
                    <span className="truncate font-medium">{displayName}</span>
                  </button>
                  <button
                    type="button"
                    onClick={() => props.onNewThreadInProject(pv.project.id)}
                    title={`New thread in ${displayName}`}
                    className="rounded p-1 text-[#9AA2B1] opacity-0 transition hover:bg-[#262A32] hover:text-[#ECEEF2] group-hover:opacity-100"
                  >
                    <Plus className="h-3.5 w-3.5" />
                  </button>
                </div>

                {open && projThreads.length > 0 && (
                  <div className="mt-0.5 space-y-0.5 pl-4">
                    {flattenThreadTree(
                      projThreads,
                      (x) => x.thread.id,
                      (x) => x.thread.parent_thread_id,
                      props.showForkTree,
                    ).map(({ item: { thread, sessionId }, depth }) => {
                      const active = props.selectedThreadId === thread.id;
                      const fullView = threadById.get(thread.id);
                      const label = fullView
                        ? deriveThreadTitle(fullView)
                        : thread.title || "Untitled";
                      return (
                        <button
                          key={thread.id}
                          type="button"
                          style={{ paddingLeft: `${10 + depth * 14}px` }}
                          onClick={() => {
                            props.onSelectSession(pv.project.id, sessionId);
                            props.onSelectThread(thread.id);
                            props.onNavigateToChat();
                          }}
                          className={`flex w-full items-center justify-between gap-2 rounded-lg py-1.5 pr-2.5 text-left text-[13px] transition ${
                            active
                              ? "bg-[#262A32] font-medium text-[#ECEEF2]"
                              : "text-[#9AA2B1] hover:bg-[#202329] hover:text-[#ECEEF2]"
                          }`}
                        >
                          <span className="flex min-w-0 items-center gap-1.5">
                            {depth > 0 && (
                              <CornerDownRight className="h-3 w-3 shrink-0 text-indigo-400/75" />
                            )}
                            <span className="truncate">{label}</span>
                          </span>
                          <span className="shrink-0 font-mono text-[11px] text-[#687080]">
                            {formatRelativeTime(thread.updated_at)}
                          </span>
                        </button>
                      );
                    })}
                  </div>
                )}
              </div>
            );
          })}
        </div>
      )}
    </>
  );
}
