export interface ParsedCitation {
  raw: string;
  noteId: string;
  title: string;
  date?: string;
  start: number;
  end: number;
}

export type CitationSegment =
  | { kind: "text"; text: string }
  | { kind: "citation"; citation: ParsedCitation };

const CITATION_REGEX = /\[([a-zA-Z0-9_-]{2,128})\s*\|\s*([^\]|]+?)(?:\s*\|\s*([^\]]+?))?\]/g;

export function parseMemoryCitations(text: string): ParsedCitation[] {
  const citations: ParsedCitation[] = [];
  const regex = new RegExp(CITATION_REGEX.source, "g");
  let match: RegExpExecArray | null;
  while ((match = regex.exec(text)) !== null) {
    const noteId = match[1].trim();
    const title = match[2].trim();
    const date = match[3]?.trim() || undefined;
    if (!noteId || !title) continue;
    citations.push({
      raw: match[0],
      noteId,
      title,
      date,
      start: match.index,
      end: match.index + match[0].length,
    });
  }
  return citations;
}

export function splitTextWithCitations(text: string): CitationSegment[] {
  const citations = parseMemoryCitations(text);
  if (citations.length === 0) {
    return [{ kind: "text", text }];
  }
  const segments: CitationSegment[] = [];
  let cursor = 0;
  for (const citation of citations) {
    if (citation.start > cursor) {
      segments.push({ kind: "text", text: text.slice(cursor, citation.start) });
    }
    segments.push({ kind: "citation", citation });
    cursor = citation.end;
  }
  if (cursor < text.length) {
    segments.push({ kind: "text", text: text.slice(cursor) });
  }
  return segments;
}
