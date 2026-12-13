import { ExternalLink, KeyRound, LogOut, RefreshCw, Terminal } from "lucide-react";
import type { ConnectorStatus, ProviderKind } from "../../lib/types";
import { authModeLabel, providerKey, providerName } from "./ConnectorsShared";

interface ProviderCardsProps {
  connectors: ConnectorStatus[];
  onRefreshConnectors: () => Promise<void>;
  onOpenOAuth: (provider: ProviderKind) => void;
  onOpenConfig: (provider: ProviderKind) => void;
  onLogoutConnector: (provider: ProviderKind) => Promise<void>;
}

export function ProviderCards({
  connectors,
  onRefreshConnectors,
  onOpenOAuth,
  onOpenConfig,
  onLogoutConnector,
}: ProviderCardsProps) {
  return (
    <section>
      <div className="mb-3 flex items-center justify-between">
        <div className="flex items-center gap-2">
          <KeyRound className="h-4 w-4 text-[#9AA2B1]" />
          <h2 className="text-[14px] font-semibold text-[#ECEEF2]">Model &amp; Auth Connectors</h2>
        </div>
        <button
          type="button"
          onClick={() => void onRefreshConnectors()}
          className="inline-flex items-center gap-1.5 rounded-lg border border-[#2D313A] bg-[#202329] px-3 py-1.5 text-[13px] font-medium text-[#ECEEF2] transition hover:bg-[#262A32]"
        >
          <RefreshCw className="h-3.5 w-3.5" /> Refresh
        </button>
      </div>

      <div className="grid w-full grid-cols-1 gap-3 md:grid-cols-2 xl:grid-cols-4">
        {connectors.map((c) => (
          <div
            key={providerKey(c.provider)}
            className="studio-card flex flex-col justify-between gap-3 p-4"
          >
            <div>
              <div className="flex items-center justify-between gap-2">
                <strong className="text-[14px] font-semibold text-[#ECEEF2]">
                  {providerName(c.provider)}
                </strong>
                <span
                  className={`rounded-full border px-2.5 py-0.5 text-[11px] font-medium ${
                    c.connected
                      ? "border-emerald-500/35 bg-emerald-500/15 text-emerald-300"
                      : "border-[#2D313A] bg-[#191B1F] text-[#9AA2B1]"
                  }`}
                >
                  {c.connected ? "Connected" : "Not Connected"}
                </span>
              </div>
              <div className="mt-1.5 flex flex-wrap items-center gap-2 text-[12px] text-[#9AA2B1]">
                <span className="rounded bg-[#262A32] px-2 py-0.5 font-medium text-[#ECEEF2]">
                  {authModeLabel(c.auth_mode)}
                </span>
                {c.account_label && <span>{c.account_label}</span>}
                {c.model && <span className="font-mono text-[#ECEEF2]">{c.model}</span>}
              </div>
              {c.error && <div className="mt-2 text-[12px] text-amber-300/90">{c.error}</div>}
            </div>

            <div className="flex flex-wrap items-center gap-2 pt-1">
              <button
                type="button"
                onClick={() => onOpenOAuth(c.provider)}
                className="inline-flex items-center gap-1.5 rounded-lg bg-[#ECEEF2] px-3 py-1.5 text-[13px] font-semibold text-[#141518] transition hover:bg-white"
              >
                <ExternalLink className="h-3.5 w-3.5" />
                OAuth
              </button>
              <button
                type="button"
                onClick={() => onOpenConfig(c.provider)}
                className="inline-flex items-center gap-1.5 rounded-lg border border-[#2D313A] bg-[#191B1F] px-3 py-1.5 text-[13px] font-medium text-[#ECEEF2] transition hover:bg-[#262A32]"
              >
                <Terminal className="h-3.5 w-3.5" />
                API Key / CLI
              </button>
              {c.connected && (
                <button
                  type="button"
                  onClick={() => void onLogoutConnector(c.provider)}
                  className="inline-flex items-center gap-1 rounded-lg border border-rose-500/35 bg-rose-500/15 px-2.5 py-1.5 text-[13px] font-medium text-rose-300 transition hover:bg-rose-500/25"
                >
                  <LogOut className="h-3.5 w-3.5" />
                  Sign Out
                </button>
              )}
            </div>
          </div>
        ))}
      </div>
    </section>
  );
}
