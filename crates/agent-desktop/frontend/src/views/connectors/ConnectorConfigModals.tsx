import { X } from "lucide-react";
import type { ProviderKind } from "../../lib/types";
import { providerName } from "./ConnectorsShared";

export interface ConnectorConfigState {
  configTarget: ProviderKind | null;
  configTab: "api_key" | "cli";
  apiKeyInput: string;
  baseUrlInput: string;
  cliBinaryInput: string;
  submitting: boolean;
  onConfigTabChange: (tab: "api_key" | "cli") => void;
  onApiKeyInputChange: (value: string) => void;
  onBaseUrlInputChange: (value: string) => void;
  onCliBinaryInputChange: (value: string) => void;
  onCloseConfig: () => void;
  onSaveConfig: () => void;
}

export function ConnectorConfigModal(state: ConnectorConfigState) {
  if (!state.configTarget) return null;
  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4"
      onClick={state.onCloseConfig}
    >
      <div
        className="w-full max-w-md overflow-hidden rounded-xl border border-[#2D313A] bg-[#202329]"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="flex items-center justify-between border-b border-[#2D313A] px-4 py-3">
          <strong className="text-[14px] text-[#ECEEF2]">
            Configure {providerName(state.configTarget)}
          </strong>
          <button
            type="button"
            onClick={state.onCloseConfig}
            className="rounded p-1 text-[#9AA2B1] hover:bg-[#262A32] hover:text-[#ECEEF2]"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="p-4">
          <div className="mb-4 flex gap-1 rounded-lg border border-[#2D313A] bg-[#141518] p-1 text-[13px]">
            <button
              type="button"
              onClick={() => state.onConfigTabChange("api_key")}
              className={`flex-1 rounded-md py-1.5 font-medium transition ${
                state.configTab === "api_key"
                  ? "bg-[#262A32] text-[#ECEEF2]"
                  : "text-[#9AA2B1] hover:text-[#ECEEF2]"
              }`}
            >
              API Key
            </button>
            <button
              type="button"
              onClick={() => state.onConfigTabChange("cli")}
              className={`flex-1 rounded-md py-1.5 font-medium transition ${
                state.configTab === "cli"
                  ? "bg-[#262A32] text-[#ECEEF2]"
                  : "text-[#9AA2B1] hover:text-[#ECEEF2]"
              }`}
            >
              CLI Tool
            </button>
          </div>

          {state.configTab === "api_key" ? (
            <div className="space-y-3 text-[13px]">
              <div>
                <label className="mb-1 block text-[#9AA2B1]">API Key</label>
                <input
                  type="password"
                  value={state.apiKeyInput}
                  onChange={(e) => state.onApiKeyInputChange(e.target.value)}
                  placeholder="sk-..."
                  className="w-full rounded-lg border border-[#2D313A] bg-[#141518] px-3 py-2 font-mono text-[#ECEEF2] outline-none focus:border-[#687080]"
                />
              </div>
              <div>
                <label className="mb-1 block text-[#9AA2B1]">
                  Base URL <span className="text-[#687080]">(optional)</span>
                </label>
                <input
                  type="text"
                  value={state.baseUrlInput}
                  onChange={(e) => state.onBaseUrlInputChange(e.target.value)}
                  placeholder="https://api.openai.com/v1"
                  className="w-full rounded-lg border border-[#2D313A] bg-[#141518] px-3 py-2 font-mono text-[#ECEEF2] outline-none focus:border-[#687080]"
                />
              </div>
            </div>
          ) : (
            <div className="space-y-3 text-[13px]">
              <div>
                <label className="mb-1 block text-[#9AA2B1]">CLI Binary</label>
                <input
                  type="text"
                  value={state.cliBinaryInput}
                  onChange={(e) => state.onCliBinaryInputChange(e.target.value)}
                  placeholder="claude / codex / gh"
                  className="w-full rounded-lg border border-[#2D313A] bg-[#141518] px-3 py-2 font-mono text-[#ECEEF2] outline-none focus:border-[#687080]"
                />
              </div>
              <p className="text-[12px] text-[#687080]">Uses your local CLI authentication session.</p>
            </div>
          )}
        </div>

        <div className="flex justify-end gap-2 border-t border-[#2D313A] bg-[#191B1F] px-4 py-3">
          <button
            type="button"
            onClick={state.onCloseConfig}
            className="rounded-lg border border-[#2D313A] px-3 py-1.5 text-[13px] text-[#9AA2B1] hover:bg-[#262A32] hover:text-[#ECEEF2]"
          >
            Cancel
          </button>
          <button
            type="button"
            disabled={state.submitting}
            onClick={state.onSaveConfig}
            className="rounded-lg bg-[#ECEEF2] px-3.5 py-1.5 text-[13px] font-semibold text-[#141518] hover:bg-white disabled:opacity-50"
          >
            Save Connector
          </button>
        </div>
      </div>
    </div>
  );
}

export interface OAuthModalState {
  oauthTarget: ProviderKind | null;
  clientIdInput: string;
  authUrlInput: string;
  tokenUrlInput: string;
  scopesInput: string;
  submitting: boolean;
  onClientIdChange: (value: string) => void;
  onAuthUrlChange: (value: string) => void;
  onTokenUrlChange: (value: string) => void;
  onScopesChange: (value: string) => void;
  onCloseOAuth: () => void;
  onSubmitOAuth: () => void;
}

export function OAuthModal(state: OAuthModalState) {
  if (!state.oauthTarget) return null;
  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4"
      onClick={state.onCloseOAuth}
    >
      <div
        className="w-full max-w-md overflow-hidden rounded-xl border border-[#2D313A] bg-[#202329]"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="flex items-center justify-between border-b border-[#2D313A] px-4 py-3">
          <strong className="text-[14px] text-[#ECEEF2]">
            OAuth 2.0 Sign-In — {providerName(state.oauthTarget)}
          </strong>
          <button
            type="button"
            onClick={state.onCloseOAuth}
            className="rounded p-1 text-[#9AA2B1] hover:bg-[#262A32] hover:text-[#ECEEF2]"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="space-y-3 p-4 text-[13px]">
          <p className="text-[#9AA2B1]">
            Leave fields blank to use provider defaults, or enter custom OAuth 2.0 endpoints.
          </p>
          <div>
            <label className="mb-1 block text-[#9AA2B1]">Client ID (optional)</label>
            <input
              type="text"
              value={state.clientIdInput}
              onChange={(e) => state.onClientIdChange(e.target.value)}
              placeholder="client_id"
              className="w-full rounded-lg border border-[#2D313A] bg-[#141518] px-3 py-2 font-mono text-[#ECEEF2] outline-none focus:border-[#687080]"
            />
          </div>
          <div>
            <label className="mb-1 block text-[#9AA2B1]">Authorize URL (optional)</label>
            <input
              type="text"
              value={state.authUrlInput}
              onChange={(e) => state.onAuthUrlChange(e.target.value)}
              placeholder="https://.../oauth/authorize"
              className="w-full rounded-lg border border-[#2D313A] bg-[#141518] px-3 py-2 font-mono text-[#ECEEF2] outline-none focus:border-[#687080]"
            />
          </div>
          <div>
            <label className="mb-1 block text-[#9AA2B1]">Token URL (optional)</label>
            <input
              type="text"
              value={state.tokenUrlInput}
              onChange={(e) => state.onTokenUrlChange(e.target.value)}
              placeholder="https://.../oauth/token"
              className="w-full rounded-lg border border-[#2D313A] bg-[#141518] px-3 py-2 font-mono text-[#ECEEF2] outline-none focus:border-[#687080]"
            />
          </div>
          <div>
            <label className="mb-1 block text-[#9AA2B1]">Scopes</label>
            <input
              type="text"
              value={state.scopesInput}
              onChange={(e) => state.onScopesChange(e.target.value)}
              placeholder="openid profile"
              className="w-full rounded-lg border border-[#2D313A] bg-[#141518] px-3 py-2 font-mono text-[#ECEEF2] outline-none focus:border-[#687080]"
            />
          </div>
        </div>

        <div className="flex justify-end gap-2 border-t border-[#2D313A] bg-[#191B1F] px-4 py-3">
          <button
            type="button"
            onClick={state.onCloseOAuth}
            className="rounded-lg border border-[#2D313A] px-3 py-1.5 text-[13px] text-[#9AA2B1] hover:bg-[#262A32] hover:text-[#ECEEF2]"
          >
            Cancel
          </button>
          <button
            type="button"
            disabled={state.submitting}
            onClick={state.onSubmitOAuth}
            className="inline-flex items-center gap-1.5 rounded-lg bg-[#ECEEF2] px-3.5 py-1.5 text-[13px] font-semibold text-[#141518] hover:bg-white disabled:opacity-50"
          >
            Launch Sign-In
          </button>
        </div>
      </div>
    </div>
  );
}
