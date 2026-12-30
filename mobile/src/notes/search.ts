// Search in names and text, ignoring case and accents. A linear scan: a few thousand notes take
// some milliseconds, and there is no index to keep up to date.
import { title } from "./names";

export interface SearchNote {
  key: string;
  path: string;
  text: string;
  folded: string;
}

export interface Hit {
  key: string;
  path: string;
  /** Text around the match; `marks` are the matching ranges in it. */
  passage: string;
  marks: [number, number][];
}

/** Lower case without accents, one character for each of the input's. */
export function fold(s: string): string {
  let out = "";
  for (let i = 0; i < s.length; i++) {
    const c = s[i];
    out += c < "\u0080" ? c : (c.normalize("NFD")[0] ?? c);
  }
  const lower = out.toLowerCase();
  return lower.length === out.length ? lower : [...out].map((c) => (c.toLowerCase().length === c.length ? c.toLowerCase() : c)).join("");
}

export function searchable(key: string, path: string, text: string): SearchNote {
  const t = text.normalize("NFC");
  return { key, path, text: t, folded: fold(t) };
}

const BEFORE = 40;
const LENGTH = 160;

function passage(n: SearchNote, at: number, words: string[]): Pick<Hit, "passage" | "marks"> {
  let start = Math.max(0, at - BEFORE);
  if (start > 0) {
    const space = n.text.indexOf(" ", start);
    if (space >= 0 && space < at) start = space + 1;
  }
  const raw = n.text.slice(start, start + LENGTH);
  const folded = n.folded.slice(start, start + LENGTH);
  const marks: [number, number][] = [];
  for (const w of words) for (let i = folded.indexOf(w); i >= 0; i = folded.indexOf(w, i + w.length)) marks.push([i, i + w.length]);
  marks.sort((a, b) => a[0] - b[0]);
  const apart: [number, number][] = [];
  for (const m of marks) {
    const last = apart[apart.length - 1];
    if (last && m[0] <= last[1]) last[1] = Math.max(last[1], m[1]);
    else apart.push([...m]);
  }
  return { passage: raw.replace(/\s/g, " "), marks: apart };
}

export function search(notes: Iterable<SearchNote>, query: string, limit = 60): Hit[] {
  const q = fold(query.normalize("NFC")).trim().replace(/\s+/g, " ");
  if (!q) return [];
  const words = q.split(" ");
  const hits: (Hit & { score: number })[] = [];
  for (const n of notes) {
    const name = fold(title(n.path).normalize("NFC"));
    if (!words.every((w) => name.includes(w) || n.folded.includes(w))) continue;
    const phrase = n.folded.indexOf(q);
    const at = phrase >= 0 ? phrase : Math.max(0, ...words.map((w) => n.folded.indexOf(w)).filter((i) => i >= 0).slice(0, 1));
    const score = name === q ? 0 : name.startsWith(q) ? 1 : name.includes(q) ? 2 : words.every((w) => name.includes(w)) ? 3 : phrase >= 0 ? 4 : 5;
    hits.push({ key: n.key, path: n.path, ...passage(n, at, phrase >= 0 ? [q] : words), score });
  }
  return hits.sort((a, b) => a.score - b.score || a.path.length - b.path.length || (a.path < b.path ? -1 : 1)).slice(0, limit);
}
