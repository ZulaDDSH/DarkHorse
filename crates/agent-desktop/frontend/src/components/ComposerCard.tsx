import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { ArrowUp, Clock, Loader2, Mic, Paperclip, PhoneOff, Square, Terminal, Wand2 } from "lucide-react";
import { AccessControlPicker } from "./AccessControlPicker";
import {
  AttachmentStrip,
  AtFileMenu,
  CheckeredFlagIcon,
  readUploadedFiles,
  useAtFileMention,
  type ComposerAttachment,
} from "./ComposerAttachments";
import { ModelPicker } from "./ModelPicker";
import { ReasoningLevelPicker } from "./ReasoningLevelPicker";
import { ThreadHooksButton, ThreadMcpButton } from "./ThreadToolsPopover";
import {
  detectActiveSlashProvider,
  filterSlashCommands,
  scopeLabel,
  type SlashCommandDef,
} from "../lib/slashCommands";
import type {
  AccessMode,
  ConnectorUsageSummary,
  HookConfig,
  McpServerConfig,
} from "../lib/types";

export type ComposerMode = "chat" | "plan" | "auto";

interface ComposerCardProps {
  value: string;
  onChange: (value: string) => void;
  mode: ComposerMode;
  onModeChange: (mode: ComposerMode) => void;
  goalMode?: boolean;
  onToggleGoalMode?: () => void;
  autoResponder?: boolean;
  onToggleAutoResponder?: (next: boolean) => void;
  enhancingPrompt?: boolean;
  onEnhancePrompt?: () => void;
  accessMode: AccessMode;
  onAccessModeChange: (mode: AccessMode) => void;
  model: string;
  availableModels: string[];
  hasConnectedModels?: boolean;
  hideModelPicker?: boolean;
  favoriteModels?: string[];
  hiddenModels?: string[];
  onToggleFavorite?: (model: string) => void;
  onToggleHidden?: (model: string) => void;
  onShowAllModels?: () => void;
  connectorsLoading?: boolean;
  pendingModel: string | null;
  onModelChange: (model: string) => void;
  reasoningLevel?: string | null;
  onReasoningLevelChange?: (level: string) => void;
  isStreaming: boolean;
  busy: boolean;
  contextTokens?: number;
  maxTokens?: number;
  freebuffUsage?: ConnectorUsageSummary | null;
  workspacePath?: string | null;
  attachments?: ComposerAttachment[];
  onAddAttachments?: (items: ComposerAttachment[]) => void;
  onRemoveAttachment?: (id: string) => void;
  onRefreshUsage?: () => void;
  onOpenConnectors?: () => void;
  onSubmit: () => void;
  onStop?: () => void;
  onAttachContext: (fileName: string) => void;
  hooks?: HookConfig[];
  onToggleHook?: (id: string, enabled: boolean) => Promise<void>;
  onRefreshHooks?: () => Promise<void>;
  onOpenHooksSettings?: () => void;
  mcpServers?: McpServerConfig[];
  onToggleMcp?: (name: string, enabled: boolean) => Promise<void>;
  onRefreshMcp?: () => Promise<void>;
  liveVoiceActive?: boolean;
  onToggleLiveVoice?: () => void;
  liveVoiceBanner?: ReactNode;
}

function formatResetShort(iso?: string | null): string | null {
  if (!iso) return null;
  const parsed = new Date(iso);
  if (Number.isNaN(parsed.getTime())) return null;
  return parsed.toLocaleString(undefined, {
    weekday: "short",
    hour: "numeric",
    minute: "2-digit",
  });
}

export function ComposerCard({
  value,
  onChange,
  mode,
  onModeChange,
  goalMode = false,
  onToggleGoalMode,
  autoResponder = false,
  onToggleAutoResponder,
  enhancingPrompt = false,
  onEnhancePrompt,
  accessMode,
  onAccessModeChange,
  model,
  availableModels,
  hasConnectedModels,
  hideModelPicker = false,
  favoriteModels = [],
  hiddenModels = [],
  onToggleFavorite,
  onToggleHidden,
  onShowAllModels,
  connectorsLoading = false,
  pendingModel,
  onModelChange,
  reasoningLevel = null,
  onReasoningLevelChange,
  isStreaming,
  busy,
  contextTokens = 0,
  maxTokens = 0,
  freebuffUsage,
  workspacePath,
  attachments = [],
  onAddAttachments,
  onRemoveAttachment,
  onRefreshUsage,
  onOpenConnectors,
  onSubmit,
  onStop,
  onAttachContext,
  hooks = [],
  onToggleHook,
  onRefreshHooks,
  onOpenHooksSettings,
  mcpServers = [],
  onToggleMcp,
  onRefreshMcp,
  liveVoiceActive = false,
  onToggleLiveVoice,
  liveVoiceBanner,
}: ComposerCardProps) {
  const fileInputRef = useRef<HTMLInputElement | null>(null);
  const textareaRef = useRef<HTMLTextAreaElement | null>(null);
  const [slashDismissed, setSlashDismissed] = useState(false);
  const [slashIndex, setSlashIndex] = useState(0);
  const [atDismissed, setAtDismissed] = useState(false);
  const [atIndex, setAtIndex] = useState(0);
  const [dragActive, setDragActive] = useState(false);

  const modelList = Array.from(
    new Set(availableModels.map((m) => m.trim()).filter(Boolean)),
  );
  const trimmedModel = model.trim();
  const hasRealModels =
    hasConnectedModels ?? (modelList.length > 0 || Boolean(trimmedModel));
  const effectiveModel = trimmedModel || modelList[0] || "";
  const canSend =
    !busy &&
    (hasRealModels || value.trim().startsWith("/")) &&
    (value.trim().length > 0 || attachments.length > 0);
  const activeProvider = useMemo(
    () => detectActiveSlashProvider(pendingModel || model),
    [model, pendingModel],
  );
  const isSlashTyping = useMemo(() => {
    const trimmed = value.trimStart();
    return trimmed.startsWith("/") && !trimmed.includes("\n") && !/\s/.test(trimmed);
  }, [value]);
  const slashMatches = useMemo(
    () =>
      isSlashTyping && !slashDismissed
        ? filterSlashCommands(value, activeProvider).slice(0, 8)
        : [],
    [activeProvider, isSlashTyping, slashDismissed, value],
  );
  const showSlashMenu = slashMatches.length > 0;

  const { mention: atMention, matches: atMatches } = useAtFileMention(
    value,
    workspacePath,
    atDismissed || showSlashMenu,
  );
  const showAtMenu = Boolean(atMention) && atMatches.length > 0;

  useEffect(() => {
    setSlashIndex(0);
    if (!isSlashTyping) {
      setSlashDismissed(false);
    }
  }, [isSlashTyping, value]);

  useEffect(() => {
    setAtIndex(0);
    if (!value.includes("@")) {
      setAtDismissed(false);
    }
  }, [value]);

  const applySlashSelection = (cmd: SlashCommandDef) => {
    const next = cmd.takesArgs ? `${cmd.command} ` : cmd.command;
    onChange(next);
    setSlashDismissed(true);
    textareaRef.current?.focus();
  };

  const applyAtSelection = (relPath: string) => {
    if (!atMention) return;
    const before = value.slice(0, atMention.startIndex);
    onChange(`${before}@${relPath} `);
    setAtDismissed(true);
    textareaRef.current?.focus();
  };

  const handleFilesSelected = async (files: FileList | File[]) => {
    if (files.length === 0) return;
    if (onAddAttachments) {
      const parsed = await readUploadedFiles(files);
      if (parsed.length > 0) {
        onAddAttachments(parsed);
      }
      return;
    }
    const first = Array.from(files)[0];
    if (first) onAttachContext(first.name);
  };

  const showFreebuffPill = Boolean(freebuffUsage?.daily_left_label);
  const freebuffTooltip = freebuffUsage
    ? [
        freebuffUsage.daily_left_label
          ? `Today: ${freebuffUsage.daily_left_label}${freebuffUsage.daily_limit_hours != null ? ` / ${freebuffUsage.daily_limit_hours}h` : ""} left`
          : null,
        formatResetShort(freebuffUsage.daily_reset_at)
          ? `Resets ${formatResetShort(freebuffUsage.daily_reset_at)}`
          : null,
        freebuffUsage.monthly_left_hours != null && freebuffUsage.monthly_limit_hours != null
          ? `Monthly: ${freebuffUsage.monthly_left_hours} / ${freebuffUsage.monthly_limit_hours}h left`
          : null,
        "Click to refresh usage",
      ]
        .filter(Boolean)
        .join(" · ")
    : "";

  return (
    <div
      onDragOver={(e) => {
        e.preventDefault();
        setDragActive(true);
      }}
      onDragLeave={() => setDragActive(false)}
      onDrop={(e) => {
        e.preventDefault();
        setDragActive(false);
        if (e.dataTransfer.files?.length) {
          void handleFilesSelected(e.dataTransfer.files);
        }
      }}
      className={`relative mx-auto w-full max-w-[820px] rounded-[16px] border bg-[#202329] p-3.5 transition-colors ${
        dragActive
          ? "border-indigo-400 bg-[#232734]"
          : goalMode
            ? "border-amber-400/50 focus-within:border-amber-400/70"
            : "border-[#2D313A] focus-within:border-[#4B5565]"
      } ${!hasRealModels && !connectorsLoading ? "opacity-65" : ""}`}
    >
      {!hasRealModels && !connectorsLoading && (
        <div className="mb-3 flex flex-wrap items-center justify-between gap-2 rounded-lg border border-amber-500/30 bg-amber-500/10 px-3 py-2 text-[12px] text-amber-200">
          <span>
            No provider connected — connect a provider in Settings → Connectors &amp; MCP to provide
            a model.
          </span>
          {onOpenConnectors && (
            <button
              type="button"
              onClick={onOpenConnectors}
              className="shrink-0 rounded-md border border-amber-400/40 bg-amber-500/20 px-2.5 py-1 text-[11.5px] font-semibold text-amber-100 transition hover:bg-amber-500/30"
            >
              Connect Provider
            </button>
          )}
        </div>
      )}

      {(goalMode || showFreebuffPill || contextTokens > 0) && (
        <div className="mb-2 flex flex-wrap items-center justify-between gap-2 text-[11px]">
          <div className="flex items-center gap-2">
            {goalMode && (
              <span className="inline-flex items-center gap-1.5 rounded-full border border-amber-400/40 bg-amber-500/15 px-2.5 py-0.5 font-medium text-amber-200">
                <CheckeredFlagIcon className="h-3 w-3 text-amber-300" />
                <span>Goal Mode — runs autonomously until complete</span>
              </span>
            )}
          </div>
          <div className="ml-auto flex items-center gap-2">
            {showFreebuffPill && freebuffUsage && (
              <button
                type="button"
                onClick={() => onRefreshUsage?.()}
                title={freebuffTooltip}
                className="inline-flex items-center gap-1.5 rounded-full border border-emerald-500/30 bg-emerald-500/10 px-2.5 py-0.5 font-mono text-[11px] font-medium text-emerald-200 transition hover:bg-emerald-500/20"
              >
                <Clock className="h-3 w-3 shrink-0" />
                <span>
                  Freebuff {freebuffUsage.daily_left_label}
                  {freebuffUsage.daily_limit_hours != null
                    ? `/${freebuffUsage.daily_limit_hours}h`
                    : "h"}{" "}
                  left
                </span>
                {freebuffUsage.active_sessions != null && freebuffUsage.active_sessions > 0 && (
                  <span className="text-sky-300">
                    · {freebuffUsage.active_sessions} active
                    {freebuffUsage.active_mins_left != null
                      ? ` (${freebuffUsage.active_mins_left}m)`
                      : ""}
                  </span>
                )}
                {freebuffUsage.monthly_left_hours != null && (
                  <span className="text-emerald-300/80">
                    · {freebuffUsage.monthly_left_hours}h mo
                  </span>
                )}
              </button>
            )}
            {contextTokens > 0 && (
              <span className="rounded-full border border-[#2D313A] bg-[#191B1F] px-2 py-0.5 font-mono text-[11px] text-[#9AA2B1]">
                {contextTokens.toLocaleString()}
                {maxTokens > 0 ? ` / ${Math.round(maxTokens / 1000)}k` : ""} tok
              </span>
            )}
          </div>
        </div>
      )}

      {showSlashMenu && (
        <div
          role="listbox"
          aria-label="Slash commands"
          style={{ backgroundColor: "#14161c", backdropFilter: "none" }}
          className="absolute bottom-full left-0 right-0 z-50 mb-2 overflow-hidden rounded-xl border border-[#3a404d] shadow-2xl"
        >
          <div className="flex items-center justify-between border-b border-[#2D313A] px-3 py-1.5 text-[11px] text-[#9AA2B1]">
            <span className="inline-flex items-center gap-1.5 font-medium text-[#ECEEF2]">
              <Terminal className="h-3 w-3 text-indigo-300" />
              Slash Commands ({scopeLabel(activeProvider)})
            </span>
            <span>↑↓ navigate · Tab/Enter select · Esc close</span>
          </div>
          <div className="max-h-60 overflow-y-auto py-1">
            {slashMatches.map((item, idx) => {
              const selected = idx === slashIndex;
              return (
                <button
                  key={item.command}
                  type="button"
                  role="option"
                  aria-selected={selected}
                  onMouseDown={(e) => {
                    e.preventDefault();
                    applySlashSelection(item);
                  }}
                  className={`flex w-full items-start justify-between gap-3 px-3 py-2 text-left text-[12.5px] transition ${
                    selected
                      ? "bg-indigo-500/20 text-[#ECEEF2]"
                      : "text-[#ECEEF2] hover:bg-[#262A32]"
                  }`}
                >
                  <div className="flex min-w-0 flex-1 flex-col gap-0.5">
                    <span className="font-mono font-semibold text-indigo-300">
                      {item.usage}
                    </span>
                    <span className="whitespace-normal break-words text-[11.5px] leading-snug text-[#9AA2B1]">
                      {item.description}
                    </span>
                  </div>
                  <span className="mt-0.5 shrink-0 rounded bg-[#262A32] px-1.5 py-0.5 text-[10px] font-medium text-[#9AA2B1]">
                    {scopeLabel(item.scope)}
                  </span>
                </button>
              );
            })}
          </div>
        </div>
      )}

      {showAtMenu && (
        <AtFileMenu
          matches={atMatches}
          selectedIndex={atIndex}
          onSelect={applyAtSelection}
        />
      )}

      {liveVoiceBanner && <div className="mb-2">{liveVoiceBanner}</div>}

      <AttachmentStrip
        attachments={attachments}
        onRemove={(id) => onRemoveAttachment?.(id)}
      />

      <textarea
        ref={textareaRef}
        rows={3}
        disabled={!hasRealModels && !connectorsLoading}
        value={value}
        onChange={(e) => {
          setAtDismissed(false);
          onChange(e.target.value);
        }}
        onPaste={(e) => {
          const items = e.clipboardData?.files;
          if (items && items.length > 0) {
            e.preventDefault();
            void handleFilesSelected(items);
          }
        }}
        onKeyDown={(e) => {
          if (showSlashMenu) {
            if (e.key === "ArrowDown") {
              e.preventDefault();
              setSlashIndex((i) => (i + 1) % slashMatches.length);
              return;
            }
            if (e.key === "ArrowUp") {
              e.preventDefault();
              setSlashIndex((i) => (i - 1 + slashMatches.length) % slashMatches.length);
              return;
            }
            if (e.key === "Escape") {
              e.preventDefault();
              setSlashDismissed(true);
              return;
            }
            if (e.key === "Tab") {
              e.preventDefault();
              const chosen = slashMatches[slashIndex];
              if (chosen) applySlashSelection(chosen);
              return;
            }
            if (e.key === "Enter" && !e.shiftKey) {
              const chosen = slashMatches[slashIndex];
              if (chosen && value.trim().toLowerCase() !== chosen.command) {
                e.preventDefault();
                applySlashSelection(chosen);
                return;
              }
            }
          }
          if (showAtMenu) {
            if (e.key === "ArrowDown") {
              e.preventDefault();
              setAtIndex((i) => (i + 1) % atMatches.length);
              return;
            }
            if (e.key === "ArrowUp") {
              e.preventDefault();
              setAtIndex((i) => (i - 1 + atMatches.length) % atMatches.length);
              return;
            }
            if (e.key === "Escape") {
              e.preventDefault();
              setAtDismissed(true);
              return;
            }
            if (e.key === "Tab" || (e.key === "Enter" && !e.shiftKey)) {
              const chosen = atMatches[atIndex];
              if (chosen) {
                e.preventDefault();
                applyAtSelection(chosen);
                return;
              }
            }
          }
          if (e.key === "Enter" && !e.shiftKey) {
            e.preventDefault();
            if (canSend) onSubmit();
          }
        }}
        placeholder={
          !hasRealModels && !connectorsLoading
            ? "Connect a provider in Settings → Connectors & MCP to provide a model..."
            : goalMode
              ? "Describe the goal to run autonomously until complete… (@ to attach files, paste/drop images)"
              : "Ask DarkHorse to inspect, edit, or build… (/ for commands, @ for files, drop or paste images)"
        }
        className="w-full resize-none bg-transparent text-[14.5px] leading-[1.45] text-[#ECEEF2] outline-none placeholder:text-[#687080] disabled:cursor-not-allowed"
      />

      <input
        ref={fileInputRef}
        type="file"
        multiple
        accept="image/*,.txt,.md,.json,.ts,.tsx,.js,.jsx,.rs,.py,.go,.toml,.yaml,.yml,.html,.css,.sql,.csv,.pdf,.log,*/*"
        className="hidden"
        onChange={(e) => {
          if (e.target.files && e.target.files.length > 0) {
            void handleFilesSelected(e.target.files);
            e.target.value = "";
          }
        }}
      />

      <div className="mt-2.5 flex items-center justify-between gap-2 border-t border-[#2D313A] pt-2.5">
        <div className="flex min-w-0 flex-wrap items-center gap-1.5">
          <button
            type="button"
            onClick={() => fileInputRef.current?.click()}
            title="Upload images or files (or drag-and-drop / paste)"
            className="inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-lg border border-[#2D313A] bg-[#191B1F] text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
          >
            <Paperclip className="h-3.5 w-3.5" />
          </button>

          <AccessControlPicker mode={accessMode} onChange={onAccessModeChange} compact />

          {onToggleHook && (
            <ThreadHooksButton
              hooks={hooks}
              onToggleHook={onToggleHook}
              onRefreshHooks={onRefreshHooks}
              onOpenHooksSettings={onOpenHooksSettings}
              compact
            />
          )}

          {onToggleMcp && (
            <ThreadMcpButton
              mcpServers={mcpServers}
              onToggleMcp={onToggleMcp}
              onRefreshMcp={onRefreshMcp}
              onOpenMcpSettings={onOpenConnectors}
              compact
            />
          )}

          {onToggleGoalMode && (
            <button
              type="button"
              onClick={onToggleGoalMode}
              aria-pressed={goalMode}
              title={
                goalMode
                  ? "Goal Mode active — click to switch back to normal chat"
                  : "Enable Goal Mode (/goal) — run autonomously until fully complete"
              }
              className={`inline-flex items-center gap-1 rounded-lg border px-2 py-1 text-[11.5px] font-medium transition ${
                goalMode
                  ? "border-amber-400/50 bg-amber-500/20 text-amber-200"
                  : "border-[#2D313A] bg-[#191B1F] text-[#9AA2B1] hover:bg-[#262A32] hover:text-[#ECEEF2]"
              }`}
            >
              <CheckeredFlagIcon className="h-3.5 w-3.5 shrink-0" />
              <span>Goal</span>
            </button>
          )}

          {onEnhancePrompt && (
            <button
              type="button"
              disabled={enhancingPrompt || !hasRealModels || !value.trim()}
              onClick={onEnhancePrompt}
              title="Enhance prompt with your selected model"
              className="inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-lg border border-[#2D313A] bg-[#191B1F] text-indigo-300 transition hover:border-indigo-400/40 hover:bg-[#262A32] hover:text-indigo-200 disabled:opacity-40"
            >
              {enhancingPrompt ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <Wand2 className="h-3.5 w-3.5" />
              )}
            </button>
          )}

          {onToggleAutoResponder && (
            <label
              title="Auto-responder: automatically keeps prompting your selected model when a turn finishes"
              className={`inline-flex cursor-pointer select-none items-center gap-1.5 rounded-lg border px-2 py-1 text-[11.5px] font-medium transition ${
                autoResponder
                  ? "border-emerald-500/40 bg-emerald-500/15 text-emerald-200"
                  : "border-[#2D313A] bg-[#191B1F] text-[#9AA2B1] hover:bg-[#262A32] hover:text-[#ECEEF2]"
              }`}
            >
              <input
                type="checkbox"
                checked={autoResponder}
                onChange={(e) => onToggleAutoResponder(e.target.checked)}
                className="h-3 w-3 accent-emerald-400"
              />
              <span>Auto-reply</span>
            </label>
          )}
        </div>

        <div className="flex shrink-0 items-center gap-1.5">
          <div
            role="group"
            aria-label="Execution mode"
            className="inline-flex items-center rounded-lg border border-[#2D313A] bg-[#191B1F] p-0.5 text-[11.5px]"
          >
            {(
              [
                ["chat", "Chat"],
                ["plan", "Plan"],
                ["auto", "Auto"],
              ] as [ComposerMode, string][]
            ).map(([id, label]) => (
              <button
                key={id}
                type="button"
                onClick={() => onModeChange(id)}
                className={`rounded-md px-2 py-0.5 font-medium transition ${
                  mode === id
                    ? "bg-[#262A32] text-[#ECEEF2]"
                    : "text-[#9AA2B1] hover:text-[#ECEEF2]"
                }`}
              >
                {label}
              </button>
            ))}
          </div>

          {!hideModelPicker && (
            <>
              <ModelPicker
                model={effectiveModel}
                availableModels={modelList}
                pendingModel={hasRealModels ? pendingModel : null}
                onSelect={onModelChange}
                placement="top"
                disabled={!hasRealModels}
                favoriteModels={favoriteModels}
                hiddenModels={hiddenModels}
                onToggleFavorite={onToggleFavorite}
                onToggleHidden={onToggleHidden}
                onShowAllModels={onShowAllModels}
              />
              {hasRealModels && onReasoningLevelChange && (
                <ReasoningLevelPicker
                  model={effectiveModel}
                  value={reasoningLevel}
                  onChange={onReasoningLevelChange}
                />
              )}
            </>
          )}

        <div className="flex items-center gap-1.5">
          {onToggleLiveVoice && (
            <button
              type="button"
              onClick={onToggleLiveVoice}
              title={
                liveVoiceActive
                  ? "End Live Voice Call in this chat"
                  : "Talk live with this chat via Sparky (voice dictation + live reply)"
              }
              className={`inline-flex h-7 items-center gap-1 rounded-lg border px-2 text-[11.5px] font-medium transition ${
                liveVoiceActive
                  ? "border-emerald-400/50 bg-emerald-500/20 text-emerald-200 hover:bg-rose-500/25 hover:text-rose-200"
                  : "border-[#2D313A] bg-[#191B1F] text-[#9AA2B1] hover:border-sky-500/45 hover:text-sky-200"
              }`}
            >
              {liveVoiceActive ? (
                <PhoneOff className="h-3.5 w-3.5" />
              ) : (
                <Mic className="h-3.5 w-3.5" />
              )}
              <span>{liveVoiceActive ? "Live" : "Voice"}</span>
            </button>
          )}
          {isStreaming && onStop ? (
            <button
              type="button"
              onClick={onStop}
              title="Stop current turn"
              className="inline-flex h-7 items-center gap-1 rounded-lg border border-rose-500/40 bg-rose-500/15 px-2.5 text-[12px] font-medium text-rose-200 transition hover:bg-rose-500/25"
            >
              <Square className="h-3 w-3" />
              <span>Stop</span>
            </button>
          ) : (
            <button
              type="button"
              disabled={!canSend}
              onClick={onSubmit}
              title={goalMode ? "Start autonomous goal" : "Send"}
              className={`inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-lg transition disabled:opacity-35 ${
                goalMode
                  ? "bg-amber-400 text-[#141518] hover:bg-amber-300"
                  : "bg-[#ECEEF2] text-[#141518] hover:bg-white"
              }`}
            >
              <ArrowUp className="h-4 w-4" />
            </button>
          )}
        </div>
        </div>
      </div>
    </div>
  );
}
