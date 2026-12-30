// A note's text and its exact bytes (design D7): an edit changes only what was typed.
import type { Bytes } from "../dropbox/hash";

const BOM = "\ufeff";
const BREAK = /\r\n?|\n/g;

export interface TextDoc {
  /** The text with `\n` line breaks, as the editor sees it. */
  text: string;
  bom: boolean;
  /** The original line break after each line but the last. */
  breaks: string[];
}

/** `null` when the bytes are not valid UTF-8: such a file is never edited. */
export function decode(bytes: Uint8Array): TextDoc | null {
  let s: string;
  try {
    s = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes);
  } catch {
    return null;
  }
  const bom = s.startsWith(BOM);
  if (bom) s = s.slice(1);
  return { text: s.replace(BREAK, "\n"), bom, breaks: s.match(BREAK) ?? [] };
}

/** Bytes of `next`, an edited version of `doc.text`: unchanged lines keep their own line breaks, new
 *  ones get the note's most common one. */
export function encode(doc: TextDoc, next: string): Bytes {
  const before = doc.text.split("\n");
  const after = next.replace(BREAK, "\n").split("\n");
  const count = new Map<string, number>();
  for (const b of doc.breaks) count.set(b, (count.get(b) ?? 0) + 1);
  const common = [...count].sort((a, b) => b[1] - a[1])[0]?.[0] ?? "\n";
  const max = Math.min(before.length, after.length);
  let head = 0;
  while (head < max && before[head] === after[head]) head++;
  let tail = 0;
  while (tail < max - head && before[before.length - 1 - tail] === after[after.length - 1 - tail]) tail++;
  let out = doc.bom ? BOM : "";
  after.forEach((line, i) => {
    out += line;
    const left = after.length - 1 - i; // lines after this one
    if (left === 0) return;
    if (i < head && i < doc.breaks.length) out += doc.breaks[i];
    else if (left < tail) out += doc.breaks[doc.breaks.length - left];
    else out += common;
  });
  return new TextEncoder().encode(out);
}

const TASK = /^((?:\s|>)*(?:[-*+]|\d+[.)])\s+\[)(.)(\](?:\s|$))/u;

/** Tick or untick the task on a line (from 0). `null` when there is no task there. */
export function toggleTask(text: string, line: number): string | null {
  const lines = text.split("\n");
  const m = lines[line]?.match(TASK);
  if (!m) return null;
  lines[line] = m[1] + (m[2] === " " ? "x" : " ") + lines[line].slice(m[1].length + m[2].length);
  return lines.join("\n");
}

/** YAML properties at the start of a note, and where the text begins. */
export function splitProperties(text: string): { yaml: string | null; body: string; line: number } {
  const m = text.match(/^---[ \t]*\n(?:([\s\S]*?)\n)?---[ \t]*(?:\n|$)/);
  if (!m) return { yaml: null, body: text, line: 0 };
  return { yaml: m[1] ?? "", body: text.slice(m[0].length), line: m[0].split("\n").length - 1 };
}
