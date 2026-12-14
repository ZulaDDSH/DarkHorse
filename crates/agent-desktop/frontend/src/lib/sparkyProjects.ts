export interface SparkyProjectLocation {
  id: string;
  name: string;
  path: string;
}

const STORAGE_KEY = "darkhorse.sparky.projects.v1";

export function loadSparkyProjects(): SparkyProjectLocation[] {
  if (typeof window === "undefined" || !window.localStorage) return [];
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed.filter(
      (item): item is SparkyProjectLocation =>
        Boolean(item) &&
        typeof item.id === "string" &&
        typeof item.name === "string" &&
        typeof item.path === "string" &&
        item.path.trim().length > 0,
    );
  } catch {
    return [];
  }
}

export function saveSparkyProjects(projects: SparkyProjectLocation[]): void {
  if (typeof window === "undefined" || !window.localStorage) return;
  try {
    window.localStorage.setItem(STORAGE_KEY, JSON.stringify(projects.slice(0, 50)));
  } catch {
    void 0;
  }
}

export function deriveProjectNameFromPath(folderPath: string): string {
  const normalized = folderPath.replace(/[\\/]+$/, "");
  const parts = normalized.split(/[\\/]/).filter(Boolean);
  return parts[parts.length - 1] || folderPath;
}

export function formatProjectsForSparkyContext(projects: SparkyProjectLocation[]): string {
  if (projects.length === 0) return "";
  const lines = projects.map((p) => `- ${p.name}: ${p.path}`);
  return `Configured Project Locations:\n${lines.join("\n")}`;
}
