import { RotateCcw, WifiOff } from "lucide-react";
import type { StudioSnapshot } from "../../lib/types";

export function StatusBanners({ snapshot }: { snapshot: StudioSnapshot }) {
  return (
    <>
      {!snapshot.harness_connected && (
        <div className="flex items-center justify-between gap-3 border-b border-[#2D313A] bg-[#191B1F] px-4 py-1.5 text-[13px] text-amber-300">
          <div className="flex items-center gap-2">
            <WifiOff className="h-3.5 w-3.5 shrink-0" />
            <span>
              Harness offline (<span className="font-mono">{snapshot.harness_url}</span>)
            </span>
          </div>
          <span className="text-[12px] text-[#687080]">Start agent-harness to run tasks</span>
        </div>
      )}

      {snapshot.recovery_summary &&
        (snapshot.recovery_summary.rehydrated_approvals > 0 ||
          snapshot.recovery_summary.auto_resumed_turns > 0 ||
          snapshot.recovery_summary.interrupted_tools > 0) && (
          <div className="flex items-center justify-between gap-3 border-b border-amber-500/25 bg-amber-500/10 px-4 py-2 text-xs text-amber-200">
            <div className="flex items-center gap-2">
              <RotateCcw className="h-3.5 w-3.5 shrink-0 text-amber-300" />
              <span>
                <strong>Session Recovered After Restart:</strong>{" "}
                {snapshot.recovery_summary.summary ||
                  `${snapshot.recovery_summary.auto_resumed_turns} auto-resumed turn(s), ${snapshot.recovery_summary.rehydrated_approvals} pending approval(s) re-hydrated, ${snapshot.recovery_summary.interrupted_tools} interrupted tool(s) halted for verification.`}
              </span>
            </div>
          </div>
        )}
    </>
  );
}
