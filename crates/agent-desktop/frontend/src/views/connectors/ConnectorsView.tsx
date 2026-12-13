import { useState } from "react";
import type {
  AuthMode,
  ConnectorStatus,
  McpServerConfig,
  ProviderKind,
} from "../../lib/types";
import { defaultCliBinary, mergeConnectors } from "./ConnectorsShared";
import { ConnectorConfigModal, OAuthModal } from "./ConnectorConfigModals";
import { AddMcpModal } from "./AddMcpModal";
import { McpSection } from "./McpSection";
import { ProviderCards } from "./ProviderCards";

export interface ConnectorsViewProps {
  connectors: ConnectorStatus[];
  mcpServers: McpServerConfig[];
  onRefreshConnectors: () => Promise<void>;
  onRefreshMcp: () => Promise<void>;
  onConfigureConnector: (params: {
    provider: ProviderKind;
    auth_mode: AuthMode;
    api_key?: string;
    base_url?: string;
    cli_binary?: string;
  }) => Promise<void>;
  onLogoutConnector: (provider: ProviderKind) => Promise<void>;
  onStartOAuth: (params: {
    provider: ProviderKind;
    client_id?: string;
    auth_url?: string;
    token_url?: string;
    scopes: string[];
  }) => Promise<void>;
  onAddMcp: (config: McpServerConfig) => Promise<void>;
  onRemoveMcp: (name: string) => Promise<void>;
  onToggleMcp: (name: string, enabled: boolean) => Promise<void>;
}

export function ConnectorsView({
  connectors,
  mcpServers,
  onRefreshConnectors,
  onRefreshMcp,
  onConfigureConnector,
  onLogoutConnector,
  onStartOAuth,
  onAddMcp,
  onRemoveMcp,
  onToggleMcp,
}: ConnectorsViewProps) {
  const mergedConnectors = mergeConnectors(connectors);

  const [configTarget, setConfigTarget] = useState<ProviderKind | null>(null);
  const [configTab, setConfigTab] = useState<"api_key" | "cli">("api_key");
  const [apiKeyInput, setApiKeyInput] = useState("");
  const [baseUrlInput, setBaseUrlInput] = useState("");
  const [cliBinaryInput, setCliBinaryInput] = useState("");
  const [submitting, setSubmitting] = useState(false);

  const [oauthTarget, setOauthTarget] = useState<ProviderKind | null>(null);
  const [clientIdInput, setClientIdInput] = useState("");
  const [authUrlInput, setAuthUrlInput] = useState("");
  const [tokenUrlInput, setTokenUrlInput] = useState("");
  const [scopesInput, setScopesInput] = useState("openid profile");

  const [addMcpOpen, setAddMcpOpen] = useState(false);
  const [mcpTransport, setMcpTransport] = useState<"stdio" | "streamable_http">("stdio");
  const [mcpName, setMcpName] = useState("");
  const [mcpCommand, setMcpCommand] = useState("");
  const [mcpArgs, setMcpArgs] = useState("");
  const [mcpUrl, setMcpUrl] = useState("");
  const [mcpHeaders, setMcpHeaders] = useState("");

  const openConfigModal = (provider: ProviderKind) => {
    setConfigTarget(provider);
    setConfigTab(provider.kind === "custom" ? "cli" : "api_key");
    setApiKeyInput("");
    setBaseUrlInput(provider.kind === "open_ai_compatible" ? "http://localhost:11434/v1" : "");
    setCliBinaryInput(defaultCliBinary(provider));
  };

  const openOAuthModal = (provider: ProviderKind) => {
    setOauthTarget(provider);
    setClientIdInput("");
    setAuthUrlInput("");
    setTokenUrlInput("");
  };

  const handleSaveConfig = async () => {
    if (!configTarget) return;
    setSubmitting(true);
    try {
      if (configTab === "api_key") {
        await onConfigureConnector({
          provider: configTarget,
          auth_mode: "api_key",
          api_key: apiKeyInput.trim() || undefined,
          base_url: baseUrlInput.trim() || undefined,
        });
      } else {
        await onConfigureConnector({
          provider: configTarget,
          auth_mode: "cli",
          cli_binary: cliBinaryInput.trim() || undefined,
        });
      }
      setConfigTarget(null);
    } finally {
      setSubmitting(false);
    }
  };

  const handleOAuthSubmit = async () => {
    if (!oauthTarget) return;
    setSubmitting(true);
    try {
      const scopes = scopesInput
        .split(/[\s,]+/)
        .map((s) => s.trim())
        .filter(Boolean);
      await onStartOAuth({
        provider: oauthTarget,
        client_id: clientIdInput.trim() || undefined,
        auth_url: authUrlInput.trim() || undefined,
        token_url: tokenUrlInput.trim() || undefined,
        scopes,
      });
      setOauthTarget(null);
    } finally {
      setSubmitting(false);
    }
  };

  const handleAddMcpSubmit = async () => {
    const name = mcpName.trim();
    if (!name) return;
    setSubmitting(true);
    try {
      const config: McpServerConfig =
        mcpTransport === "stdio"
          ? {
              name,
              enabled: true,
              transport: {
                transport: "stdio",
                command: mcpCommand.trim(),
                args: mcpArgs
                  .split(/\s+/)
                  .map((a) => a.trim())
                  .filter(Boolean),
                env: {},
              },
            }
          : {
              name,
              enabled: true,
              transport: {
                transport: "streamable_http",
                url: mcpUrl.trim(),
                headers: Object.fromEntries(
                  mcpHeaders
                    .split("\n")
                    .map((line) => line.trim())
                    .filter((line) => line.includes(":"))
                    .map((line) => {
                      const idx = line.indexOf(":");
                      return [line.slice(0, idx).trim(), line.slice(idx + 1).trim()];
                    }),
                ),
              },
            };
      await onAddMcp(config);
      setAddMcpOpen(false);
      setMcpName("");
      setMcpCommand("");
      setMcpArgs("");
      setMcpUrl("");
      setMcpHeaders("");
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div className="h-full w-full overflow-y-auto px-6 py-6">
      <div className="w-full space-y-6">
        <ProviderCards
          connectors={mergedConnectors}
          onRefreshConnectors={onRefreshConnectors}
          onOpenOAuth={openOAuthModal}
          onOpenConfig={openConfigModal}
          onLogoutConnector={onLogoutConnector}
        />
        <McpSection
          mcpServers={mcpServers}
          onRefreshMcp={onRefreshMcp}
          onOpenAddMcp={() => setAddMcpOpen(true)}
          onToggleMcp={onToggleMcp}
          onRemoveMcp={onRemoveMcp}
        />
      </div>

      <ConnectorConfigModal
        configTarget={configTarget}
        configTab={configTab}
        apiKeyInput={apiKeyInput}
        baseUrlInput={baseUrlInput}
        cliBinaryInput={cliBinaryInput}
        submitting={submitting}
        onConfigTabChange={setConfigTab}
        onApiKeyInputChange={setApiKeyInput}
        onBaseUrlInputChange={setBaseUrlInput}
        onCliBinaryInputChange={setCliBinaryInput}
        onCloseConfig={() => setConfigTarget(null)}
        onSaveConfig={() => void handleSaveConfig()}
      />
      <OAuthModal
        oauthTarget={oauthTarget}
        clientIdInput={clientIdInput}
        authUrlInput={authUrlInput}
        tokenUrlInput={tokenUrlInput}
        scopesInput={scopesInput}
        submitting={submitting}
        onClientIdChange={setClientIdInput}
        onAuthUrlChange={setAuthUrlInput}
        onTokenUrlChange={setTokenUrlInput}
        onScopesChange={setScopesInput}
        onCloseOAuth={() => setOauthTarget(null)}
        onSubmitOAuth={() => void handleOAuthSubmit()}
      />
      <AddMcpModal
        open={addMcpOpen}
        mcpTransport={mcpTransport}
        mcpName={mcpName}
        mcpCommand={mcpCommand}
        mcpArgs={mcpArgs}
        mcpUrl={mcpUrl}
        mcpHeaders={mcpHeaders}
        submitting={submitting}
        onTransportChange={setMcpTransport}
        onNameChange={setMcpName}
        onCommandChange={setMcpCommand}
        onArgsChange={setMcpArgs}
        onUrlChange={setMcpUrl}
        onHeadersChange={setMcpHeaders}
        onClose={() => setAddMcpOpen(false)}
        onSubmit={() => void handleAddMcpSubmit()}
      />
    </div>
  );
}
