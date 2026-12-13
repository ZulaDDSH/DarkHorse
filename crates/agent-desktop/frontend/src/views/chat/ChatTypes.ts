import type { ComposerMode } from "../../components/ComposerCard";
import type { SessionView, ThreadView } from "../../lib/types";

export interface ChatViewProps {
  thread: ThreadView | null;
  threads?: ThreadView[];
  selectedThreadId?: string | null;
  activeSession: SessionView | null;
  defaultWorkspace?: string | null;
  workspaceLabel?: string | null;
  defaultModel: string;
  availableModels: string[];
  allowMidTurnModelSwitch: boolean;
  virtualizeThreshold: number;
  showJumpPills: boolean;
  draftText: string;
  onDraftChange: (threadKey: string, text: string) => void;
  onSelectThread: (threadId: string) => void;
  onCreateThread: () => void;
  onOpenProjectPicker?: () => void;
  onModelChange?: (model: string) => void;
  onSendPrompt: (threadId: string, prompt: string) => Promise<void>;
  onSendMessage?: (prompt: string, mode: ComposerMode) => Promise<void>;
  onCancelTurn: (threadId: string, turnId: string) => Promise<void>;
  onForkThread: (threadId: string, frameId: string) => Promise<void>;
  onRewindThread: (threadId: string, frameId: number) => Promise<void>;
  onSetThreadModel: (threadId: string, model: string) => Promise<void>;
  onPlanDag: (prompt: string) => Promise<void>;
  onRunControl: () => Promise<void>;
}

export const STARTER_PROMPTS = [
  "Audit this repository and summarize the architecture",
  "Find and fix failing tests in this workspace",
  "Plan a safe refactor for the main entry module",
  "Review recent git changes for bugs and edge cases",
];
