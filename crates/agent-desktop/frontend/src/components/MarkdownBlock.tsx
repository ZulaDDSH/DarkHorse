import { memo, useMemo, useState } from "react";
import { Check, Copy } from "lucide-react";

interface MarkdownBlockProps {
  text: string;
}

interface Segment {
  type: "text" | "code";
  lang?: string;
  content: string;
}

function parseMarkdownSegments(text: string): Segment[] {
  const segments: Segment[] = [];
  const regex = /```([a-zA-Z0-9_-]*)\n([\s\S]*?)```/g;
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
    <div className="my-2.5 overflow-hidden rounded-lg border border-[#2D313A] bg-[#141518]">
      <div className="flex items-center justify-between border-b border-[#2D313A] bg-[#191B1F] px-3 py-1.5 text-[12px] text-[#9AA2B1]">
        <span className="font-mono uppercase tracking-wider">{lang}</span>
        <button
          type="button"
          onClick={handleCopy}
          className="inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[#9AA2B1] transition hover:bg-[#262A32] hover:text-[#ECEEF2]"
        >
          {copied ? <Check className="h-3.5 w-3.5 text-emerald-400" /> : <Copy className="h-3.5 w-3.5" />}
          <span>{copied ? "Copied" : "Copy"}</span>
        </button>
      </div>
      <pre className="overflow-x-auto p-3 font-mono text-[13px] leading-relaxed text-[#ECEEF2]">
        <code>{content}</code>
      </pre>
    </div>
  );
});

function renderInline(line: string) {
  const parts = line.split(/(`[^`]+`|\*\*[^*]+\*\*)/g);
  return parts.map((part, idx) => {
    if (part.startsWith("`") && part.endsWith("`") && part.length > 2) {
      return (
        <code
          key={idx}
          className="rounded bg-[#262A32] px-1.5 py-0.5 font-mono text-[12.5px] text-[#ECEEF2]"
        >
          {part.slice(1, -1)}
        </code>
      );
    }
    if (part.startsWith("**") && part.endsWith("**") && part.length > 4) {
      return (
        <strong key={idx} className="font-semibold text-[#ECEEF2]">
          {part.slice(2, -2)}
        </strong>
      );
    }
    return <span key={idx}>{part}</span>;
  });
}

export const MarkdownBlock = memo(function MarkdownBlock({ text }: MarkdownBlockProps) {
  const segments = useMemo(() => parseMarkdownSegments(text), [text]);

  return (
    <div className="space-y-1.5 text-[14px] leading-[1.45] text-[#ECEEF2]">
      {segments.map((seg, i) => {
        if (seg.type === "code") {
          return <CodeFence key={i} lang={seg.lang ?? "text"} content={seg.content} />;
        }
        const lines = seg.content.split("\n");
        return (
          <div key={i} className="space-y-1">
            {lines.map((line, lineIdx) => {
              if (line.startsWith("### ")) {
                return (
                  <h4 key={lineIdx} className="pt-1 text-[14px] font-semibold text-[#ECEEF2]">
                    {renderInline(line.slice(4))}
                  </h4>
                );
              }
              if (line.startsWith("## ")) {
                return (
                  <h3 key={lineIdx} className="pt-1.5 text-[15px] font-semibold text-[#ECEEF2]">
                    {renderInline(line.slice(3))}
                  </h3>
                );
              }
              if (line.startsWith("- ") || line.startsWith("* ")) {
                return (
                  <div key={lineIdx} className="flex gap-2 pl-2">
                    <span className="text-[#9AA2B1]">•</span>
                    <span>{renderInline(line.slice(2))}</span>
                  </div>
                );
              }
              if (line.trim() === "") {
                return <div key={lineIdx} className="h-1.5" />;
              }
              return <p key={lineIdx}>{renderInline(line)}</p>;
            })}
          </div>
        );
      })}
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
