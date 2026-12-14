import { invoke } from "@tauri-apps/api/core";

export interface SparkyAskMessage {
  id: string;
  timestamp: string;
  role: "user" | "assistant" | "tool";
  source: "voice" | "text" | "tool";
  text: string;
  project?: string | null;
}

export interface SparkyLearningPrefs {
  learning_model: string;
  auto_learn_transcripts: boolean;
  auto_self_reflect: boolean;
  auto_scan_projects: boolean;
  sync_second_brain: boolean;
}

export interface SparkyLearningEntry {
  id: string;
  timestamp: string;
  source: string;
  summary: string;
  reflection: string;
  second_brain_id?: string | null;
  project?: string | null;
}

export interface SparkyReflectResult {
  added_count: number;
  entries: SparkyLearningEntry[];
  synced_second_brain: boolean;
}

export interface SparkyProjectTarget {
  name: string;
  path: string;
}

export interface SparkyProjectBrief {
  slug: string;
  name: string;
  path: string;
  stack: string[];
  branch: string;
  summary: string;
  scanned_at: string;
  second_brain_id?: string | null;
}

export const DEFAULT_SPARKY_LEARNING_PREFS: SparkyLearningPrefs = {
  learning_model: "",
  auto_learn_transcripts: true,
  auto_self_reflect: true,
  auto_scan_projects: true,
  sync_second_brain: true,
};

export async function sparkyHistoryLoad(limit = 200): Promise<SparkyAskMessage[]> {
  return invoke<SparkyAskMessage[]>("sparky_history_load", { limit });
}

export async function sparkyHistoryAppend(message: SparkyAskMessage): Promise<SparkyAskMessage> {
  return invoke<SparkyAskMessage>("sparky_history_append", { message });
}

export async function sparkyHistoryClear(): Promise<void> {
  return invoke<void>("sparky_history_clear");
}

export async function sparkyLearningGetPrefs(): Promise<SparkyLearningPrefs> {
  return invoke<SparkyLearningPrefs>("sparky_learning_get_prefs");
}

export async function sparkyLearningSetPrefs(
  prefs: SparkyLearningPrefs,
): Promise<SparkyLearningPrefs> {
  return invoke<SparkyLearningPrefs>("sparky_learning_set_prefs", { prefs });
}

export async function sparkyLearningList(): Promise<SparkyLearningEntry[]> {
  return invoke<SparkyLearningEntry[]>("sparky_learning_list");
}

export async function sparkyLearningDelete(entryId: string): Promise<boolean> {
  return invoke<boolean>("sparky_learning_delete", { entry_id: entryId });
}

export async function sparkyLearningReflectNow(): Promise<SparkyReflectResult> {
  return invoke<SparkyReflectResult>("sparky_learning_reflect_now");
}

export async function sparkyProjectsScan(
  projects: SparkyProjectTarget[],
): Promise<SparkyProjectBrief[]> {
  return invoke<SparkyProjectBrief[]>("sparky_projects_scan", { projects });
}

export async function sparkyProjectsListBriefs(): Promise<SparkyProjectBrief[]> {
  return invoke<SparkyProjectBrief[]>("sparky_projects_list_briefs");
}
