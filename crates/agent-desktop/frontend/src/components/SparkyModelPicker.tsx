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
  "Gemini",
  "Anthropic",
  "OpenAI",
  "Groq",
  "DeepSeek",
  "Meta",
  "xAI",
  "OpenCode",
  "Other",
] as const;

type SparkyProviderGroup = (typeof SPARKY_PROVIDER_ORDER)[number];
type SparkyProviderFilter = "All" | SparkyProviderGroup;

const RECOMMENDED_RE = /haiku|flash|mini|sonnet|deepseek-chat|llama-3\.3-70b|openrouter\/free/i;

function classifySparkyProvider(model: string): SparkyProviderGroup {
  const m = model.trim().toLowerCase();
  if (m.startsWith("opencode/") || m.startsWith("opencode-go/") || m.includes("opencode")) {
    return "OpenCode";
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
  if (m.startsWith("groq/")) {
    return "Groq";
  }
  if (m.includes("gemini") || m.startsWith("google/")) {
    return "Gemini";
  }
  if (m.includes("llama") || m.startsWith("meta/") || m.includes("meta-llama")) {
    return "Meta";
  }
  if (m.includes("grok") || m.startsWith("xai/") || m.startsWith("x-ai/")) {
    return "xAI";
  }
  return "Other";
}

function providerTagClass(provider: SparkyProviderGroup): string {
  switch (provider) {
    case "Anthropic":
      return "border-amber-400/25 bg-amber-500/10 text-amber-200";
    case "OpenAI":
      return "border-emerald-400/25 bg-emerald-500/10 text-emerald-200";
    case "DeepSeek":
      return "border-sky-400/25 bg-sky-500/10 text-sky-200";
    case "Gemini":
      return "border-blue-400/25 bg-blue-500/10 text-blue-200";
    case "Groq":
      return "border-teal-400/25 bg-teal-500/10 text-teal-200";
    case "Meta":
      return "border-indigo-400/25 bg-indigo-500/10 text-indigo-200";
    case "xAI":
      return "border-rose-400/25 bg-rose-500/10 text-rose-200";
    case "OpenCode":
      return "border-violet-400/25 bg-violet-500/10 text-violet-200";
    default:
      return "border-white/[0.1] bg-white/[0.04] text-slate-300";
  }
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
  const [providerFilter, setProviderFilter] = useState<SparkyProviderFilter>("All");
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

  const providerCounts = useMemo(() => {
    const counts = new Map<SparkyProviderGroup, number>();
    for (const m of uniqueModels) {
      const p = classifySparkyProvider(m);
      counts.set(p, (counts.get(p) ?? 0) + 1);
    }
    return SPARKY_PROVIDER_ORDER.map((provider) => ({
      provider,
      count: counts.get(provider) ?? 0,
    })).filter((item) => item.count > 0);
  }, [uniqueModels]);

  const filteredModels = useMemo(() => {
    const q = query.trim().toLowerCase();
    return uniqueModels.filter((m) => {
      const provider = classifySparkyProvider(m);
      if (providerFilter !== "All" && provider !== providerFilter) {
        return false;
      }
      if (!q) return true;
      return (
        m.toLowerCase().includes(q) ||
        provider.toLowerCase().includes(q) ||
        formatModelLabel(m).toLowerCase().includes(q)
      );
    });
  }, [providerFilter, query, uniqueModels]);

  const recommendedModels = useMemo(
    () =>
      providerFilter === "All"
        ? filteredModels.filter((m) => RECOMMENDED_RE.test(m))
        : [],
    [filteredModels, providerFilter],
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
      setProviderFilter("All");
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
        className="inline-flex max-w-[260px] items-center gap-1.5 rounded-md border border-[#2D313A] bg-[#1C1F26] px-2.5 py-1 text-[11.5px] font-medium text-[#ECEEF2] transition hover:border-sky-400/50 hover:bg-[#232732] disabled:cursor-not-allowed disabled:opacity-50"
      >
        <Cpu className="h-3.5 w-3.5 shrink-0 text-sky-400" />
        <span className="truncate">{triggerLabel}</span>
        <ChevronDown
          className={`h-3 w-3 shrink-0 text-[#9AA2B1] transition-transform ${open ? "rotate-180" : ""}`}
        />
      </button>

      {open && !isDisabled && (
        <div
          onKeyDown={handleKeyDown}
          style={{ backgroundColor: "#14161c", backdropFilter: "none" }}
          className={`absolute z-50 w-[340px] max-w-[90vw] overflow-hidden rounded-xl border border-[#3a404d] shadow-2xl ${
            placement === "top" ? "bottom-full mb-1.5" : "top-full mt-1.5"
          } ${align === "right" ? "right-0" : "left-0"}`}
        >
          <div className="space-y-2 border-b border-[#2D313A] p-2.5">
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
                    searchRef.current?.focus();
                  }}
                  title="Clear search"
                  aria-label="Clear search"
                  className="absolute right-2 top-1/2 -translate-y-1/2 rounded p-0.5 text-[#9AA2B1] hover:bg-[#232732] hover:text-[#ECEEF2]"
                >
                  <X className="h-3 w-3" />
                </button>
              )}
            </div>

            {providerCounts.length > 0 && (
              <div
                className="flex flex-wrap items-center gap-1"
                role="tablist"
                aria-label="Filter models by provider"
              >
                <button
                  type="button"
                  role="tab"
                  aria-selected={providerFilter === "All"}
                  onClick={() => {
                    setProviderFilter("All");
                    setHighlighted(0);
                  }}
                  className={`inline-flex items-center gap-1 rounded-full border px-2 py-0.5 text-[10.5px] font-medium transition ${
                    providerFilter === "All"
                      ? "border-sky-400/50 bg-sky-500/20 text-sky-100"
                      : "border-[#2D313A] bg-[#101216] text-[#9AA2B1] hover:border-[#3a404d] hover:text-[#ECEEF2]"
                  }`}
                >
                  <span>All</span>
                  <span className="font-mono text-[9.5px] opacity-75">{uniqueModels.length}</span>
                </button>
                {providerCounts.map(({ provider, count }) => {
                  const selected = providerFilter === provider;
                  return (
                    <button
                      key={provider}
                      type="button"
                      role="tab"
                      aria-selected={selected}
                      onClick={() => {
                        setProviderFilter(provider);
                        setHighlighted(0);
                      }}
                      className={`inline-flex items-center gap-1 rounded-full border px-2 py-0.5 text-[10.5px] font-medium transition ${
                        selected
                          ? "border-sky-400/50 bg-sky-500/20 text-sky-100"
                          : "border-[#2D313A] bg-[#101216] text-[#9AA2B1] hover:border-[#3a404d] hover:text-[#ECEEF2]"
                      }`}
                    >
                      <span>{provider}</span>
                      <span className="font-mono text-[9.5px] opacity-75">{count}</span>
                    </button>
                  );
                })}
              </div>
            )}
          </div>

          <div
            role="listbox"
            aria-label={ariaLabel}
            className="max-h-[380px] overflow-y-auto py-1"
          >
            {flatOptions.length === 0 ? (
              <div className="space-y-2 px-3 py-6 text-center text-[12px] text-[#687080]">
                <div>
                  No models match {query ? `"${query}"` : providerFilter}
                </div>
                {(query || providerFilter !== "All") && (
                  <button
                    type="button"
                    onClick={() => {
                      setQuery("");
                      setProviderFilter("All");
                      setHighlighted(0);
                      searchRef.current?.focus();
                    }}
                    className="rounded-md border border-[#2D313A] bg-[#1C1F26] px-2.5 py-1 text-[11px] font-medium text-[#ECEEF2] transition hover:border-sky-400/40"
                  >
                    Clear filter
                  </button>
                )}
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
                      const provider = classifySparkyProvider(m);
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
                          <span className="flex shrink-0 items-center gap-1.5">
                            <span
                              className={`rounded border px-1.5 py-0.5 text-[9.5px] font-medium ${providerTagClass(provider)}`}
                            >
                              {provider}
                            </span>
                            {isActive && <Check className="h-3.5 w-3.5 text-emerald-400" />}
                          </span>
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
                          <span className="flex shrink-0 items-center gap-1.5">
                            <span
                              className={`rounded border px-1.5 py-0.5 text-[9.5px] font-medium ${providerTagClass(section.provider)}`}
                            >
                              {section.provider}
                            </span>
                            {isActive && <Check className="h-3.5 w-3.5 text-emerald-400" />}
                          </span>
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
            <span className="font-mono">
              {filteredModels.length}/{uniqueModels.length}
            </span>
          </div>
        </div>
      )}
    </div>
  );
}
