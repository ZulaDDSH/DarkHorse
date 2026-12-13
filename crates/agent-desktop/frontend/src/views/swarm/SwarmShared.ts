import type { TaskStatus } from "../../lib/types";

export type SwarmSubTab = "overview" | "board" | "members" | "graph";

export function rolePillClass(role: string): string {
  const r = role.toLowerCase();
  if (r.includes("explor") || r.includes("scout")) {
    return "border-sky-500/35 bg-sky-500/15 text-sky-300";
  }
  if (r.includes("impl") || r.includes("coder") || r.includes("dev")) {
    return "border-[#4B5565] bg-[#262A32] text-[#ECEEF2]";
  }
  if (r.includes("verif") || r.includes("test")) {
    return "border-emerald-500/35 bg-emerald-500/15 text-emerald-300";
  }
  if (r.includes("coord") || r.includes("master")) {
    return "border-violet-500/35 bg-violet-500/15 text-violet-300";
  }
  return "border-amber-500/35 bg-amber-500/15 text-amber-300";
}

export function statusDotClass(status: TaskStatus): string {
  switch (status) {
    case "done":
      return "bg-emerald-400";
    case "waiting":
      return "bg-amber-400";
    case "failed":
      return "bg-rose-400";
    default:
      return "bg-[#9AA2B1]";
  }
}
