import { useEffect, useMemo, useRef, useState } from "react";
import { ArrowUp, Clock, Cpu, Paperclip, Square, Terminal } from "lucide-react";
import {
  detectActiveSlashProvider,
  filterSlashCommands,
  scopeLabel,
  type SlashCommandDef,
} from "../lib/slashCommands";
import type { ConnectorUsageSummary } from "../lib/types";

export type ComposerMode = "chat" | "plan" | "auto";

interface ComposerCardProps {
  value: string;
  onChange: (value: string) => void;
  mode: ComposerMode;
  onModeChange: (mode: ComposerMode) => void;
  model: string;
  availableModels: string[];
  pendingModel: string | null;
  onModelChange: (model: string) => void;
  isStreaming: boolean;
  busy: boolean;
  contextTokens?: number;
  maxTokens?: number;
  freebuffUsage?: ConnectorUsageSummary | null;
  onRefreshUsage?: () => void;
  onSubmit: () => void;
  onStop?: () => void;
  onAttachContext: (fileName: string) => void;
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
  model,
  availableModels,
  pendingModel,
  onModelChange,
  isStreaming,
  busy,
  contextTokens = 0,
  maxTokens = 0,
  freebuffUsage,
  onRefreshUsage,
  onSubmit,
  onStop,
  onAttachContext,
}: ComposerCardProps) {
  const fileInputRef = useRef<HTMLInputElement | null>(null);
  const textareaRef = useRef<HTMLTextAreaElement | null>(null);
  const [slashDismissed, setSlashDismissed] = useState(false);
  const [slashIndex, setSlashIndex] = useState(0);

  const modelList = Array.from(
    new Set([...availableModels, model, pendingModel ?? ""].filter(Boolean)),
  );
  const hasRealModels = modelList.length > 0;
  const hasPendingSwitch = Boolean(pendingModel && pendingModel !== model);
  const canSend = !busy && value.trim().length > 0;
  const activeProvider = useMemo(
    () => detectActiveSlashProvider(pendingModel || model),
    [model, pendingModel],
  );
  const isSlashTyping = useMemo(() => {
    const trimmed = value.trimStart();
    return trimmed.startsWith("/") && !trimmed.includes("\n") && !/\s/.test(trimmed);
  }, [value]);
  const slashMatches = useMemo(
    () => (isSlashTyping && !slashDismissed ? filterSlashCommands(value, activeProvider).slice(0, 8) : []),
    [activeProvider, isSlashTyping, slashDismissed, value],
  );
  const showSlashMenu = slashMatches.length > 0;

  useEffect(() => {
    setSlashIndex(0);
    if (!isSlashTyping) {
      setSlashDismissed(false);
    }
  }, [isSlashTyping, value]);

  const applySlashSelection = (cmd: SlashCommandDef) => {
    const next = cmd.takesArgs ? `${cmd.command} ` : cmd.command;
    onChange(next);
    setSlashDismissed(true);
    textareaRef.current?.focus();
  };

  const showFreebuffPill =
    Boolean(freebuffUsage?.daily_left_label) &&
    (activeProvider === "freebuff" || Boolean(freebuffUsage?.active_sessions));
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
        freebuffUsage.active_sessions != null && freebuffUsage.active_sessions > 0
          ? `Running: ${freebuffUsage.active_sessions} session(s)${freebuffUsage.active_mins_left != null ? ` (${freebuffUsage.active_mins_left}m left)` : ""}`
          : null,
        "Click to refresh usage",
      ]
        .filter(Boolean)
        .join(" · ")
    : "";

  return (
    <div className="relative mx-auto w-full max-w-[780px] rounded-[16px] border border-[#2D313A] bg-[#202329] p-4 transition-colors focus-within:border-[#4B5565]">
      {showSlashMenu && (
        <div
          role="listbox"
          aria-label="Slash commands"
          className="absolute bottom-full left-0 right-0 z-30 mb-2 overflow-hidden rounded-xl border border-[#2D313A] bg-[#191B1F] shadow-2xl"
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
                  className={`flex w-full items-center justify-between gap-3 px-3 py-1.5 text-left text-[12.5px] transition ${
                    selected ? "bg-indigo-500/20 text-[#ECEEF2]" : "text-[#ECEEF2] hover:bg-[#262A32]"
                  }`}
                >
                  <div className="flex min-w-0 items-center gap-2">
                    <span className="shrink-0 font-mono font-semibold text-indigo-300">
                      {item.usage}
                    </span>
                    <span className="truncate text-[#9AA2B1]">{item.description}</span>
                  </div>
                  <span className="shrink-0 rounded bg-[#262A32] px-1.5 py-0.5 text-[10px] font-medium text-[#9AA2B1]">
                    {scopeLabel(item.scope)}
                  </span>
                </button>
              );
            })}
          </div>
        </div>
      )}

      <textarea
        ref={textareaRef}
        rows={3}
        value={value}
        onChange={(e) => onChange(e.target.value)}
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
          if (e.key === "Enter" && !e.shiftKey) {
            e.preventDefault();
            if (canSend) onSubmit();
          }
        }}
        placeholder="Ask DarkHorse to inspect, edit, or build... (type / for slash commands)"
        className="w-full resize-none bg-transparent text-[15px] leading-[1.45] text-[#ECEEF2] outline-none placeholder:text-[#687080]"
      />

      <input
        ref={fileInputRef}
        type="file"
        className="hidden"
        onChange={(e) => {
          const file = e.target.files?.[0];
          if (file) {
            onAttachContext(file.name);
            e.target.value = "";
          }
        }}
      />

      <div className="mt-3 flex flex-wrap items-center justify-between gap-2 border-t border-[#2D313A] pt-3">
        <div className="flex flex-wrap items-center gap-2">
          <div
            title={
              hasPendingSwitch
                ? `Current turn finishes on ${model}. Switches to ${pendingModel} on your next turn.`
                : "Select model (can be changed mid-turn)"
            }
            className="inline-flex items-center gap-1.5 rounded-lg border border-[#2D313A] bg-[#191B1F] px-2 py-1 text-[13px] text-[#ECEEF2]"
          >
            <Cpu className="h-3.5 w-3.5 shrink-0 text-[#9AA2B1]" />
            <select
              aria-label="Model"
              value={hasRealModels ? pendingModel || model : ""}
              disabled={!hasRealModels}
              onChange={(e) => onModelChange(e.target.value)}
              className="bg-transparent pr-1 text-[13px] text-[#ECEEF2] outline-none disabled:opacity-60"
            >
              {hasRealModels ? (
                modelList.map((m) => (
                  <option key={m} value={m} className="bg-[#191B1F] text-[#ECEEF2]">
                    {m}
                  </option>
                ))
              ) : (
                <option value="" disabled className="bg-[#191B1F] text-[#ECEEF2]">
                  Connect a provider in Settings
                </option>
              )}
            </select>
            {hasPendingSwitch && (
              <span className="rounded bg-[#262A32] px-1.5 py-0.5 text-[11px] font-medium text-amber-300">
                Next turn
              </span>
            )}
          </div>

          <div
            role="group"
            aria-label="Execution mode"
            className="inline-flex items-center rounded-lg border border-[#2D313A] bg-[#191B1F] p-0.5 text-[13px]"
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
                className={`rounded-md px-2.5 py-0.5 text-[13px] font-medium transition ${
                  mode === id
                    ? "bg-[#262A32] text-[#ECEEF2]"
                    : "text-[#9AA2B1] hover:text-[#ECEEF2]"
                }`}
              >
                {label}
              </button>
            ))}
          </div>

          <button
            type="button"
            onClick={() => fileInputRef.current?.click()}
            title="Attach file or context"
            className="inline-flex items-center justify-center rounded-lg border border-[#2D313A] bg-[#191B1F] p-1.5 text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
          >
            <Paperclip className="h-4 w-4" />
          </button>

          {showFreebuffPill && freebuffUsage && (
            <button
              type="button"
              onClick={() => onRefreshUsage?.()}
              title={freebuffTooltip}
              className="inline-flex items-center gap-1.5 rounded-lg border border-emerald-500/35 bg-emerald-500/15 px-2.5 py-1 font-mono text-[12px] font-medium text-emerald-200 transition hover:bg-emerald-500/25"
            >
              <Clock className="h-3.5 w-3.5 shrink-0" />
              <span>
                {freebuffUsage.daily_left_label}
                {freebuffUsage.daily_limit_hours != null ? `/${freebuffUsage.daily_limit_hours}h` : "h"} left
              </span>
              {freebuffUsage.monthly_left_hours != null && (
                <span className="text-emerald-300/80">
                  · {freebuffUsage.monthly_left_hours}h mo
                </span>
              )}
            </button>
          )}
        </div>

        <div className="flex items-center gap-2">
          {contextTokens > 0 && (
            <span className="rounded-md border border-[#2D313A] bg-[#191B1F] px-2 py-1 font-mono text-[12px] text-[#9AA2B1]">
              {contextTokens.toLocaleString()}
              {maxTokens > 0 ? ` / ${Math.round(maxTokens / 1000)}k` : ""} tok
            </span>
          )}

          {isStreaming && onStop ? (
            <button
              type="button"
              onClick={onStop}
              title="Stop current turn"
              className="inline-flex h-8 items-center gap-1.5 rounded-lg border border-rose-500/40 bg-rose-500/15 px-3 text-[13px] font-medium text-rose-200 transition hover:bg-rose-500/25"
            >
              <Square className="h-3.5 w-3.5" />
              <span>Stop</span>
            </button>
          ) : (
            <button
              type="button"
              disabled={!canSend}
              onClick={onSubmit}
              title="Send"
              className="inline-flex h-8 w-8 items-center justify-center rounded-lg bg-[#ECEEF2] text-[#141518] transition hover:bg-white disabled:opacity-35"
            >
              <ArrowUp className="h-4 w-4" />
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
