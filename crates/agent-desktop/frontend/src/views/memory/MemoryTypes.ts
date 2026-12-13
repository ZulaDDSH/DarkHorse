import type { MemoryEntry, MemoryScope, MemorySearchHit } from "../../lib/types";

export interface MemoryViewProps {
  workspacePath?: string | null;
  projectId?: string | null;
  onListMemory: (scope: MemoryScope) => Promise<MemoryEntry[]>;
  onSearchMemory: (scope: MemoryScope, query: string) => Promise<MemorySearchHit[]>;
  onSaveMemory: (entry: {
    id?: string;
    scope: MemoryScope;
    title: string;
    content: string;
    tags: string[];
    pinned: boolean;
  }) => Promise<MemoryEntry | null>;
  onDeleteMemory: (scope: MemoryScope, id: string) => Promise<void>;
  onPinMemory: (scope: MemoryScope, id: string, pinned: boolean) => Promise<void>;
  onNotify: (message: string, isError?: boolean) => void;
}

export interface DisplayedEntry {
  entry: MemoryEntry;
  snippet: string | null;
  score: number | null;
}
