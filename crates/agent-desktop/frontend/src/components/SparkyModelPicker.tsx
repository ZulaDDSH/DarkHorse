import { useEffect, useMemo, useRef, useState } from "react";
import { Check, ChevronDown, Cpu, Search, Sparkles, X } from "lucide-react";

export interface SparkyModelPickerProps {
  model: string;
  availableModels: string[];
  onChange: (model: string) => void;
  placement?: "top" | "bottom";
  align?: "left" | "right";
  ariaLabel?: string;
  disabled?: boolean;
}

const SPARKY_PROVIDER_ORDER = [
  "Anthropic",
  "OpenAI",
  "DeepSeek",
  "Meta",
  "Google / Gemini",
  "xAI",
  "OpenCode / Other",
] as const;

type SparkyProviderGroup = (typeof SPARKY_PROVIDER_ORDER)[number];

const RECOMMENDED_RE = /haiku|flash|mini|sonnet|deepseek-chat/i;

function classifySparkyProvider(model: string): SparkyProviderGroup {
  const m = model.trim().toLowerCase();
  if (m.startsWith("opencode/") || m.startsWith("opencode-go/")) {
    return "OpenCode / Other";
  }
  if (m.includes("claude") || m.includes("anthropic")) {
    return "Anthropic";
  }
  if (
    m.startsWith("gpt") ||
    m.includes("/gpt") ||
    m.startsWith("o1") ||
    m.startsWith("o3") ||
    m.startsWith("o4") ||
    m.includes("codex") ||
    m.includes("openai") ||
    m.includes("open-ai")
  ) {
    return "OpenAI";
  }
  if (m.includes("deepseek")) {
    return "DeepSeek";
  }
  if (m.includes("llama") || m.startsWith("meta/") || m.includes("meta-llama")) {
    return "Meta";
  }
  if (m.includes("gemini") || m.startsWith("google/")) {
    return "Google / Gemini";
  }
  if (m.includes("grok") || m.startsWith("xai/") || m.startsWith("x-ai/")) {
    return "xAI";
  }
  return "OpenCode / Other";
}

function formatModelLabel(model: string): string {
  const trimmed = model.trim();
  if (!trimmed) return "Select model";
  const lastSegment = trimmed.includes("/") ? trimmed.split("/").pop() ?? trimmed : trimmed;
  const withoutDate = lastSegment
    .replace(/[-_](?:19|20)\d{2}[-_]\d{2}[-_]\d{2}$/, "")
    .replace(/[-_]\d{8}$/, "")
    .replace(/[-_]latest$/i, "");
  const words = withoutDate
    .replace(/[-_]+/g, " ")
    .trim()
    .split(/\s+/)
    .filter(Boolean)
    .map((word) => {
      const lower = word.toLowerCase();
      if (lower === "gpt") return "GPT";
      if (lower === "claude") return "Claude";
      if (lower === "openai") return "OpenAI";
      if (lower === "deepseek") return "DeepSeek";
      if (lower === "xai") return "xAI";
      if (lower === "fp8") return "FP8";
      if (/^\d+$/.test(word)) return word;
      return lower.charAt(0).toUpperCase() + lower.slice(1);
    });
  return words.join(" ").replace(/ (\d) (\d)$/, " $1.$2") || trimmed;
}

export function SparkyModelPicker({
  model,
  availableModels,
  onChange,
  placement = "top",
  align = "right",
  ariaLabel = "Sparky model",
  disabled = false,
}: SparkyModelPickerProps) {
  const rootRef = useRef<HTMLDivElement | null>(null);
  const searchRef = useRef<HTMLInputElement | null>(null);
  const itemRefs = useRef<Array<HTMLButtonElement | null>>([]);
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [highlighted, setHighlighted] = useState(0);

  const uniqueModels = useMemo(() => {
    const seen = new Set<string>();
    const list: string[] = [];
    for (const entry of availableModels) {
      const trimmed = entry?.trim();
      if (trimmed && !seen.has(trimmed)) {
        seen.add(trimmed);
        list.push(trimmed);
      }
    }
    return list;
  }, [availableModels]);

  const filteredModels = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return uniqueModels;
    return uniqueModels.filter((m) => {
      const provider = classifySparkyProvider(m);
      return (
        m.toLowerCase().includes(q) ||
        provider.toLowerCase().includes(q) ||
        formatModelLabel(m).toLowerCase().includes(q)
      );
    });
  }, [query, uniqueModels]);

  const recommendedModels = useMemo(
    () => filteredModels.filter((m) => RECOMMENDED_RE.test(m)),
    [filteredModels],
  );

  const groupedSections = useMemo(
    () =>
      SPARKY_PROVIDER_ORDER.map((provider) => ({
        provider,
        models: filteredModels.filter((m) => classifySparkyProvider(m) === provider),
      })).filter((section) => section.models.length > 0),
    [filteredModels],
  );

  const flatOptions = useMemo(() => {
    const out: Array<{ key: string; model: string }> = [];
    for (const m of recommendedModels) {
      out.push({ key: `rec:${m}`, model: m });
    }
    for (const section of groupedSections) {
      for (const m of section.models) {
        out.push({ key: `${section.provider}:${m}`, model: m });
      }
    }
    return out;
  }, [groupedSections, recommendedModels]);

  useEffect(() => {
    if (!open) return;
    const onMouseDown = (ev: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(ev.target as Node)) {
        setOpen(false);
      }
    };
    const onKeyDown = (ev: KeyboardEvent) => {
      if (ev.key === "Escape") {
        setOpen(false);
      }
    };
    document.addEventListener("mousedown", onMouseDown);
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("mousedown", onMouseDown);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, [open]);

  useEffect(() => {
    if (open) {
      setTimeout(() => searchRef.current?.focus(), 0);
    }
  }, [open]);

  useEffect(() => {
    if (open && highlighted >= 0) {
      itemRefs.current[highlighted]?.scrollIntoView({ block: "nearest" });
    }
  }, [highlighted, open]);

  const isDisabled = disabled || uniqueModels.length === 0;
  const activeModel = model || uniqueModels[0] || "";
  const triggerLabel = activeModel ? formatModelLabel(activeModel) : "No model";

  const choose = (next: string) => {
    onChange(next);
    setOpen(false);
  };

  const handleToggle = () => {
    if (isDisabled) return;
    if (!open) {
      setQuery("");
      setHighlighted(0);
    }
    setOpen((prev) => !prev);
  };

  const handleKeyDown = (ev: React.KeyboardEvent) => {
    if (ev.key === "Escape") {
      ev.preventDefault();
      setOpen(false);
      return;
    }
    if (flatOptions.length === 0) return;
    if (ev.key === "ArrowDown") {
      ev.preventDefault();
      setHighlighted((i) => (i + 1) % flatOptions.length);
    } else if (ev.key === "ArrowUp") {
      ev.preventDefault();
      setHighlighted((i) => (i - 1 + flatOptions.length) % flatOptions.length);
    } else if (ev.key === "Enter") {
      ev.preventDefault();
      const target = flatOptions[highlighted];
      if (target) choose(target.model);
    }
  };

  let optionCursor = 0;

  return (
    <div ref={rootRef} className="relative inline-flex">
      <button
        type="button"
        disabled={isDisabled}
        aria-label={ariaLabel}
        aria-haspopup="listbox"
        aria-expanded={open}
        title={activeModel ? `Sparky model: ${activeModel}` : "Select Sparky model"}
        onClick={handleToggle}
        className="inline-flex max-w-[230px] items-center gap-1.5 rounded-md border border-[#2D313A] bg-[#1C1F26] px-2 py-1 text-[11.5px] font-medium text-[#ECEEF2] transition hover:border-sky-400/50 hover:bg-[#232732] disabled:cursor-not-allowed disabled:opacity-50"
      >
        <Cpu className="h-3 w-3 shrink-0 text-sky-400" />
        <span className="truncate">{triggerLabel}</span>
        <ChevronDown
          className={`h-3 w-3 shrink-0 text-[#9AA2B1] transition-transform ${open ? "rotate-180" : ""}`}
        />
      </button>

      {open && !isDisabled && (
        <div
          onKeyDown={handleKeyDown}
          style={{ backgroundColor: "#14161c", backdropFilter: "none" }}
          className={`absolute z-50 w-[320px] max-w-[calc(100vw-2rem)] overflow-hidden rounded-xl border border-[#3a404d] shadow-2xl ${
            placement === "top" ? "bottom-full mb-1.5" : "top-full mt-1.5"
          } ${align === "right" ? "right-0" : "left-0"}`}
        >
          <div className="border-b border-[#2D313A] p-2">
            <div className="relative">
              <Search className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-[#687080]" />
              <input
                ref={searchRef}
                type="text"
                value={query}
                onChange={(ev) => {
                  setQuery(ev.target.value);
                  setHighlighted(0);
                }}
                onKeyDown={handleKeyDown}
                placeholder="Search Sparky models…"
                aria-label="Search Sparky models"
                className="w-full rounded-lg border border-[#2D313A] bg-[#101216] py-1.5 pl-8 pr-7 text-[12px] text-[#ECEEF2] outline-none placeholder:text-[#687080] focus:border-sky-400/60"
              />
              {query && (
                <button
                  type="button"
                  onClick={() => {
                    setQuery("");
                    setHighlighted(0);
                  }}
                  title="Clear search"
                  className="absolute right-2 top-1/2 -translate-y-1/2 rounded p-0.5 text-[#9AA2B1] hover:text-[#ECEEF2]"
                >
                  <X className="h-3 w-3" />
                </button>
              )}
            </div>
          </div>

          <div role="listbox" aria-label={ariaLabel} className="max-h-72 overflow-y-auto py-1">
            {flatOptions.length === 0 ? (
              <div className="px-3 py-5 text-center text-[12px] text-[#687080]">
                No models match "{query}"
              </div>
            ) : (
              <>
                {recommendedModels.length > 0 && (
                  <div className="border-b border-[#2D313A]/70 pb-1">
                    <div className="flex items-center justify-between px-3 pb-1 pt-1.5 text-[10px] font-semibold uppercase tracking-wider text-sky-300">
                      <span className="inline-flex items-center gap-1">
                        <Sparkles className="h-3 w-3" />
                        Recommended for Sparky
                      </span>
                      <span className="font-mono text-[#687080]">{recommendedModels.length}</span>
                    </div>
                    {recommendedModels.map((m) => {
                      const idx = optionCursor++;
                      const isActive = m === activeModel;
                      const isHighlighted = idx === highlighted;
                      return (
                        <button
                          key={`rec:${m}`}
                          ref={(el) => {
                            itemRefs.current[idx] = el;
                          }}
                          type="button"
                          role="option"
                          aria-selected={isActive}
                          onMouseEnter={() => setHighlighted(idx)}
                          onClick={() => choose(m)}
                          className={`flex w-full items-center justify-between gap-2 px-3 py-1.5 text-left transition ${
                            isHighlighted
                              ? "bg-sky-500/20 text-[#ECEEF2]"
                              : "text-[#ECEEF2] hover:bg-[#232732]"
                          }`}
                        >
                          <span className="flex min-w-0 flex-col">
                            <span className="truncate text-[12.5px] font-medium">
                              {formatModelLabel(m)}
                            </span>
                            <span className="truncate font-mono text-[10.5px] text-[#7D8596]">
                              {m}
                            </span>
                          </span>
                          {isActive && <Check className="h-3.5 w-3.5 shrink-0 text-emerald-400" />}
                        </button>
                      );
                    })}
                  </div>
                )}

                {groupedSections.map((section) => (
                  <div key={section.provider}>
                    <div className="flex items-center justify-between px-3 pb-1 pt-2 text-[10px] font-semibold uppercase tracking-wider text-[#687080]">
                      <span>{section.provider}</span>
                      <span className="font-mono">{section.models.length}</span>
                    </div>
                    {section.models.map((m) => {
                      const idx = optionCursor++;
                      const isActive = m === activeModel;
                      const isHighlighted = idx === highlighted;
                      return (
                        <button
                          key={`${section.provider}:${m}`}
                          ref={(el) => {
                            itemRefs.current[idx] = el;
                          }}
                          type="button"
                          role="option"
                          aria-selected={isActive}
                          onMouseEnter={() => setHighlighted(idx)}
                          onClick={() => choose(m)}
                          className={`flex w-full items-center justify-between gap-2 px-3 py-1.5 text-left transition ${
                            isHighlighted
                              ? "bg-sky-500/20 text-[#ECEEF2]"
                              : "text-[#ECEEF2] hover:bg-[#232732]"
                          }`}
                        >
                          <span className="flex min-w-0 flex-col">
                            <span className="truncate text-[12.5px] font-medium">
                              {formatModelLabel(m)}
                            </span>
                            <span className="truncate font-mono text-[10.5px] text-[#7D8596]">
                              {m}
                            </span>
                          </span>
                          {isActive && <Check className="h-3.5 w-3.5 shrink-0 text-emerald-400" />}
                        </button>
                      );
                    })}
                  </div>
                ))}
              </>
            )}
          </div>

          <div className="flex items-center justify-between border-t border-[#2D313A] px-3 py-1.5 text-[10.5px] text-[#687080]">
            <span>↑↓ navigate · Enter select · Esc close</span>
            <span className="font-mono">{uniqueModels.length}</span>
          </div>
        </div>
      )}
    </div>
  );
}
