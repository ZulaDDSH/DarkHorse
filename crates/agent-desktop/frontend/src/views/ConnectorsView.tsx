import { useEffect, useState } from "react";
import {
  Check,
  Copy,
  ExternalLink,
  KeyRound,
  LogOut,
  Plus,
  Power,
  RefreshCw,
  Server,
  Sparkles,
  Terminal,
  Trash2,
  X,
} from "lucide-react";
import { openExternalUrl } from "../lib/tauri";
import type {
  AuthMode,
  ConnectorStatus,
  McpServerConfig,
  ProviderKind,
} from "../lib/types";

interface ConnectorsViewProps {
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
    account_label?: string;
    account_id?: string;
  }) => Promise<void>;
  onLogoutConnector: (provider: ProviderKind, accountId?: string) => Promise<void>;
  onSwitchAccount: (provider: ProviderKind, accountId: string) => Promise<void>;
  onStartOAuth: (params: {
    provider: ProviderKind;
    client_id?: string;
    auth_url?: string;
    token_url?: string;
    scopes: string[];
  }) => Promise<{ authorize_url?: string; auth_url?: string } | void>;
  onUpdateCli?: (provider: ProviderKind) => Promise<void>;
  onAddMcp: (config: McpServerConfig) => Promise<void>;
  onRemoveMcp: (name: string) => Promise<void>;
  onToggleMcp: (name: string, enabled: boolean) => Promise<void>;
}

const DEFAULT_PROVIDERS: ConnectorStatus[] = [
  { provider: { kind: "anthropic" }, auth_mode: "o_auth", connected: false },
  { provider: { kind: "open_ai" }, auth_mode: "api_key", connected: false },
  { provider: { kind: "open_ai_compatible" }, auth_mode: "api_key", connected: false },
  { provider: { kind: "custom", name: "freebuff" }, auth_mode: "cli", connected: false },
  { provider: { kind: "custom", name: "opencode" }, auth_mode: "cli", connected: false },
  { provider: { kind: "custom", name: "github" }, auth_mode: "cli", connected: false },
];

function providerKey(p: ProviderKind): string {
  if (p.kind === "custom") {
    const name = p.name.trim().toLowerCase();
    return name === "github-mcp" ? "custom:github" : `custom:${name}`;
  }
  return p.kind;
}

function normalizedProvider(p: ProviderKind): ProviderKind {
  if (p.kind === "custom") {
    const name = p.name.trim().toLowerCase();
    return { kind: "custom", name: name === "github-mcp" ? "github" : name };
  }
  return p;
}

function isOpenAiCompatible(p: ProviderKind): boolean {
  return p.kind === "open_ai_compatible";
}

function providerName(provider: ProviderKind): string {
  switch (provider.kind) {
    case "anthropic":
      return "Anthropic";
    case "open_ai":
      return "OpenAI";
    case "open_ai_compatible":
      return "OpenAI-Compatible";
    case "custom": {
      const lowered = provider.name.trim().toLowerCase();
      if (lowered === "github" || lowered === "github-mcp") return "GitHub";
      if (lowered === "freebuff") return "Freebuff CLI";
      if (lowered === "opencode") return "OpenCode CLI";
      return provider.name || "Custom";
    }
  }
}

function defaultCliBinary(provider: ProviderKind): string {
  switch (provider.kind) {
    case "anthropic":
      return "claude";
    case "open_ai":
      return "codex";
    case "custom": {
      const lowered = provider.name.trim().toLowerCase();
      if (lowered === "freebuff") return "freebuff";
      if (lowered === "opencode") return "opencode";
      return "gh";
    }
    default:
      return "ollama";
  }
}

function authModeLabel(mode: AuthMode): string {
  switch (mode) {
    case "o_auth":
      return "OAuth 2.0";
    case "api_key":
      return "API Key";
    case "cli":
      return "CLI Tool";
  }
}

function hasKnownOAuthDefaults(provider: ProviderKind): boolean {
  if (provider.kind === "anthropic" || provider.kind === "open_ai") {
    return true;
  }
  if (provider.kind === "custom") {
    const name = provider.name.trim().toLowerCase();
    return (
      name === "github" ||
      name === "github-mcp" ||
      name === "freebuff" ||
      name === "opencode" ||
      name === "google" ||
      name === "gemini"
    );
  }
  return false;
}

function formatResetTime(iso?: string | null): string | null {
  if (!iso) return null;
  const parsed = new Date(iso);
  if (Number.isNaN(parsed.getTime())) return null;
  return parsed.toLocaleString(undefined, {
    weekday: "short",
    hour: "numeric",
    minute: "2-digit",
  });
}

export function ConnectorsView({
  connectors,
  mcpServers,
  onRefreshConnectors,
  onRefreshMcp,
  onConfigureConnector,
  onLogoutConnector,
  onSwitchAccount,
  onStartOAuth,
  onUpdateCli,
  onAddMcp,
  onRemoveMcp,
  onToggleMcp,
}: ConnectorsViewProps) {
  const mergedConnectors = (() => {
    const byKey = new Map<string, ConnectorStatus>();
    for (const def of DEFAULT_PROVIDERS) {
      byKey.set(providerKey(def.provider), def);
    }
    for (const live of connectors) {
      byKey.set(providerKey(live.provider), live);
    }
    return Array.from(byKey.values());
  })();

  const [configTarget, setConfigTarget] = useState<ProviderKind | null>(null);
  const [configTab, setConfigTab] = useState<"api_key" | "cli">("api_key");
  const [configError, setConfigError] = useState<string | null>(null);
  const [apiKeyInput, setApiKeyInput] = useState("");
  const [baseUrlInput, setBaseUrlInput] = useState("");
  const [cliBinaryInput, setCliBinaryInput] = useState("");
  const [accountLabelInput, setAccountLabelInput] = useState("");
  const [addingNewAccount, setAddingNewAccount] = useState(false);
  const [switchPendingKey, setSwitchPendingKey] = useState<string | null>(null);
  const [updatingCliKey, setUpdatingCliKey] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);
  const [pendingKey, setPendingKey] = useState<string | null>(null);
  const [mcpError, setMcpError] = useState<string | null>(null);
  const [mcpPendingName, setMcpPendingName] = useState<string | null>(null);

  const [oauthPendingKey, setOauthPendingKey] = useState<string | null>(null);
  const [oauthBaseline, setOauthBaseline] = useState<{
    connected: boolean;
    count: number;
    label: string | null;
  } | null>(null);
  const [oauthWaitingUrl, setOauthWaitingUrl] = useState<string | null>(null);
  const [oauthError, setOauthError] = useState<string | null>(null);
  const [oauthErrorKey, setOauthErrorKey] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);

  const [customOAuthTarget, setCustomOAuthTarget] = useState<ProviderKind | null>(null);
  const [customClientId, setCustomClientId] = useState("");
  const [customAuthUrl, setCustomAuthUrl] = useState("");
  const [customTokenUrl, setCustomTokenUrl] = useState("");
  const [customScopes, setCustomScopes] = useState("");
  const [customOAuthError, setCustomOAuthError] = useState<string | null>(null);

  const [addMcpOpen, setAddMcpOpen] = useState(false);
  const [mcpTransport, setMcpTransport] = useState<"stdio" | "streamable_http">("stdio");
  const [mcpName, setMcpName] = useState("");
  const [mcpCommand, setMcpCommand] = useState("");
  const [mcpArgs, setMcpArgs] = useState("");
  const [mcpUrl, setMcpUrl] = useState("");
  const [mcpHeaders, setMcpHeaders] = useState("");

  const openConfigModal = (provider: ProviderKind, opts?: { addingNewAccount?: boolean }) => {
    const normalized = normalizedProvider(provider);
    setAddingNewAccount(Boolean(opts?.addingNewAccount));
    setConfigTarget(normalized);
    setConfigError(null);
    setActionError(null);
    setConfigTab(normalized.kind === "custom" ? "cli" : "api_key");
    setAccountLabelInput("");
    setApiKeyInput("");
    const existing = connectors.find((c) => providerKey(c.provider) === providerKey(normalized));
    setBaseUrlInput(
      existing?.account_label && existing.account_label.startsWith("http")
        ? existing.account_label
        : normalized.kind === "open_ai_compatible"
          ? "http://localhost:11434/v1"
          : "",
    );
    setCliBinaryInput(defaultCliBinary(normalized));
  };

  const configValidationError = (): string | null => {
    if (!configTarget) return "No connector selected.";
    if (configTab === "api_key") {
      if (isOpenAiCompatible(configTarget)) {
        if (!baseUrlInput.trim() && !apiKeyInput.trim()) {
          return "Base URL is required for OpenAI-compatible endpoints. API key is optional for local servers.";
        }
      } else if (!apiKeyInput.trim()) {
        return "API key is required.";
      }
      if (baseUrlInput.trim()) {
        try {
          const parsed = new URL(baseUrlInput.trim());
          if (parsed.protocol !== "http:" && parsed.protocol !== "https:") {
            return "Base URL must start with http:// or https://.";
          }
        } catch {
          return "Base URL must be a valid http:// or https:// URL.";
        }
      }
    } else if (!cliBinaryInput.trim()) {
      return "CLI binary is required.";
    }
    return null;
  };

  const handleSaveConfig = async () => {
    if (!configTarget) return;
    const validation = configValidationError();
    if (validation) {
      setConfigError(validation);
      return;
    }
    setConfigError(null);
    setSubmitting(true);
    try {
      const freshAccountId = addingNewAccount
        ? `acct-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`
        : undefined;
      if (configTab === "api_key") {
        await onConfigureConnector({
          provider: configTarget,
          auth_mode: "api_key",
          api_key: apiKeyInput.trim() || undefined,
          base_url: baseUrlInput.trim() || undefined,
          account_label:
            accountLabelInput.trim() || (addingNewAccount ? `Account ${freshAccountId}` : undefined),
          account_id: freshAccountId,
        });
      } else {
        await onConfigureConnector({
          provider: configTarget,
          auth_mode: "cli",
          cli_binary: cliBinaryInput.trim() || undefined,
          account_label:
            accountLabelInput.trim() || (addingNewAccount ? `Account ${freshAccountId}` : undefined),
          account_id: freshAccountId,
        });
      }
      setConfigTarget(null);
      setAddingNewAccount(false);
      await onRefreshConnectors();
    } catch (err) {
      setConfigError(err instanceof Error ? err.message : String(err));
    } finally {
      setSubmitting(false);
    }
  };

  const handleLogout = async (provider: ProviderKind, accountId?: string) => {
    const normalized = normalizedProvider(provider);
    const key = accountId ? `${providerKey(normalized)}:${accountId}` : providerKey(normalized);
    setPendingKey(key);
    setActionError(null);
    try {
      await onLogoutConnector(normalized, accountId);
      await onRefreshConnectors();
    } catch (err) {
      setActionError(err instanceof Error ? err.message : String(err));
    } finally {
      setPendingKey(null);
    }
  };

  const handleSwitch = async (provider: ProviderKind, accountId: string) => {
    const normalized = normalizedProvider(provider);
    const key = `${providerKey(normalized)}:${accountId}`;
    setSwitchPendingKey(key);
    setActionError(null);
    try {
      await onSwitchAccount(normalized, accountId);
      await onRefreshConnectors();
    } catch (err) {
      setActionError(err instanceof Error ? err.message : String(err));
    } finally {
      setSwitchPendingKey(null);
    }
  };

  const handleUpdateCli = async (provider: ProviderKind) => {
    if (!onUpdateCli) return;
    const normalized = normalizedProvider(provider);
    const key = providerKey(normalized);
    setUpdatingCliKey(key);
    setActionError(null);
    try {
      await onUpdateCli(normalized);
      await onRefreshConnectors();
    } catch (err) {
      setActionError(err instanceof Error ? err.message : String(err));
    } finally {
      setUpdatingCliKey(null);
    }
  };

  const runRefresh = async (refresh: () => Promise<void>, setter: (msg: string | null) => void) => {
    setter(null);
    try {
      await refresh();
    } catch (err) {
      setter(err instanceof Error ? err.message : String(err));
    }
  };

  useEffect(() => {
    if (!oauthPendingKey) return;
    const match = mergedConnectors.find((c) => providerKey(c.provider) === oauthPendingKey);
    const currentCount = match?.accounts?.length ?? 0;
    const currentLabel = match?.account_label ?? null;
    const completed =
      match?.connected &&
      (!oauthBaseline?.connected ||
        currentCount > oauthBaseline.count ||
        currentLabel !== oauthBaseline.label);
    if (completed) {
      setOauthPendingKey(null);
      setOauthBaseline(null);
      setOauthWaitingUrl(null);
      return;
    }
    const timer = window.setInterval(() => {
      void onRefreshConnectors().catch(() => {});
    }, 2000);
    return () => window.clearInterval(timer);
  }, [mergedConnectors, oauthBaseline, oauthPendingKey, onRefreshConnectors]);

  const startOAuthRequest = async (params: {
    provider: ProviderKind;
    client_id?: string;
    auth_url?: string;
    token_url?: string;
    scopes: string[];
  }) => {
    const key = providerKey(params.provider);
    const existing = mergedConnectors.find((c) => providerKey(c.provider) === key);
    setOauthBaseline({
      connected: existing?.connected ?? false,
      count: existing?.accounts?.length ?? 0,
      label: existing?.account_label ?? null,
    });
    setOauthPendingKey(key);
    setOauthError(null);
    setOauthErrorKey(null);
    setOauthWaitingUrl(null);
    setCopied(false);
    try {
      const res = await onStartOAuth(params);
      const parsed = res as { authorize_url?: string; auth_url?: string; state?: string } | undefined;
      const authorizeUrl = parsed?.authorize_url ?? parsed?.auth_url ?? null;
      const cliLoginPending =
        parsed?.state === "claude-cli-login" ||
        parsed?.state === "gh-cli-login" ||
        parsed?.state === "freebuff-cli-login" ||
        parsed?.state === "opencode-cli-login";
      if (authorizeUrl && authorizeUrl.trim().length > 0) {
        setOauthWaitingUrl(authorizeUrl);
      } else if (cliLoginPending) {
        setOauthWaitingUrl(null);
      } else {
        setOauthWaitingUrl(null);
        setOauthPendingKey(null);
        await onRefreshConnectors();
      }
    } catch (err) {
      setOauthPendingKey(null);
      setOauthErrorKey(key);
      setOauthError(err instanceof Error ? err.message : String(err));
      throw err;
    }
  };

  const handleDirectOAuth = async (rawProvider: ProviderKind) => {
    const provider = normalizedProvider(rawProvider);
    if (!hasKnownOAuthDefaults(provider)) {
      setCustomOAuthTarget(provider);
      setCustomClientId("");
      setCustomAuthUrl("");
      setCustomTokenUrl("");
      setCustomScopes("");
      setCustomOAuthError(null);
      return;
    }
    try {
      await startOAuthRequest({ provider, scopes: [] });
    } catch {
      return;
    }
  };

  const handleCustomOAuthSubmit = async () => {
    if (!customOAuthTarget) return;
    const clientId = customClientId.trim();
    const authUrl = customAuthUrl.trim();
    const tokenUrl = customTokenUrl.trim();
    if (!clientId || !authUrl || !tokenUrl) {
      setCustomOAuthError("Client ID, Authorization URL, and Token URL are required.");
      return;
    }
    const scopes = customScopes
      .split(/[\s,]+/)
      .map((s) => s.trim())
      .filter(Boolean);
    setCustomOAuthError(null);
    const provider = customOAuthTarget;
    setCustomOAuthTarget(null);
    try {
      await startOAuthRequest({
        provider,
        client_id: clientId,
        auth_url: authUrl,
        token_url: tokenUrl,
        scopes,
      });
    } catch (err) {
      setCustomOAuthTarget(provider);
      setCustomOAuthError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleMcpAction = async (name: string, action: () => Promise<void>) => {
    setMcpPendingName(name);
    setMcpError(null);
    try {
      await action();
    } catch (err) {
      setMcpError(err instanceof Error ? err.message : String(err));
    } finally {
      setMcpPendingName(null);
    }
  };

  const handleAddMcpSubmit = async () => {
    const name = mcpName.trim();
    if (!name) {
      setMcpError("Server name is required.");
      return;
    }
    if (mcpTransport === "stdio" && !mcpCommand.trim()) {
      setMcpError("Command is required for stdio servers.");
      return;
    }
    if (mcpTransport === "streamable_http") {
      if (!mcpUrl.trim()) {
        setMcpError("Endpoint URL is required for streamable HTTP servers.");
        return;
      }
      try {
        new URL(mcpUrl.trim());
      } catch {
        setMcpError("Endpoint URL must be a valid URL.");
        return;
      }
    }
    setMcpError(null);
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
      await onRefreshMcp();
    } catch (err) {
      setMcpError(err instanceof Error ? err.message : String(err));
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div className="h-full w-full overflow-y-auto px-6 py-6">
      <div className="w-full space-y-6">
        <section>
          <div className="mb-3 flex items-center justify-between">
            <div className="flex items-center gap-2">
              <KeyRound className="h-4 w-4 text-[#9AA2B1]" />
              <h2 className="text-[14px] font-semibold text-[#ECEEF2]">Model &amp; Auth Connectors</h2>
            </div>
            <button
              type="button"
              disabled={pendingKey !== null}
              onClick={() => void runRefresh(onRefreshConnectors, setActionError)}
              className="inline-flex h-8 items-center justify-center gap-1.5 whitespace-nowrap rounded-lg border border-[#2D313A] bg-[#191B1F] px-3 text-[12px] font-medium text-[#ECEEF2] transition hover:bg-[#262A32] disabled:opacity-50"
            >
              <RefreshCw className="h-3.5 w-3.5 shrink-0" /> Refresh
            </button>
          </div>
          {actionError && <div className="mb-2 text-[12px] text-rose-300">{actionError}</div>}
          <div className="w-full divide-y divide-[#2D313A]/70 rounded-lg border border-[#2D313A] bg-[#141518]">
            {mergedConnectors.map((c) => {
              const key = providerKey(c.provider);
              const isPending = oauthPendingKey === key;
              return (
                <div
                  key={key}
                  className="flex flex-col gap-2.5 px-4 py-3 transition hover:bg-[#202329]"
                >
                  <div className="flex items-center justify-between gap-4">
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center gap-2">
                        <span
                          className={`h-2 w-2 shrink-0 rounded-full ${c.connected ? "bg-emerald-400" : "bg-[#525866]"}`}
                          title={c.connected ? "Connected" : "Not Connected"}
                        />
                        <strong className="text-[13.5px] font-semibold text-[#ECEEF2]">
                          {providerName(c.provider)}
                        </strong>
                        <span className="text-[11px] text-[#687080]">
                          {authModeLabel(c.auth_mode)}
                        </span>
                        {c.cli_package && (
                          c.cli_package.update_available && onUpdateCli ? (
                            <button
                              type="button"
                              disabled={updatingCliKey !== null}
                              onClick={() => void handleUpdateCli(c.provider)}
                              title={`Run npm install -g ${c.cli_package.package_name}@latest`}
                              className="inline-flex items-center gap-1 rounded-full border border-amber-400/40 bg-amber-500/15 px-2 py-0.5 font-mono text-[10.5px] font-medium text-amber-200 transition hover:bg-amber-500/25 disabled:opacity-50"
                            >
                              {updatingCliKey === key
                                ? "Updating…"
                                : `Update v${c.cli_package.installed_version} → v${c.cli_package.latest_version}`}
                            </button>
                          ) : !c.cli_package.installed_version && onUpdateCli ? (
                            <button
                              type="button"
                              disabled={updatingCliKey !== null}
                              onClick={() => void handleUpdateCli(c.provider)}
                              title={`Install ${c.cli_package.package_name}@latest via npm`}
                              className="inline-flex items-center gap-1 rounded-full border border-indigo-400/35 bg-indigo-500/15 px-2 py-0.5 text-[10.5px] font-medium text-indigo-200 transition hover:bg-indigo-500/25 disabled:opacity-50"
                            >
                              {updatingCliKey === key
                                ? "Installing…"
                                : `Install ${c.cli_package.binary} CLI`}
                            </button>
                          ) : c.cli_package.installed_version ? (
                            <span
                              title={`${c.cli_package.package_name} is up to date`}
                              className="font-mono text-[10.5px] text-[#687080]"
                            >
                              v{c.cli_package.installed_version}
                            </span>
                          ) : null
                        )}
                        {c.connected && (
                          <button
                            type="button"
                            onClick={() => openConfigModal(c.provider, { addingNewAccount: true })}
                            title="Add another account"
                            className="inline-flex shrink-0 items-center gap-1 rounded-md border border-dashed border-[#2D313A] px-1.5 py-0.5 text-[11px] text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
                          >
                            <Plus className="h-3 w-3 shrink-0" /> Add Account
                          </button>
                        )}
                      </div>

                      <div className="mt-0.5 flex flex-wrap items-center gap-x-2 gap-y-0.5 pl-4 text-[12px] text-[#9AA2B1]">
                        {c.connected ? (
                          <>
                            {c.account_label && !(c.accounts && c.accounts.length > 0) && (
                              <span className="truncate" title={c.account_label}>
                                {c.account_label}
                              </span>
                            )}
                            {c.model && !/^m-[0-9a-f]{6,}$/i.test(c.model.trim()) && (
                              <span className="truncate font-mono text-[11px] text-[#687080]">
                                · {c.model}
                              </span>
                            )}
                            {c.usage?.daily_left_label && (
                              <span className="font-mono text-[11.5px] text-emerald-300">
                                · {c.usage.daily_left_label}
                                {c.usage.daily_limit_hours != null ? `/${c.usage.daily_limit_hours}h` : "h"} today
                                {c.usage.monthly_left_hours != null && c.usage.monthly_limit_hours != null
                                  ? ` · ${c.usage.monthly_left_hours}/${c.usage.monthly_limit_hours}h mo`
                                  : ""}
                                {formatResetTime(c.usage.daily_reset_at)
                                  ? ` · resets ${formatResetTime(c.usage.daily_reset_at)}`
                                  : ""}
                              </span>
                            )}
                          </>
                        ) : (
                          <span className="text-[#687080]">
                            {c.error || "Not connected"}
                          </span>
                        )}
                      </div>
                    </div>

                    <div className="grid shrink-0 grid-cols-[148px_124px_96px] items-center gap-2">
                      {c.provider.kind !== "open_ai_compatible" ? (
                        <>
                          <button
                            type="button"
                            disabled={isPending}
                            onClick={() => void handleDirectOAuth(c.provider)}
                            className="inline-flex h-8 w-full items-center justify-center gap-1.5 whitespace-nowrap rounded-lg border border-indigo-400/40 bg-indigo-500/20 px-3 text-[12px] font-medium text-indigo-100 transition hover:bg-indigo-500/30 disabled:opacity-50"
                          >
                            <ExternalLink className="h-3.5 w-3.5 shrink-0" />
                            {isPending ? "Opening…" : "Connect Browser"}
                          </button>
                          <button
                            type="button"
                            onClick={() => openConfigModal(c.provider, { addingNewAccount: false })}
                            className="inline-flex h-8 w-full items-center justify-center gap-1.5 whitespace-nowrap rounded-lg border border-[#2D313A] bg-[#191B1F] px-3 text-[12px] font-medium text-[#ECEEF2] transition hover:bg-[#262A32]"
                          >
                            <Terminal className="h-3.5 w-3.5 shrink-0" />
                            API Key / CLI
                          </button>
                        </>
                      ) : (
                        <button
                          type="button"
                          onClick={() => openConfigModal(c.provider, { addingNewAccount: false })}
                          className="col-span-2 inline-flex h-8 w-full items-center justify-center gap-1.5 whitespace-nowrap rounded-lg border border-indigo-400/40 bg-indigo-500/20 px-3 text-[12px] font-medium text-indigo-100 transition hover:bg-indigo-500/30"
                        >
                          <Terminal className="h-3.5 w-3.5 shrink-0" />
                          Configure Endpoint / API Key
                        </button>
                      )}
                      {c.connected ? (
                        <button
                          type="button"
                          disabled={pendingKey === key}
                          onClick={() => void handleLogout(c.provider)}
                          className="inline-flex h-8 w-full items-center justify-center gap-1.5 whitespace-nowrap rounded-lg border border-rose-500/35 bg-rose-500/15 px-3 text-[12px] font-medium text-rose-200 transition hover:bg-rose-500/25 disabled:opacity-50"
                        >
                          <LogOut className="h-3.5 w-3.5 shrink-0" />
                          {pendingKey === key ? "Signing out…" : "Sign Out"}
                        </button>
                      ) : (
                        <span className="h-8 w-full" aria-hidden="true" />
                      )}
                    </div>
                  </div>

                  {c.accounts && c.accounts.length > 0 && (
                    <div className="flex flex-wrap items-center gap-1.5 pl-4 pt-0.5">
                      {c.accounts.length > 1 && (
                        <span className="whitespace-nowrap text-[11px] text-[#687080]">Switch:</span>
                      )}
                      {c.accounts.map((acc) => {
                        const isActive = acc.active || (c.active_account_id ? c.active_account_id === acc.id : false);
                        const switchKey = `${key}:${acc.id}`;
                        const isSwitching = switchPendingKey === switchKey;
                        const isRemoving = pendingKey === switchKey;
                        return (
                          <span
                            key={acc.id}
                            className={`inline-flex h-7 items-center gap-1.5 whitespace-nowrap rounded-md border px-2.5 text-[11.5px] font-medium ${isActive ? "border-emerald-500/35 bg-emerald-500/15 text-emerald-200" : "border-[#2D313A] bg-[#191B1F] text-[#ECEEF2]"}`}
                            title={acc.model ? `${acc.label} · ${acc.model}` : acc.label}
                          >
                            {isActive ? <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-emerald-400" /> : null}
                            <button
                              type="button"
                              disabled={isActive || isSwitching || isRemoving || switchPendingKey !== null}
                              onClick={() => void handleSwitch(c.provider, acc.id)}
                              className="inline-flex h-7 items-center whitespace-nowrap text-inherit transition disabled:cursor-default disabled:opacity-90 enabled:hover:opacity-80"
                            >
                              {isSwitching ? "Switching…" : acc.label}
                            </button>
                            <button
                              type="button"
                              disabled={isRemoving || isSwitching}
                              onClick={() => void handleLogout(c.provider, acc.id)}
                              title={`Remove ${acc.label}`}
                              aria-label={`Remove ${acc.label}`}
                              className="inline-flex h-7 w-4 shrink-0 items-center justify-center text-[#9AA2B1] transition hover:text-rose-300 disabled:opacity-50"
                            >
                              ×
                            </button>
                          </span>
                        );
                      })}
                      <button
                        type="button"
                        onClick={() => openConfigModal(c.provider, { addingNewAccount: true })}
                        className="inline-flex h-7 items-center justify-center gap-1 whitespace-nowrap rounded-md border border-dashed border-[#2D313A] px-2 text-[11.5px] text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
                      >
                        <Plus className="h-3 w-3 shrink-0" />
                        Add Account
                      </button>
                    </div>
                  )}

                  {isPending && (
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="inline-flex items-center gap-1.5 whitespace-nowrap rounded-full border border-amber-500/35 bg-amber-500/15 px-2.5 py-1 text-[11px] font-medium text-amber-300">
                        <span className="spinner-ring h-3 w-3" /> Waiting for browser sign-in…
                      </span>
                      {oauthWaitingUrl && (
                        <button
                          type="button"
                          onClick={() => {
                            void navigator.clipboard
                              ?.writeText(oauthWaitingUrl)
                              .then(() => setCopied(true))
                              .catch(() => {});
                          }}
                          className="inline-flex items-center gap-1 whitespace-nowrap rounded-full border border-[#2D313A] bg-[#191B1F] px-2 py-1 text-[11px] text-[#9AA2B1] hover:text-[#ECEEF2]"
                        >
                          {copied ? <Check className="h-3 w-3" /> : <Copy className="h-3 w-3" />}{" "}
                          {copied ? "Copied" : "Copy URL"}
                        </button>
                      )}
                      {oauthWaitingUrl && (
                        <button
                          type="button"
                          onClick={() => void openExternalUrl(oauthWaitingUrl).catch(() => {})}
                          className="inline-flex items-center gap-1 whitespace-nowrap rounded-full border border-[#2D313A] bg-[#191B1F] px-2 py-1 text-[11px] text-[#9AA2B1] hover:text-[#ECEEF2]"
                        >
                          <ExternalLink className="h-3 w-3" /> Reopen
                        </button>
                      )}
                      <button
                        type="button"
                        onClick={() => {
                          setOauthPendingKey(null);
                          setOauthBaseline(null);
                          setOauthWaitingUrl(null);
                        }}
                        className="inline-flex items-center gap-1 whitespace-nowrap rounded-full border border-[#2D313A] bg-[#191B1F] px-2 py-1 text-[11px] text-[#9AA2B1] hover:text-[#ECEEF2]"
                      >
                        Cancel
                      </button>
                    </div>
                  )}
                  {oauthError && oauthErrorKey === key && (
                    <div className="text-[12px] text-rose-300">{oauthError}</div>
                  )}
                </div>
              );
            })}
          </div>
        </section>

        <section>
          <div className="mb-3 flex items-center justify-between">
            <div className="flex items-center gap-2">
              <Server className="h-4 w-4 text-[#9AA2B1]" />
              <h2 className="text-[14px] font-semibold text-[#ECEEF2]">
                MCP Servers ({mcpServers.length})
              </h2>
            </div>
            <div className="flex items-center gap-2">
              <button
                type="button"
                onClick={() => setAddMcpOpen(true)}
                className="inline-flex items-center gap-1.5 rounded-lg bg-[#ECEEF2] px-3 py-1.5 text-[13px] font-semibold text-[#141518] transition hover:bg-white"
              >
                <Plus className="h-3.5 w-3.5" /> Add MCP Server
              </button>
              <button
                type="button"
                disabled={mcpPendingName !== null}
                onClick={() => void runRefresh(onRefreshMcp, setMcpError)}
                className="inline-flex items-center gap-1.5 rounded-lg border border-[#2D313A] bg-[#202329] px-3 py-1.5 text-[13px] font-medium text-[#ECEEF2] transition hover:bg-[#262A32] disabled:opacity-50"
              >
                <RefreshCw className="h-3.5 w-3.5" /> Refresh
              </button>
            </div>
          </div>
          {mcpError && <div className="mb-2 text-[12px] text-rose-300">{mcpError}</div>}

          {mcpServers.length === 0 ? (
            <div className="w-full rounded-xl border border-dashed border-white/[0.08] bg-[#11131a] px-5 py-8 text-center text-xs text-slate-400">
              No MCP servers configured yet. Add one above or connect an app below.
            </div>
          ) : (
            <div className="w-full divide-y divide-[#2D313A]/70 rounded-lg border border-[#2D313A] bg-[#141518]">
              {mcpServers.map((srv) => {
                const transportBadge =
                  srv.transport.transport === "stdio" ? "stdio" : "streamable-http";
                const detail =
                  srv.transport.transport === "stdio"
                    ? `${srv.transport.command} ${srv.transport.args.join(" ")}`
                    : srv.transport.url;
                return (
                  <div
                    key={srv.name}
                    className="flex items-center justify-between gap-4 px-3.5 py-2.5 transition hover:bg-[#202329]"
                  >
                    <div className="min-w-0 flex-1">
                      <div className="flex flex-wrap items-center gap-2">
                        <span className="truncate text-[13px] font-medium text-[#ECEEF2]">
                          {srv.name}
                        </span>
                        <span className="rounded bg-[#262A32] px-1.5 py-0.5 font-mono text-[10px] text-[#9AA2B1]">
                          {transportBadge}
                        </span>
                        <span
                          className={`inline-flex items-center gap-1 text-[10.5px] font-medium ${
                            srv.enabled ? "text-emerald-300" : "text-[#9AA2B1]"
                          }`}
                        >
                          <span
                            className={`h-1.5 w-1.5 rounded-full ${
                              srv.enabled ? "bg-emerald-400" : "bg-slate-600"
                            }`}
                          />
                          {srv.enabled ? "Enabled" : "Disabled"}
                        </span>
                      </div>
                      <p className="mt-0.5 truncate font-mono text-[11.5px] text-[#9AA2B1]">
                        {detail}
                      </p>
                    </div>

                    <div className="flex shrink-0 items-center gap-1.5">
                      <button
                        type="button"
                        disabled={mcpPendingName === srv.name}
                        onClick={() =>
                          void handleMcpAction(srv.name, async () => {
                            await onToggleMcp(srv.name, !srv.enabled);
                            await onRefreshMcp();
                          })
                        }
                        className={`inline-flex items-center gap-1 whitespace-nowrap rounded-md border px-2.5 py-1 text-[11.5px] font-medium transition disabled:opacity-50 ${
                          srv.enabled
                            ? "border-amber-500/30 bg-amber-500/10 text-amber-200 hover:bg-amber-500/20"
                            : "border-emerald-500/30 bg-emerald-500/10 text-emerald-200 hover:bg-emerald-500/20"
                        }`}
                      >
                        <Power className="h-3 w-3 shrink-0" />
                        {mcpPendingName === srv.name
                          ? "Saving…"
                          : srv.enabled
                            ? "Disable"
                            : "Enable"}
                      </button>
                      <button
                        type="button"
                        disabled={mcpPendingName === srv.name}
                        onClick={() =>
                          void handleMcpAction(srv.name, async () => {
                            await onRemoveMcp(srv.name);
                            await onRefreshMcp();
                          })
                        }
                        title={`Remove ${srv.name}`}
                        className="inline-flex items-center justify-center rounded-md border border-rose-500/30 bg-rose-500/10 p-1.5 text-rose-200 transition hover:bg-rose-500/20 disabled:opacity-50"
                      >
                        <Trash2 className="h-3.5 w-3.5 shrink-0" />
                      </button>
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </section>

        <section>
          <div className="mb-3 flex items-center justify-between">
            <div className="flex items-center gap-2">
              <Sparkles className="h-4 w-4 text-indigo-400" />
              <h2 className="text-[14px] font-semibold text-[#ECEEF2]">
                Apps &amp; Service Connectors (Google Workspace, Productivity &amp; Dev)
              </h2>
            </div>
          </div>
          <div className="w-full divide-y divide-[#2D313A]/70 rounded-lg border border-[#2D313A] bg-[#141518]">
            {[
              {
                name: "google-workspace",
                label: "Google Workspace (Drive, Docs, Gmail, Calendar)",
                category: "Google Apps",
                description: "Read & search Google Drive, Docs, Sheets, Gmail, and Calendar via MCP.",
                command: "npx",
                args: ["-y", "@modelcontextprotocol/server-gdrive"],
              },
              {
                name: "gmail",
                label: "Gmail",
                category: "Google Apps",
                description: "Search, read, draft, and send Gmail messages via MCP.",
                command: "npx",
                args: ["-y", "@gongrzhe/server-gmail-autoauth-mcp"],
              },
              {
                name: "google-calendar",
                label: "Google Calendar",
                category: "Google Apps",
                description: "List events, check availability, and create calendar invites via MCP.",
                command: "npx",
                args: ["-y", "@cocal/google-calendar-mcp"],
              },
              {
                name: "notion",
                label: "Notion",
                category: "Productivity",
                description: "Search, read, and update Notion pages and databases.",
                command: "npx",
                args: ["-y", "@notionhq/notion-mcp-server"],
              },
              {
                name: "linear",
                label: "Linear",
                category: "Project Management",
                description: "Manage Linear issues, projects, and cycles.",
                command: "npx",
                args: ["-y", "mcp-remote", "https://mcp.linear.app/sse"],
              },
              {
                name: "slack",
                label: "Slack",
                category: "Communication",
                description: "Read channels, search threads, and post Slack messages.",
                command: "npx",
                args: ["-y", "@modelcontextprotocol/server-slack"],
              },
              {
                name: "figma",
                label: "Figma",
                category: "Design",
                description: "Inspect Figma frames, components, and design tokens.",
                command: "npx",
                args: ["-y", "figma-developer-mcp"],
              },
              {
                name: "playwright",
                label: "Playwright Browser",
                category: "Automation",
                description: "Control a browser for testing, screenshots, and web inspection.",
                command: "npx",
                args: ["-y", "@playwright/mcp@latest"],
              },
            ].map((preset) => {
              const existing = mcpServers.find(
                (s) => s.name.toLowerCase() === preset.name.toLowerCase(),
              );
              const isBusy = mcpPendingName === preset.name;
              return (
                <div
                  key={preset.name}
                  className="flex items-center justify-between gap-4 px-3.5 py-2.5 transition hover:bg-[#202329]"
                >
                  <div className="min-w-0 flex-1">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="truncate text-[13px] font-medium text-[#ECEEF2]">
                        {preset.label}
                      </span>
                      <span className="rounded bg-[#262A32] px-1.5 py-0.5 text-[10px] font-medium text-[#9AA2B1]">
                        {preset.category}
                      </span>
                      {existing && (
                        <span className="inline-flex items-center gap-1 text-[10.5px] font-medium text-emerald-300">
                          <span className="h-1.5 w-1.5 rounded-full bg-emerald-400" />
                          Connected
                        </span>
                      )}
                    </div>
                    <p className="mt-0.5 truncate text-[12px] text-[#9AA2B1]">
                      {preset.description}
                    </p>
                  </div>
                  <div className="flex shrink-0 items-center gap-1.5">
                    {existing ? (
                      <button
                        type="button"
                        disabled={isBusy}
                        onClick={() =>
                          void handleMcpAction(preset.name, async () => {
                            await onToggleMcp(existing.name, !existing.enabled);
                            await onRefreshMcp();
                          })
                        }
                        className={`inline-flex items-center gap-1 whitespace-nowrap rounded-md border px-2.5 py-1 text-[11.5px] font-medium transition disabled:opacity-50 ${
                          existing.enabled
                            ? "border-amber-500/30 bg-amber-500/10 text-amber-200 hover:bg-amber-500/20"
                            : "border-emerald-500/30 bg-emerald-500/10 text-emerald-200 hover:bg-emerald-500/20"
                        }`}
                      >
                        <Power className="h-3 w-3 shrink-0" />
                        {existing.enabled ? "Disable" : "Enable"}
                      </button>
                    ) : (
                      <button
                        type="button"
                        disabled={isBusy}
                        onClick={() =>
                          void handleMcpAction(preset.name, async () => {
                            await onAddMcp({
                              name: preset.name,
                              enabled: true,
                              transport: {
                                transport: "stdio",
                                command: preset.command,
                                args: preset.args,
                                env: {},
                              },
                            });
                            await onRefreshMcp();
                          })
                        }
                        className="inline-flex items-center gap-1 whitespace-nowrap rounded-md border border-indigo-400/40 bg-indigo-500/15 px-2.5 py-1 text-[11.5px] font-semibold text-indigo-200 transition hover:bg-indigo-500/25 disabled:opacity-50"
                      >
                        <Plus className="h-3 w-3 shrink-0" />
                        {isBusy ? "Connecting…" : "Connect"}
                      </button>
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        </section>
      </div>

      {configTarget && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4"
          onClick={() => { setConfigTarget(null); setAddingNewAccount(false); }}
        >
          <div
            className="w-full max-w-md overflow-hidden rounded-xl border border-[#2D313A] bg-[#202329]"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="flex items-center justify-between border-b border-[#2D313A] px-4 py-3">
              <strong className="text-[14px] text-[#ECEEF2]">
                {addingNewAccount
                  ? `Add Account · ${providerName(configTarget)}`
                  : `Configure ${providerName(configTarget)}`}
              </strong>
              <button
                type="button"
                onClick={() => { setConfigTarget(null); setAddingNewAccount(false); }}
                className="rounded p-1 text-[#9AA2B1] hover:bg-[#262A32] hover:text-[#ECEEF2]"
              >
                <X className="h-4 w-4" />
              </button>
            </div>

            <div className="p-4">
              <div className="mb-4 flex gap-1 rounded-lg border border-[#2D313A] bg-[#141518] p-1 text-[13px]">
                <button
                  type="button"
                  onClick={() => setConfigTab("api_key")}
                  className={`flex-1 rounded-md py-1.5 font-medium transition ${
                    configTab === "api_key"
                      ? "bg-[#262A32] text-[#ECEEF2]"
                      : "text-[#9AA2B1] hover:text-[#ECEEF2]"
                  }`}
                >
                  API Key
                </button>
                <button
                  type="button"
                  onClick={() => setConfigTab("cli")}
                  className={`flex-1 rounded-md py-1.5 font-medium transition ${
                    configTab === "cli"
                      ? "bg-[#262A32] text-[#ECEEF2]"
                      : "text-[#9AA2B1] hover:text-[#ECEEF2]"
                  }`}
                >
                  CLI Tool
                </button>
              </div>

              {configError && <div className="mb-3 text-[12px] text-rose-300">{configError}</div>}
              <div className="mb-3">
                <label className="mb-1 block text-[13px] text-[#9AA2B1]">
                  Account Label <span className="text-[#687080]">(optional — e.g. Personal, Work, Local Ollama)</span>
                </label>
                <input
                  type="text"
                  value={accountLabelInput}
                  onChange={(e) => setAccountLabelInput(e.target.value)}
                  placeholder="Personal"
                  className="w-full rounded-lg border border-[#2D313A] bg-[#141518] px-3 py-2 text-[13px] text-[#ECEEF2] outline-none focus:border-[#687080]"
                />
              </div>
              {configTab === "api_key" ? (
                <div className="space-y-3 text-[13px]">
                  <div>
                    <label className="mb-1 block text-[#9AA2B1]">
                      API Key{" "}
                      {isOpenAiCompatible(configTarget) && <span className="text-[#687080]">(optional for local endpoints)</span>}
                    </label>
                    <input
                      type="password"
                      value={apiKeyInput}
                      onChange={(e) => setApiKeyInput(e.target.value)}
                      placeholder="sk-..."
                      className="w-full rounded-lg border border-[#2D313A] bg-[#141518] px-3 py-2 font-mono text-[#ECEEF2] outline-none focus:border-[#687080]"
                    />
                  </div>
                  <div>
                    <label className="mb-1 block text-[#9AA2B1]">
                      Base URL{" "}
                      {isOpenAiCompatible(configTarget) ? (
                        <span className="text-[#687080]">(required — e.g. http://localhost:11434/v1)</span>
                      ) : (
                        <span className="text-[#687080]">(optional)</span>
                      )}
                    </label>
                    <input
                      type="text"
                      value={baseUrlInput}
                      onChange={(e) => setBaseUrlInput(e.target.value)}
                      placeholder="https://api.openai.com/v1"
                      className="w-full rounded-lg border border-[#2D313A] bg-[#141518] px-3 py-2 font-mono text-[#ECEEF2] outline-none focus:border-[#687080]"
                    />
                  </div>
                  {isOpenAiCompatible(configTarget) && (
                    <p className="text-[12px] text-[#687080]">
                      Local servers such as Ollama, LM Studio and vLLM need only the base URL.
                    </p>
                  )}
                </div>
              ) : (
                <div className="space-y-3 text-[13px]">
                  <div>
                    <label className="mb-1 block text-[#9AA2B1]">CLI Binary</label>
                    <input
                      type="text"
                      value={cliBinaryInput}
                      onChange={(e) => setCliBinaryInput(e.target.value)}
                      placeholder="claude / codex / gh"
                      className="w-full rounded-lg border border-[#2D313A] bg-[#141518] px-3 py-2 font-mono text-[#ECEEF2] outline-none focus:border-[#687080]"
                    />
                  </div>
                  <p className="text-[12px] text-[#687080]">
                    Uses your local CLI authentication session.
                  </p>
                </div>
              )}
            </div>

            <div className="flex justify-end gap-2 border-t border-[#2D313A] bg-[#191B1F] px-4 py-3">
              <button
                type="button"
                onClick={() => { setConfigTarget(null); setAddingNewAccount(false); }}
                className="rounded-lg border border-[#2D313A] px-3 py-1.5 text-[13px] text-[#9AA2B1] hover:bg-[#262A32] hover:text-[#ECEEF2]"
              >
                Cancel
              </button>
              <button
                type="button"
                disabled={submitting}
                onClick={() => void handleSaveConfig()}
                className="rounded-lg bg-[#ECEEF2] px-3.5 py-1.5 text-[13px] font-semibold text-[#141518] hover:bg-white disabled:opacity-50"
              >
                Save Connector
              </button>
            </div>
          </div>
        </div>
      )}

      {addMcpOpen && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4"
          onClick={() => setAddMcpOpen(false)}
        >
          <div
            className="w-full max-w-md overflow-hidden rounded-xl border border-[#2D313A] bg-[#202329]"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="flex items-center justify-between border-b border-[#2D313A] px-4 py-3">
              <strong className="text-[14px] text-[#ECEEF2]">Add MCP Server</strong>
              <button
                type="button"
                onClick={() => setAddMcpOpen(false)}
                className="rounded p-1 text-[#9AA2B1] hover:bg-[#262A32] hover:text-[#ECEEF2]"
              >
                <X className="h-4 w-4" />
              </button>
            </div>

            <div className="space-y-3 p-4 text-[13px]">
              {mcpError && <div className="text-[12px] text-rose-300">{mcpError}</div>}
              <div>
                <label className="mb-1 block text-[#9AA2B1]">Server Name</label>
                <input
                  type="text"
                  value={mcpName}
                  onChange={(e) => setMcpName(e.target.value)}
                  placeholder="github-mcp"
                  className="w-full rounded-lg border border-[#2D313A] bg-[#141518] px-3 py-2 text-[#ECEEF2] outline-none focus:border-[#687080]"
                />
              </div>

              <div className="flex gap-1 rounded-lg border border-[#2D313A] bg-[#141518] p-1">
                <button
                  type="button"
                  onClick={() => setMcpTransport("stdio")}
                  className={`flex-1 rounded-md py-1.5 font-medium transition ${
                    mcpTransport === "stdio"
                      ? "bg-[#262A32] text-[#ECEEF2]"
                      : "text-[#9AA2B1] hover:text-[#ECEEF2]"
                  }`}
                >
                  Stdio
                </button>
                <button
                  type="button"
                  onClick={() => setMcpTransport("streamable_http")}
                  className={`flex-1 rounded-md py-1.5 font-medium transition ${
                    mcpTransport === "streamable_http"
                      ? "bg-[#262A32] text-[#ECEEF2]"
                      : "text-[#9AA2B1] hover:text-[#ECEEF2]"
                  }`}
                >
                  Streamable HTTP
                </button>
              </div>

              {mcpTransport === "stdio" ? (
                <>
                  <div>
                    <label className="mb-1 block text-[#9AA2B1]">Command</label>
                    <input
                      type="text"
                      value={mcpCommand}
                      onChange={(e) => setMcpCommand(e.target.value)}
                      placeholder="npx"
                      className="w-full rounded-lg border border-[#2D313A] bg-[#141518] px-3 py-2 font-mono text-[#ECEEF2] outline-none focus:border-[#687080]"
                    />
                  </div>
                  <div>
                    <label className="mb-1 block text-[#9AA2B1]">Arguments</label>
                    <input
                      type="text"
                      value={mcpArgs}
                      onChange={(e) => setMcpArgs(e.target.value)}
                      placeholder="-y @modelcontextprotocol/server-filesystem ."
                      className="w-full rounded-lg border border-[#2D313A] bg-[#141518] px-3 py-2 font-mono text-[#ECEEF2] outline-none focus:border-[#687080]"
                    />
                  </div>
                </>
              ) : (
                <>
                  <div>
                    <label className="mb-1 block text-[#9AA2B1]">Endpoint URL</label>
                    <input
                      type="text"
                      value={mcpUrl}
                      onChange={(e) => setMcpUrl(e.target.value)}
                      placeholder="https://mcp.example.com/sse"
                      className="w-full rounded-lg border border-[#2D313A] bg-[#141518] px-3 py-2 font-mono text-[#ECEEF2] outline-none focus:border-[#687080]"
                    />
                  </div>
                  <div>
                    <label className="mb-1 block text-[#9AA2B1]">
                      Headers <span className="text-[#687080]">(Key: Value, one per line)</span>
                    </label>
                    <textarea
                      rows={3}
                      value={mcpHeaders}
                      onChange={(e) => setMcpHeaders(e.target.value)}
                      placeholder="Authorization: Bearer ..."
                      className="w-full rounded-lg border border-[#2D313A] bg-[#141518] px-3 py-2 font-mono text-[#ECEEF2] outline-none focus:border-[#687080]"
                    />
                  </div>
                </>
              )}
            </div>

            <div className="flex justify-end gap-2 border-t border-[#2D313A] bg-[#191B1F] px-4 py-3">
              <button
                type="button"
                onClick={() => setAddMcpOpen(false)}
                className="rounded-lg border border-[#2D313A] px-3 py-1.5 text-[13px] text-[#9AA2B1] hover:bg-[#262A32] hover:text-[#ECEEF2]"
              >
                Cancel
              </button>
              <button
                type="button"
                disabled={
                  submitting ||
                  !mcpName.trim() ||
                  (mcpTransport === "stdio" ? !mcpCommand.trim() : !mcpUrl.trim())
                }
                onClick={() => void handleAddMcpSubmit()}
                className="rounded-lg bg-[#ECEEF2] px-3.5 py-1.5 text-[13px] font-semibold text-[#141518] hover:bg-white disabled:opacity-50"
              >
                Add Server
              </button>
            </div>
          </div>
        </div>
      )}

      {customOAuthTarget && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4"
          onClick={() => setCustomOAuthTarget(null)}
        >
          <div
            className="w-full max-w-md overflow-hidden rounded-xl border border-[#2D313A] bg-[#202329]"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="flex items-center justify-between border-b border-[#2D313A] px-4 py-3">
              <strong className="text-[14px] text-[#ECEEF2]">
                OAuth Settings · {providerName(customOAuthTarget)}
              </strong>
              <button
                type="button"
                onClick={() => setCustomOAuthTarget(null)}
                className="rounded p-1 text-[#9AA2B1] hover:bg-[#262A32] hover:text-[#ECEEF2]"
              >
                <X className="h-4 w-4" />
              </button>
            </div>

            <div className="space-y-3 p-4 text-[13px]">
              {customOAuthError && <div className="text-[12px] text-rose-300">{customOAuthError}</div>}
              <div>
                <label className="mb-1 block text-[#9AA2B1]">Client ID</label>
                <input
                  type="text"
                  value={customClientId}
                  onChange={(e) => setCustomClientId(e.target.value)}
                  placeholder="your-oauth-client-id"
                  className="w-full rounded-lg border border-[#2D313A] bg-[#141518] px-3 py-2 font-mono text-[#ECEEF2] outline-none focus:border-[#687080]"
                />
              </div>
              <div>
                <label className="mb-1 block text-[#9AA2B1]">Authorization URL</label>
                <input
                  type="text"
                  value={customAuthUrl}
                  onChange={(e) => setCustomAuthUrl(e.target.value)}
                  placeholder="https://idp.example.com/oauth/authorize"
                  className="w-full rounded-lg border border-[#2D313A] bg-[#141518] px-3 py-2 font-mono text-[#ECEEF2] outline-none focus:border-[#687080]"
                />
              </div>
              <div>
                <label className="mb-1 block text-[#9AA2B1]">Token URL</label>
                <input
                  type="text"
                  value={customTokenUrl}
                  onChange={(e) => setCustomTokenUrl(e.target.value)}
                  placeholder="https://idp.example.com/oauth/token"
                  className="w-full rounded-lg border border-[#2D313A] bg-[#141518] px-3 py-2 font-mono text-[#ECEEF2] outline-none focus:border-[#687080]"
                />
              </div>
              <div>
                <label className="mb-1 block text-[#9AA2B1]">
                  Scopes <span className="text-[#687080]">(optional, space or comma separated)</span>
                </label>
                <input
                  type="text"
                  value={customScopes}
                  onChange={(e) => setCustomScopes(e.target.value)}
                  placeholder="openid profile email"
                  className="w-full rounded-lg border border-[#2D313A] bg-[#141518] px-3 py-2 font-mono text-[#ECEEF2] outline-none focus:border-[#687080]"
                />
              </div>
            </div>

            <div className="flex justify-end gap-2 border-t border-[#2D313A] bg-[#191B1F] px-4 py-3">
              <button
                type="button"
                onClick={() => setCustomOAuthTarget(null)}
                className="rounded-lg border border-[#2D313A] px-3 py-1.5 text-[13px] text-[#9AA2B1] hover:bg-[#262A32] hover:text-[#ECEEF2]"
              >
                Cancel
              </button>
              <button
                type="button"
                disabled={!customClientId.trim() || !customAuthUrl.trim() || !customTokenUrl.trim()}
                onClick={() => void handleCustomOAuthSubmit()}
                className="rounded-lg bg-[#ECEEF2] px-3.5 py-1.5 text-[13px] font-semibold text-[#141518] hover:bg-white disabled:opacity-50"
              >
                Continue in Browser
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
