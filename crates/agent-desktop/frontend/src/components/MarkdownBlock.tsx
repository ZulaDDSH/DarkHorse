import { memo, useMemo, useState, type ReactNode } from "react";
import {
  ArrowRight,
  ArrowUpRight,
  Check,
  ChevronDown,
  ChevronRight,
  Copy,
  FileCode2,
  ListChecks,
  Loader2,
  PlayCircle,
  Sparkles,
  Terminal,
  Wrench,
} from "lucide-react";

import {
  parseRichTranscript,
  type ExtractedCliTool,
  type FileEditBlock,
  type RichTranscriptBlock,
  type TodoEntry,
} from "../lib/cliTranscriptParser";
import { openExternalUrl } from "../lib/tauri";

interface MarkdownBlockProps {
  text: string;
  sourceId?: string;
  onOpenToolsTab?: () => void;
  onSendFollowup?: (prompt: string) => void;
}

interface Segment {
  type: "text" | "code";
  lang?: string;
  content: string;
}

function parseMarkdownSegments(text: string): Segment[] {
  const segments: Segment[] = [];
  const regex = /```([a-zA-Z0-9_+#.-]*)\n([\s\S]*?)```/g;
  let lastIndex = 0;
  let match: RegExpExecArray | null;

  while ((match = regex.exec(text)) !== null) {
    if (match.index > lastIndex) {
      segments.push({ type: "text", content: text.slice(lastIndex, match.index) });
    }
    segments.push({
      type: "code",
      lang: match[1] || "text",
      content: match[2].replace(/\n$/, ""),
    });
    lastIndex = regex.lastIndex;
  }

  if (lastIndex < text.length) {
    segments.push({ type: "text", content: text.slice(lastIndex) });
  }
  return segments;
}

const CodeFence = memo(function CodeFence({ lang, content }: { lang: string; content: string }) {
  const [copied, setCopied] = useState(false);

  const handleCopy = async () => {
    try {
      await navigator.clipboard.writeText(content);
      setCopied(true);
      setTimeout(() => setCopied(false), 1600);
    } catch {
      return;
    }
  };

  return (
    <div className="my-2.5 overflow-hidden rounded-xl border border-[#2D313A] bg-[#111318] shadow-sm">
      <div className="flex items-center justify-between border-b border-[#2D313A] bg-[#181B22] px-3.5 py-1.5 text-[11.5px] text-[#9AA2B1]">
        <span className="rounded bg-[#232732] px-1.5 py-0.5 font-mono text-[10.5px] uppercase tracking-wider text-sky-300">
          {lang}
        </span>
        <button
          type="button"
          onClick={handleCopy}
          className="inline-flex items-center gap-1 rounded-md px-2 py-0.5 text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
        >
          {copied ? (
            <Check className="h-3.5 w-3.5 text-emerald-400" />
          ) : (
            <Copy className="h-3.5 w-3.5" />
          )}
          <span>{copied ? "Copied" : "Copy"}</span>
        </button>
      </div>
      <pre className="overflow-x-auto p-3.5 font-mono text-[12.5px] leading-[1.6] text-[#E6EAF2]">
        <code>{content}</code>
      </pre>
    </div>
  );
});

function renderInline(line: string): ReactNode[] {
  const tokenRe =
    /(`[^`]+`|\*\*[^*]+\*\*|~~[^~]+~~|\[[^\]]+\]\(https?:\/\/[^)\s]+\)|https?:\/\/[^\s<>()]+|\*[^*\s][^*]*\*)/g;
  const nodes: ReactNode[] = [];
  let lastIndex = 0;
  let match: RegExpExecArray | null;
  let key = 0;

  while ((match = tokenRe.exec(line)) !== null) {
    if (match.index > lastIndex) {
      nodes.push(<span key={key++}>{line.slice(lastIndex, match.index)}</span>);
    }
    const token = match[0];
    if (token.startsWith("`") && token.endsWith("`") && token.length > 2) {
      nodes.push(
        <code
          key={key++}
          className="rounded-md border border-white/[0.08] bg-[#222630] px-1.5 py-[1px] font-mono text-[12px] text-sky-200"
        >
          {token.slice(1, -1)}
        </code>,
      );
    } else if (token.startsWith("**") && token.endsWith("**") && token.length > 4) {
      nodes.push(
        <strong key={key++} className="font-semibold text-[#F4F6FA]">
          {token.slice(2, -2)}
        </strong>,
      );
    } else if (token.startsWith("~~") && token.endsWith("~~") && token.length > 4) {
      nodes.push(
        <del key={key++} className="text-[#8B93A3] line-through">
          {token.slice(2, -2)}
        </del>,
      );
    } else if (token.startsWith("[")) {
      const linkMatch = token.match(/^\[([^\]]+)\]\((https?:\/\/[^)\s]+)\)$/);
      if (linkMatch) {
        const href = linkMatch[2];
        nodes.push(
          <a
            key={key++}
            href={href}
            target="_blank"
            rel="noreferrer"
            onClick={(e) => {
              e.preventDefault();
              void openExternalUrl(href);
            }}
            className="inline-flex cursor-pointer items-center gap-0.5 text-sky-400 underline decoration-sky-400/40 underline-offset-2 transition hover:text-sky-300 hover:decoration-sky-300"
          >
            <span>{linkMatch[1]}</span>
            <ArrowUpRight className="inline h-3 w-3 shrink-0 opacity-75" />
          </a>,
        );
      } else {
        nodes.push(<span key={key++}>{token}</span>);
      }
    } else if (token.startsWith("http://") || token.startsWith("https://")) {
      const cleaned = token.replace(/[.,;:!?]+$/, "");
      const trailing = token.slice(cleaned.length);
      nodes.push(
        <a
          key={key++}
          href={cleaned}
          target="_blank"
          rel="noreferrer"
          onClick={(e) => {
            e.preventDefault();
            void openExternalUrl(cleaned);
          }}
          className="inline-flex cursor-pointer items-center gap-0.5 break-all text-sky-400 underline decoration-sky-400/40 underline-offset-2 transition hover:text-sky-300 hover:decoration-sky-300"
        >
          <span>{cleaned}</span>
          <ArrowUpRight className="inline h-3 w-3 shrink-0 opacity-75" />
        </a>,
      );
      if (trailing) {
        nodes.push(<span key={key++}>{trailing}</span>);
      }
    } else if (token.startsWith("*") && token.endsWith("*") && token.length > 2) {
      nodes.push(
        <em key={key++} className="italic text-[#D8DDE8]">
          {token.slice(1, -1)}
        </em>,
      );
    } else {
      nodes.push(<span key={key++}>{token}</span>);
    }
    lastIndex = tokenRe.lastIndex;
  }

  if (lastIndex < line.length) {
    nodes.push(<span key={key++}>{line.slice(lastIndex)}</span>);
  }
  return nodes;
}

function TodoListCard({ title, items }: { title: string; items: TodoEntry[] }) {
  const doneCount = items.filter((t) => t.status === "done").length;
  const pct = items.length > 0 ? Math.round((doneCount / items.length) * 100) : 0;

  return (
    <div className="my-2.5 overflow-hidden rounded-xl border border-[#2C3140] bg-gradient-to-b from-[#191D27] to-[#141720] shadow-sm">
      <div className="flex items-center justify-between gap-3 border-b border-white/[0.06] px-3.5 py-2">
        <div className="flex items-center gap-2">
          <ListChecks className="h-4 w-4 text-indigo-400" />
          <span className="text-[12.5px] font-semibold tracking-wide text-[#ECEEF2]">{title}</span>
        </div>
        <div className="flex items-center gap-2.5">
          <span className="rounded-full border border-white/[0.08] bg-[#101218] px-2 py-0.5 font-mono text-[11px] text-[#A4ACBC]">
            {doneCount}/{items.length} done
          </span>
          <div className="h-1.5 w-16 overflow-hidden rounded-full bg-[#242936]">
            <div
              className="h-full rounded-full bg-gradient-to-r from-indigo-400 to-emerald-400 transition-all duration-300"
              style={{ width: `${pct}%` }}
            />
          </div>
        </div>
      </div>
      <ul className="divide-y divide-white/[0.04] px-2 py-1">
        {items.map((item, idx) => {
          const isDone = item.status === "done";
          const isActive = item.status === "in_progress";
          return (
            <li
              key={idx}
              className="flex items-start gap-2.5 rounded-lg px-2 py-1.5 text-[13.5px] leading-snug transition hover:bg-white/[0.025]"
            >
              {isDone ? (
                <span className="mt-0.5 flex h-4 w-4 shrink-0 items-center justify-center rounded-md border border-emerald-400/50 bg-emerald-500/20 text-emerald-300">
                  <Check className="h-3 w-3 stroke-[2.5]" />
                </span>
              ) : isActive ? (
                <span className="mt-0.5 flex h-4 w-4 shrink-0 items-center justify-center rounded-md border border-sky-400/50 bg-sky-500/15 text-sky-300">
                  <Loader2 className="h-2.5 w-2.5 animate-spin" />
                </span>
              ) : (
                <span className="mt-0.5 h-4 w-4 shrink-0 rounded-md border border-[#434B5E] bg-[#11141B]" />
              )}
              <span
                className={
                  isDone
                    ? "text-[#8A92A3] line-through decoration-[#596173]"
                    : isActive
                      ? "font-medium text-sky-200"
                      : "text-[#E6EAF2]"
                }
              >
                {renderInline(item.text)}
              </span>
            </li>
          );
        })}
      </ul>
    </div>
  );
}

function ThinkingAccordion({ content }: { content: string }) {
  const [open, setOpen] = useState(false);
  const preview = content.replace(/\s+/g, " ").trim();
  const shortPreview = preview.length > 90 ? `${preview.slice(0, 87)}…` : preview;

  return (
    <div className="my-2 overflow-hidden rounded-xl border border-indigo-400/20 bg-[#151822]">
      <button
        type="button"
        onClick={() => setOpen((v) => !v)}
        className="flex w-full items-center gap-2 px-3 py-1.5 text-left text-[12px] text-[#A2AAC0] transition hover:bg-white/[0.03] hover:text-[#ECEEF2]"
      >
        {open ? (
          <ChevronDown className="h-3.5 w-3.5 shrink-0 text-indigo-300" />
        ) : (
          <ChevronRight className="h-3.5 w-3.5 shrink-0 text-indigo-300" />
        )}
        <Sparkles className="h-3.5 w-3.5 shrink-0 text-indigo-400" />
        <span className="font-medium text-indigo-200">Thinking</span>
        {!open && (
          <span className="min-w-0 flex-1 truncate text-[11.5px] text-[#788095]">
            {shortPreview}
          </span>
        )}
      </button>
      {open && (
        <div className="border-t border-white/[0.06] bg-[#11131B] px-3.5 py-2.5 text-[12.5px] leading-relaxed text-[#A8B0C2] whitespace-pre-wrap">
          {content}
        </div>
      )}
    </div>
  );
}

function ToolGroupBar({
  tools,
  onOpenToolsTab,
}: {
  tools: ExtractedCliTool[];
  onOpenToolsTab?: () => void;
}) {
  const [expanded, setExpanded] = useState(false);
  const summaryCounts = useMemo(() => {
    const counts = new Map<string, number>();
    for (const t of tools) {
      counts.set(t.toolName, (counts.get(t.toolName) ?? 0) + 1);
    }
    return Array.from(counts.entries());
  }, [tools]);

  const runningCount = tools.filter((t) => t.status === "running").length;

  return (
    <div className="my-2 overflow-hidden rounded-xl border border-[#2A303D] bg-[#151820]">
      <div className="flex flex-wrap items-center justify-between gap-2 px-3 py-1.5">
        <button
          type="button"
          onClick={() => setExpanded((v) => !v)}
          className="flex min-w-0 flex-1 items-center gap-2 text-left text-[12px] text-[#B8C0D0] transition hover:text-[#ECEEF2]"
        >
          {expanded ? (
            <ChevronDown className="h-3.5 w-3.5 shrink-0 text-[#7E879A]" />
          ) : (
            <ChevronRight className="h-3.5 w-3.5 shrink-0 text-[#7E879A]" />
          )}
          <Wrench className="h-3.5 w-3.5 shrink-0 text-sky-400" />
          <span className="font-medium text-[#E5E9F2]">
            {tools.length === 1
              ? `${tools[0].toolName}: ${tools[0].summary}`
              : `Ran ${tools.length} tools & commands`}
          </span>
          {tools.length > 1 && (
            <span className="flex flex-wrap items-center gap-1">
              {summaryCounts.slice(0, 4).map(([name, count]) => (
                <span
                  key={name}
                  className="rounded border border-white/[0.07] bg-[#1D222D] px-1.5 py-[1px] font-mono text-[10.5px] text-[#9AA4B8]"
                >
                  {name}
                  {count > 1 ? ` ×${count}` : ""}
                </span>
              ))}
            </span>
          )}
          {runningCount > 0 && (
            <span className="inline-flex items-center gap-1 rounded-full bg-sky-500/15 px-1.5 py-0.5 text-[10px] font-medium text-sky-300">
              <Loader2 className="h-2.5 w-2.5 animate-spin" />
              running
            </span>
          )}
        </button>
        {onOpenToolsTab && (
          <button
            type="button"
            onClick={onOpenToolsTab}
            className="inline-flex shrink-0 items-center gap-1 rounded-md border border-sky-400/25 bg-sky-500/10 px-2 py-0.5 text-[11px] font-medium text-sky-300 transition hover:bg-sky-500/20 hover:text-sky-200"
          >
            <span>Tools</span>
            <ArrowUpRight className="h-3 w-3" />
          </button>
        )}
      </div>

      {expanded && (
        <div className="divide-y divide-white/[0.05] border-t border-white/[0.06] bg-[#101319]">
          {tools.map((tool) => (
            <div key={tool.id} className="px-3 py-2 text-[12px]">
              <div className="flex items-center gap-2">
                <Terminal className="h-3 w-3 shrink-0 text-sky-400" />
                <span className="font-mono text-[11px] font-semibold text-sky-300">
                  {tool.toolName}
                </span>
                <span className="min-w-0 flex-1 truncate font-mono text-[11.5px] text-[#CFD6E4]">
                  {tool.commandOrArgs || tool.summary}
                </span>
                <span
                  className={`rounded px-1.5 py-0.5 font-mono text-[10px] ${
                    tool.status === "failed"
                      ? "bg-rose-500/15 text-rose-300"
                      : tool.status === "running"
                        ? "bg-sky-500/15 text-sky-300"
                        : "bg-emerald-500/15 text-emerald-300"
                  }`}
                >
                  {tool.status}
                </span>
              </div>
              {tool.output && (
                <pre className="mt-1.5 max-h-36 overflow-auto rounded-lg border border-white/[0.05] bg-[#0B0D12] p-2 font-mono text-[11px] leading-relaxed text-[#9AA2B1]">
                  {tool.output}
                </pre>
              )}
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

function isTableSeparator(line: string): boolean {
  const t = line.trim();
  return t.includes("|") && /^\|?[\s:|-]+\|?$/.test(t) && t.includes("-");
}

function splitTableRow(line: string): string[] {
  return line
    .trim()
    .replace(/^\|/, "")
    .replace(/\|$/, "")
    .split("|")
    .map((cell) => cell.trim());
}

function isBlockStartLine(trimmed: string): boolean {
  return (
    trimmed === "" ||
    /^(?:-{3,}|\*{3,}|_{3,})$/.test(trimmed) ||
    /^#{1,4}\s+/.test(trimmed) ||
    trimmed.startsWith("> ") ||
    trimmed.startsWith("- ") ||
    trimmed.startsWith("* ") ||
    trimmed.startsWith("• ") ||
    /^\d+\.\s+/.test(trimmed)
  );
}

function normalizeSoftWrappedText(lines: string[]): string {
  return lines
    .map((l) => l.trim())
    .join(" ")
    .replace(/\s{2,}/g, " ")
    .replace(/\s+([,.;:!?])/g, "$1")
    .trim();
}

function isStandaloneSectionTitle(trimmed: string, prevBlank: boolean, nextLine: string | undefined): boolean {
  if (!prevBlank || trimmed.length < 3 || trimmed.length > 52) return false;
  if (/[.!?;,]$/.test(trimmed)) return false;
  if (!/^[A-Z]/.test(trimmed)) return false;
  if (nextLine === undefined) return false;
  const nt = nextLine.trim();
  return nt === "" || nt.startsWith("- ") || nt.startsWith("* ") || nt.startsWith("• ") || /^\d+\.\s+/.test(nt);
}

function renderMarkdownTextBlock(content: string, keyPrefix: string): ReactNode[] {
  const lines = content.split("\n");
  const out: ReactNode[] = [];
  let i = 0;

  while (i < lines.length) {
    const line = lines[i];
    const trimmed = line.trim();
    const prevBlank = i === 0 || lines[i - 1].trim() === "";

    if (trimmed === "") {
      i += 1;
      continue;
    }

    if (/^(?:-{3,}|\*{3,}|_{3,})$/.test(trimmed)) {
      out.push(<hr key={`${keyPrefix}-hr-${i}`} className="my-3.5 border-white/[0.08]" />);
      i += 1;
      continue;
    }

    if (trimmed.includes("|") && i + 1 < lines.length && isTableSeparator(lines[i + 1])) {
      const headers = splitTableRow(trimmed);
      const rows: string[][] = [];
      i += 2;
      while (i < lines.length && lines[i].trim().includes("|") && lines[i].trim() !== "") {
        rows.push(splitTableRow(lines[i]));
        i += 1;
      }
      out.push(
        <div
          key={`${keyPrefix}-tbl-${i}`}
          className="my-3 overflow-x-auto rounded-xl border border-[#2D313A] bg-[#13161E]"
        >
          <table className="w-full border-collapse text-left text-[13px]">
            <thead>
              <tr className="border-b border-[#2D313A] bg-[#1A1E28]">
                {headers.map((h, hIdx) => (
                  <th key={hIdx} className="px-3 py-2 font-semibold text-[#ECEEF2]">
                    {renderInline(h)}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody className="divide-y divide-white/[0.05]">
              {rows.map((row, rIdx) => (
                <tr key={rIdx} className={rIdx % 2 === 1 ? "bg-white/[0.015]" : undefined}>
                  {headers.map((_, cIdx) => (
                    <td key={cIdx} className="px-3 py-2 text-[#D5DCE8]">
                      {renderInline(row[cIdx] ?? "")}
                    </td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </div>,
      );
      continue;
    }

    if (trimmed.startsWith("> ")) {
      const quoteLines: string[] = [];
      while (i < lines.length && lines[i].trim().startsWith("> ")) {
        quoteLines.push(lines[i].trim().slice(2));
        i += 1;
      }
      out.push(
        <blockquote
          key={`${keyPrefix}-bq-${i}`}
          className="my-2.5 rounded-r-lg border-l-2 border-indigo-400/60 bg-indigo-500/[0.06] px-3.5 py-2 text-[13.5px] leading-[1.65] text-[#C8D0E0]"
        >
          <p>{renderInline(normalizeSoftWrappedText(quoteLines))}</p>
        </blockquote>,
      );
      continue;
    }

    if (trimmed.startsWith("#### ")) {
      out.push(
        <h5
          key={`${keyPrefix}-h4-${i}`}
          className="pt-2.5 text-[13.5px] font-semibold text-[#DDE3F0]"
        >
          {renderInline(trimmed.slice(5))}
        </h5>,
      );
      i += 1;
      continue;
    }
    if (trimmed.startsWith("### ")) {
      out.push(
        <h4
          key={`${keyPrefix}-h3-${i}`}
          className="pt-3 text-[15px] font-semibold tracking-tight text-[#F0F3F9]"
        >
          {renderInline(trimmed.slice(4))}
        </h4>,
      );
      i += 1;
      continue;
    }
    if (trimmed.startsWith("## ")) {
      out.push(
        <h3
          key={`${keyPrefix}-h2-${i}`}
          className="mt-3.5 border-b border-white/[0.07] pb-1.5 text-[16.5px] font-semibold tracking-tight text-[#F5F7FB]"
        >
          {renderInline(trimmed.slice(3))}
        </h3>,
      );
      i += 1;
      continue;
    }
    if (trimmed.startsWith("# ")) {
      out.push(
        <h2
          key={`${keyPrefix}-h1-${i}`}
          className="mt-4 border-b border-white/[0.09] pb-1.5 text-[18.5px] font-bold tracking-tight text-white"
        >
          {renderInline(trimmed.slice(2))}
        </h2>,
      );
      i += 1;
      continue;
    }

    const orderedMatch = trimmed.match(/^(\d+)\.\s+(.+)$/);
    if (orderedMatch) {
      const startIdx = i;
      const num = orderedMatch[1];
      const itemLines = [orderedMatch[2]];
      i += 1;
      while (i < lines.length && !isBlockStartLine(lines[i].trim())) {
        itemLines.push(lines[i].trim());
        i += 1;
      }
      out.push(
        <div key={`${keyPrefix}-ol-${startIdx}`} className="flex items-start gap-2.5 py-0.5 pl-1">
          <span className="mt-[3px] min-w-[20px] rounded bg-[#232836] px-1 py-[1px] text-center font-mono text-[11px] font-semibold text-indigo-300">
            {num}
          </span>
          <span className="min-w-0 flex-1 leading-[1.65] text-[#E6EAF2]">
            {renderInline(normalizeSoftWrappedText(itemLines))}
          </span>
        </div>,
      );
      continue;
    }

    if (trimmed.startsWith("- ") || trimmed.startsWith("* ") || trimmed.startsWith("• ")) {
      const startIdx = i;
      const itemLines = [trimmed.slice(2)];
      i += 1;
      while (i < lines.length && !isBlockStartLine(lines[i].trim())) {
        itemLines.push(lines[i].trim());
        i += 1;
      }
      out.push(
        <div key={`${keyPrefix}-ul-${startIdx}`} className="flex items-start gap-2.5 py-0.5 pl-2">
          <span className="mt-[9px] h-1.5 w-1.5 shrink-0 rounded-full bg-indigo-400/80" />
          <span className="min-w-0 flex-1 leading-[1.65] text-[#E6EAF2]">
            {renderInline(normalizeSoftWrappedText(itemLines))}
          </span>
        </div>,
      );
      continue;
    }

    if (isStandaloneSectionTitle(trimmed, prevBlank, lines[i + 1])) {
      out.push(
        <h4
          key={`${keyPrefix}-sec-${i}`}
          className="mt-3.5 border-b border-white/[0.06] pb-1 text-[14.5px] font-semibold tracking-tight text-[#F2F5FC]"
        >
          {renderInline(trimmed.replace(/:$/, ""))}
        </h4>,
      );
      i += 1;
      continue;
    }

    const startIdx = i;
    const paraLines = [trimmed];
    i += 1;
    while (i < lines.length) {
      const nextTrimmed = lines[i].trim();
      if (
        isBlockStartLine(nextTrimmed) ||
        (nextTrimmed.includes("|") && i + 1 < lines.length && isTableSeparator(lines[i + 1]))
      ) {
        break;
      }
      paraLines.push(nextTrimmed);
      i += 1;
    }
    out.push(
      <p key={`${keyPrefix}-p-${startIdx}`} className="my-1.5 leading-[1.68] text-[#E4E8F0]">
        {renderInline(normalizeSoftWrappedText(paraLines))}
      </p>,
    );
  }

  return out;
}

function FileEditCard({
  edit,
  onOpenToolsTab,
}: {
  edit: FileEditBlock;
  onOpenToolsTab?: () => void;
}) {
  const [expanded, setExpanded] = useState(false);

  return (
    <div className="my-2 overflow-hidden rounded-xl border border-emerald-500/20 bg-[#141820]">
      <div className="flex flex-wrap items-center justify-between gap-2 px-3 py-1.5">
        <button
          type="button"
          onClick={() => setExpanded((v) => !v)}
          className="flex min-w-0 flex-1 items-center gap-2 text-left text-[12px] text-[#D8E0EE] transition hover:text-white"
        >
          {expanded ? (
            <ChevronDown className="h-3.5 w-3.5 shrink-0 text-[#7E879A]" />
          ) : (
            <ChevronRight className="h-3.5 w-3.5 shrink-0 text-[#7E879A]" />
          )}
          <FileCode2 className="h-3.5 w-3.5 shrink-0 text-emerald-400" />
          <span className="font-mono text-[11px] font-semibold uppercase tracking-wide text-emerald-300">
            {edit.toolName}
          </span>
          <span className="min-w-0 flex-1 truncate font-mono text-[12px] text-[#E6EAF2]">
            {edit.filePath}
          </span>
          <span className="flex shrink-0 items-center gap-1.5 font-mono text-[11px]">
            {edit.added > 0 && (
              <span className="rounded bg-emerald-500/15 px-1.5 py-[1px] text-emerald-300">
                +{edit.added}
              </span>
            )}
            {edit.removed > 0 && (
              <span className="rounded bg-rose-500/15 px-1.5 py-[1px] text-rose-300">
                -{edit.removed}
              </span>
            )}
          </span>
        </button>
        {onOpenToolsTab && (
          <button
            type="button"
            onClick={onOpenToolsTab}
            className="inline-flex shrink-0 items-center gap-1 rounded-md border border-emerald-400/25 bg-emerald-500/10 px-2 py-0.5 text-[11px] font-medium text-emerald-300 transition hover:bg-emerald-500/20 hover:text-emerald-200"
          >
            <span>Tools</span>
            <ArrowUpRight className="h-3 w-3" />
          </button>
        )}
      </div>

      {expanded && (
        <div className="max-h-72 overflow-auto border-t border-white/[0.06] bg-[#0C0F14] font-mono text-[11.5px] leading-[1.55]">
          {edit.diff.split("\n").map((line, idx) => {
            const trimmed = line.trimStart();
            const isAdd = trimmed.startsWith("+");
            const isDel = trimmed.startsWith("-");
            const isHunk = trimmed.startsWith("@@");
            return (
              <div
                key={idx}
                className={`whitespace-pre-wrap px-3 py-[1px] ${
                  isAdd
                    ? "bg-emerald-500/12 text-emerald-200"
                    : isDel
                      ? "bg-rose-500/12 text-rose-200"
                      : isHunk
                        ? "bg-sky-500/10 text-sky-300"
                        : "text-[#B4BCCB]"
                }`}
              >
                {line}
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}

function findFollowupContextSnippet(label: string, answerText: string): string | null {
  const words = label
    .toLowerCase()
    .split(/[^a-z0-9]+/)
    .filter((w) => w.length >= 3);
  if (words.length === 0 || !answerText.trim()) return null;

  const candidates = answerText
    .split(/\n+/)
    .map((l) => l.replace(/^[-*•\d.]+\s*/, "").trim())
    .filter((l) => l.length >= 24 && l.length <= 260);

  let bestLine: string | null = null;
  let bestScore = 0;
  for (const line of candidates) {
    const lower = line.toLowerCase();
    let score = 0;
    for (const w of words) {
      if (lower.includes(w)) score += 1;
    }
    if (score > bestScore) {
      bestScore = score;
      bestLine = line;
    }
  }
  if (!bestLine || bestScore === 0) return null;
  const clean = bestLine.replace(/\s{2,}/g, " ").trim();
  return clean.length > 140 ? `${clean.slice(0, 137)}…` : clean;
}

function FollowupsCard({
  title,
  items,
  answerContext,
  onSendFollowup,
}: {
  title: string;
  items: string[];
  answerContext?: string;
  onSendFollowup?: (prompt: string) => void;
}) {
  const [sentIndex, setSentIndex] = useState<number | "all" | null>(null);

  const handleClickOne = (item: string, idx: number) => {
    if (!onSendFollowup) return;
    setSentIndex(idx);
    onSendFollowup(
      `Follow up on: ${item} — implement and verify this based on your previous summary.`,
    );
  };

  const handleDoAll = () => {
    if (!onSendFollowup || items.length === 0) return;
    setSentIndex("all");
    const combined = `Please complete all of these suggested follow-ups based on your previous summary and verify each change:\n${items
      .map((item, idx) => `${idx + 1}. ${item}`)
      .join("\n")}`;
    onSendFollowup(combined);
  };

  return (
    <div className="my-3 overflow-hidden rounded-xl border border-indigo-400/25 bg-gradient-to-b from-[#1A1E2B] to-[#141722] shadow-sm">
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-white/[0.07] px-3.5 py-2">
        <div className="flex items-center gap-2">
          <Sparkles className="h-3.5 w-3.5 text-indigo-400" />
          <span className="text-[12.5px] font-semibold tracking-wide text-[#EEF1F8]">{title}</span>
          <span className="rounded-full border border-white/[0.08] bg-[#10131C] px-1.5 py-[1px] font-mono text-[10.5px] text-[#9AA4B8]">
            {items.length}
          </span>
        </div>
        {onSendFollowup && items.length > 1 && (
          <button
            type="button"
            onClick={handleDoAll}
            disabled={sentIndex !== null}
            className="inline-flex items-center gap-1.5 rounded-lg border border-indigo-400/40 bg-indigo-500/20 px-2.5 py-1 text-[11.5px] font-semibold text-indigo-100 transition hover:bg-indigo-500/30 disabled:cursor-not-allowed disabled:opacity-50"
          >
            <PlayCircle className="h-3.5 w-3.5 text-indigo-300" />
            <span>{sentIndex === "all" ? "Running all…" : `Do all (${items.length})`}</span>
          </button>
        )}
      </div>
      <div className="flex flex-col gap-1.5 p-2.5">
        {items.map((item, idx) => {
          const isSent = sentIndex === idx || sentIndex === "all";
          const splitMatch = item.match(/^([^:—–-]{2,48})\s*(?:—|–|:|\s-\s)\s*(.+)$/);
          const label = splitMatch ? splitMatch[1].trim() : item;
          const detail =
            (splitMatch ? splitMatch[2].trim() : null) ??
            findFollowupContextSnippet(label, answerContext ?? "") ??
            "Click Run to have the assistant implement and verify this follow-up.";
          return (
            <button
              key={idx}
              type="button"
              disabled={!onSendFollowup || sentIndex !== null}
              onClick={() => handleClickOne(item, idx)}
              title={`Click to ask the assistant to complete: ${item}`}
              className="group flex w-full items-center justify-between gap-2 rounded-lg border border-white/[0.06] bg-[#11141E] px-3 py-2 text-left text-[13px] text-[#E3E8F2] transition hover:border-indigo-400/40 hover:bg-indigo-500/10 hover:text-white disabled:cursor-default disabled:opacity-65"
            >
              <span className="flex min-w-0 flex-1 items-start gap-2">
                <ArrowRight className="mt-0.5 h-3.5 w-3.5 shrink-0 text-indigo-400 transition group-hover:translate-x-0.5" />
                <span className="min-w-0 flex-1">
                  <span className="block font-medium text-[#EEF1F8]">{renderInline(label)}</span>
                  {detail && (
                    <span className="mt-0.5 block text-[11.5px] leading-snug text-[#9AA4B8]">
                      {renderInline(detail)}
                    </span>
                  )}
                </span>
              </span>
              {onSendFollowup && (
                <span className="shrink-0 rounded-md border border-white/[0.08] bg-[#1A1F2E] px-2 py-0.5 text-[10.5px] font-medium text-[#9DA7BC] transition group-hover:border-indigo-400/40 group-hover:text-indigo-200">
                  {isSent ? "Sent" : "Run"}
                </span>
              )}
            </button>
          );
        })}
      </div>
    </div>
  );
}

function renderSingleBlock(
  block: RichTranscriptBlock,
  key: string,
  answerContext: string,
  onOpenToolsTab?: () => void,
  onSendFollowup?: (prompt: string) => void,
) {
  if (block.type === "thinking") {
    return <ThinkingAccordion key={key} content={block.content} />;
  }
  if (block.type === "todo_list") {
    return <TodoListCard key={key} title={block.title} items={block.items} />;
  }
  if (block.type === "file_edit") {
    return <FileEditCard key={key} edit={block.edit} onOpenToolsTab={onOpenToolsTab} />;
  }
  if (block.type === "followups") {
    return (
      <FollowupsCard
        key={key}
        title={block.title}
        items={block.items}
        answerContext={answerContext}
        onSendFollowup={onSendFollowup}
      />
    );
  }
  if (block.type === "tool_group") {
    return <ToolGroupBar key={key} tools={block.tools} onOpenToolsTab={onOpenToolsTab} />;
  }
  const segments = parseMarkdownSegments(block.content);
  return (
    <div key={key} className="space-y-1">
      {segments.map((seg, sIdx) =>
        seg.type === "code" ? (
          <CodeFence key={`${key}-c-${sIdx}`} lang={seg.lang ?? "text"} content={seg.content} />
        ) : (
          <div key={`${key}-t-${sIdx}`} className="space-y-1">
            {renderMarkdownTextBlock(seg.content, `${key}-${sIdx}`)}
          </div>
        ),
      )}
    </div>
  );
}

function summarizeWorkActions(tools: ExtractedCliTool[], editCount: number): string {
  const actions: string[] = [];
  if (tools.some((t) => /^(?:Shell|Run|Terminal)$/i.test(t.toolName))) {
    actions.push("Ran commands");
  }
  if (tools.some((t) => /^(?:Read|Glob|List|List Directories|Search|Code Search|Find|Find Files|Grep)$/i.test(t.toolName))) {
    actions.push(actions.length > 0 ? "read files" : "Read files");
  }
  if (editCount > 0 || tools.some((t) => /^(?:Edit|Write|Patch|Str Replace|Replace|Create)$/i.test(t.toolName))) {
    actions.push(actions.length > 0 ? "edited files" : "Edited files");
  }
  if (actions.length === 0) {
    return "Analyzed workspace";
  }
  return actions.join(", ");
}

function ActivityTraceDrawer({
  steps,
  tools,
  editCount,
  totalAdded,
  totalRemoved,
  onOpenToolsTab,
}: {
  steps: RichTranscriptBlock[];
  tools: ExtractedCliTool[];
  editCount: number;
  totalAdded: number;
  totalRemoved: number;
  onOpenToolsTab?: () => void;
}) {
  const [open, setOpen] = useState(false);
  const actionSummary = useMemo(() => summarizeWorkActions(tools, editCount), [tools, editCount]);

  return (
    <div className="mb-3">
      <div className="flex flex-wrap items-center justify-between gap-2 py-1">
        <button
          type="button"
          onClick={() => setOpen((v) => !v)}
          className="inline-flex items-center gap-1.5 text-[12.5px] font-medium text-[#9DA7BC] transition hover:text-[#ECEEF2]"
        >
          <span>
            Worked through {steps.length} step{steps.length === 1 ? "" : "s"}
          </span>
          {open ? (
            <ChevronDown className="h-3.5 w-3.5 text-[#7E879A]" />
          ) : (
            <ChevronRight className="h-3.5 w-3.5 text-[#7E879A]" />
          )}
        </button>
        <div className="flex items-center gap-2">
          {editCount > 0 && (
            <span className="inline-flex items-center gap-1.5 rounded-md border border-white/[0.08] bg-[#161922] px-2 py-0.5 font-mono text-[11px] text-[#B8C0D0]">
              <span>
                {editCount} file{editCount === 1 ? "" : "s"}
              </span>
              {totalAdded > 0 && <span className="text-emerald-400">+{totalAdded}</span>}
              {totalRemoved > 0 && <span className="text-rose-400">-{totalRemoved}</span>}
            </span>
          )}
          {onOpenToolsTab && tools.length > 0 && (
            <button
              type="button"
              onClick={onOpenToolsTab}
              className="inline-flex items-center gap-1 rounded-md border border-white/[0.08] bg-[#161922] px-2 py-0.5 text-[11px] font-medium text-[#9DA7BC] transition hover:border-sky-400/35 hover:text-sky-200"
            >
              <span>Tools ({tools.length})</span>
              <ArrowUpRight className="h-3 w-3" />
            </button>
          )}
        </div>
      </div>

      {!open && (
        <button
          type="button"
          onClick={() => setOpen(true)}
          className="mt-0.5 flex items-center gap-2 text-left text-[12px] text-[#7D869B] transition hover:text-[#B8C0D0]"
        >
          <Terminal className="h-3.5 w-3.5 shrink-0 text-[#687185]" />
          <span>{actionSummary}</span>
        </button>
      )}

      {open && (
        <div className="mt-2 space-y-1.5 rounded-xl border border-white/[0.07] bg-[#101219] px-3 py-2.5">
          {steps.map((step, idx) => renderSingleBlock(step, `trace-${idx}`, "", onOpenToolsTab))}
        </div>
      )}
    </div>
  );
}

export const MarkdownBlock = memo(function MarkdownBlock({
  text,
  sourceId,
  onOpenToolsTab,
  onSendFollowup,
}: MarkdownBlockProps) {
  const { blocks, tools } = useMemo(() => parseRichTranscript(text, sourceId), [sourceId, text]);

  const { workSteps, visibleBlocks, answerContext, editCount, totalAdded, totalRemoved } =
    useMemo(() => {
      let lastWorkIdx = -1;
      let edits = 0;
      let added = 0;
      let removed = 0;
      for (let i = 0; i < blocks.length; i += 1) {
        const b = blocks[i];
        if (b.type === "tool_group" || b.type === "file_edit" || b.type === "thinking") {
          lastWorkIdx = i;
        }
        if (b.type === "file_edit") {
          edits += 1;
          added += b.edit.added;
          removed += b.edit.removed;
        }
      }

      const collapseTrace = lastWorkIdx >= 1;
      const trace = collapseTrace ? blocks.slice(0, lastWorkIdx + 1) : [];
      const rest = collapseTrace ? blocks.slice(lastWorkIdx + 1) : blocks;
      const answerText = rest
        .filter((b): b is Extract<RichTranscriptBlock, { type: "markdown" }> => b.type === "markdown")
        .map((b) => b.content)
        .join("\n");

      return {
        workSteps: trace,
        visibleBlocks: rest,
        answerContext: answerText,
        editCount: edits,
        totalAdded: added,
        totalRemoved: removed,
      };
    }, [blocks]);

  return (
    <div className="space-y-1.5 text-[14px] leading-[1.55] text-[#E6EAF2]">
      {workSteps.length > 0 && (
        <ActivityTraceDrawer
          steps={workSteps}
          tools={tools}
          editCount={editCount}
          totalAdded={totalAdded}
          totalRemoved={totalRemoved}
          onOpenToolsTab={onOpenToolsTab}
        />
      )}
      {visibleBlocks.map((block, bIdx) =>
        renderSingleBlock(block, `vis-${bIdx}`, answerContext, onOpenToolsTab, onSendFollowup),
      )}
    </div>
  );
});

export function renderWithMentions(text: string) {
  const parts = text.split(/(@[a-zA-Z0-9_-]+)/g);
  return parts.map((part, idx) =>
    part.startsWith("@") ? (
      <span
        key={idx}
        className="rounded bg-[#262A32] px-1.5 py-0.5 font-mono text-[12px] font-medium text-sky-300"
      >
        {part}
      </span>
    ) : (
      <span key={idx}>{part}</span>
    ),
  );
}
