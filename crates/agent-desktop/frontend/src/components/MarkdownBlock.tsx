import { useMemo, useState, type ReactNode } from "react";
import {
  ArrowUpRight,
  Check,
  ChevronDown,
  ChevronRight,
  Copy,
  ListChecks,
  Loader2,
  Sparkles,
  Terminal,
  Wrench,
} from "lucide-react";

import {
  parseRichTranscript,
  type ExtractedCliTool,
  type TodoEntry,
} from "../lib/cliTranscriptParser";

interface MarkdownBlockProps {
  text: string;
  sourceId?: string;
  onOpenToolsTab?: () => void;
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

function CodeFence({ lang, content }: { lang: string; content: string }) {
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
}

function renderInline(line: string): ReactNode[] {
  const tokenRe =
    /(`[^`]+`|\*\*[^*]+\*\*|~~[^~]+~~|\[[^\]]+\]\(https?:\/\/[^)\s]+\)|\*[^*\s][^*]*\*)/g;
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
        nodes.push(
          <a
            key={key++}
            href={linkMatch[2]}
            target="_blank"
            rel="noreferrer"
            className="text-sky-400 underline decoration-sky-400/40 underline-offset-2 transition hover:text-sky-300 hover:decoration-sky-300"
          >
            {linkMatch[1]}
          </a>,
        );
      } else {
        nodes.push(<span key={key++}>{token}</span>);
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

function renderMarkdownTextBlock(content: string, keyPrefix: string): ReactNode[] {
  const lines = content.split("\n");
  const out: ReactNode[] = [];
  let i = 0;

  while (i < lines.length) {
    const line = lines[i];
    const trimmed = line.trim();

    if (trimmed === "") {
      out.push(<div key={`${keyPrefix}-sp-${i}`} className="h-1.5" />);
      i += 1;
      continue;
    }

    if (/^(?:-{3,}|\*{3,}|_{3,})$/.test(trimmed)) {
      out.push(<hr key={`${keyPrefix}-hr-${i}`} className="my-3 border-white/[0.08]" />);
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
          className="my-2.5 overflow-x-auto rounded-xl border border-[#2D313A] bg-[#13161E]"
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
          className="my-2 rounded-r-lg border-l-2 border-indigo-400/60 bg-indigo-500/[0.06] px-3.5 py-2 text-[13.5px] text-[#C8D0E0]"
        >
          {quoteLines.map((ql, qIdx) => (
            <p key={qIdx}>{renderInline(ql)}</p>
          ))}
        </blockquote>,
      );
      continue;
    }

    if (trimmed.startsWith("#### ")) {
      out.push(
        <h5
          key={`${keyPrefix}-h4-${i}`}
          className="pt-1.5 text-[13.5px] font-semibold text-[#DDE3F0]"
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
          className="pt-2 text-[14.5px] font-semibold tracking-tight text-[#F0F3F9]"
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
          className="mt-2.5 border-b border-white/[0.07] pb-1 text-[16px] font-semibold tracking-tight text-[#F5F7FB]"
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
          className="mt-3 border-b border-white/[0.09] pb-1.5 text-[18px] font-bold tracking-tight text-white"
        >
          {renderInline(trimmed.slice(2))}
        </h2>,
      );
      i += 1;
      continue;
    }

    const orderedMatch = trimmed.match(/^(\d+)\.\s+(.+)$/);
    if (orderedMatch) {
      out.push(
        <div key={`${keyPrefix}-ol-${i}`} className="flex items-start gap-2.5 pl-1">
          <span className="mt-[2px] min-w-[20px] rounded bg-[#232836] px-1 py-[1px] text-center font-mono text-[11px] font-semibold text-indigo-300">
            {orderedMatch[1]}
          </span>
          <span className="min-w-0 flex-1 leading-[1.55] text-[#E6EAF2]">
            {renderInline(orderedMatch[2])}
          </span>
        </div>,
      );
      i += 1;
      continue;
    }

    if (trimmed.startsWith("- ") || trimmed.startsWith("* ")) {
      out.push(
        <div key={`${keyPrefix}-ul-${i}`} className="flex items-start gap-2.5 pl-2">
          <span className="mt-[8px] h-1.5 w-1.5 shrink-0 rounded-full bg-indigo-400/80" />
          <span className="min-w-0 flex-1 leading-[1.55] text-[#E6EAF2]">
            {renderInline(trimmed.slice(2))}
          </span>
        </div>,
      );
      i += 1;
      continue;
    }

    out.push(
      <p key={`${keyPrefix}-p-${i}`} className="leading-[1.6] text-[#E4E8F0]">
        {renderInline(line)}
      </p>,
    );
    i += 1;
  }

  return out;
}

export function MarkdownBlock({ text, sourceId, onOpenToolsTab }: MarkdownBlockProps) {
  const { blocks } = useMemo(() => parseRichTranscript(text, sourceId), [sourceId, text]);

  return (
    <div className="space-y-1.5 text-[14px] leading-[1.55] text-[#E6EAF2]">
      {blocks.map((block, bIdx) => {
        if (block.type === "thinking") {
          return <ThinkingAccordion key={`think-${bIdx}`} content={block.content} />;
        }
        if (block.type === "todo_list") {
          return <TodoListCard key={`todo-${bIdx}`} title={block.title} items={block.items} />;
        }
        if (block.type === "tool_group") {
          return (
            <ToolGroupBar
              key={`tools-${bIdx}`}
              tools={block.tools}
              onOpenToolsTab={onOpenToolsTab}
            />
          );
        }
        const segments = parseMarkdownSegments(block.content);
        return (
          <div key={`md-${bIdx}`} className="space-y-1">
            {segments.map((seg, sIdx) =>
              seg.type === "code" ? (
                <CodeFence
                  key={`code-${bIdx}-${sIdx}`}
                  lang={seg.lang ?? "text"}
                  content={seg.content}
                />
              ) : (
                <div key={`txt-${bIdx}-${sIdx}`} className="space-y-1">
                  {renderMarkdownTextBlock(seg.content, `${bIdx}-${sIdx}`)}
                </div>
              ),
            )}
          </div>
        );
      })}
    </div>
  );
}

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
