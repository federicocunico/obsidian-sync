// Finds what a link points to, as Obsidian does: by path, then by name anywhere in the vault.
import { keyOf } from "../store/db";
import { extension, folderOf } from "./names";

export interface Link {
  /** Path or name without the anchor; empty for a link inside the same note. */
  target: string;
  /** Text after `#`: a heading, or `^id` of a block. */
  anchor: string;
}

export function parseLink(raw: string): Link {
  const i = raw.indexOf("#");
  const target = (i < 0 ? raw : raw.slice(0, i)).trim();
  // `Note#Chapter#Section` points to the last heading.
  const anchor = i < 0 ? "" : raw.slice(i + 1).split("#").pop()!.trim();
  return { target, anchor };
}

function join(folder: string, target: string): string {
  const out: string[] = [];
  for (const p of `${folder}/${target}`.split("/")) {
    if (p === "..") out.pop();
    else if (p && p !== ".") out.push(p);
  }
  return out.join("/");
}

const depth = (key: string): number => key.split("/").length;

export class LinkIndex {
  private readonly keys: Set<string>;
  private readonly byName = new Map<string, string[]>();

  constructor(keys: Iterable<string>) {
    this.keys = new Set(keys);
    for (const k of this.keys) {
      const name = k.slice(k.lastIndexOf("/") + 1);
      this.byName.set(name, [...(this.byName.get(name) ?? []), k]);
    }
  }

  /** Key of the file `target` points to from the note `from`, or `null`. */
  find(target: string, from: string): string | null {
    if (!target) return keyOf(from);
    const t = keyOf(target).replace(/^\/+/, "");
    // `[[Plan]]` is a note; `[[v1.2]]` may be a note named "v1.2".
    const forms = extension(t) ? [t, `${t}.md`] : [`${t}.md`, t];
    for (const f of forms) if (this.keys.has(f)) return f;
    const folder = folderOf(keyOf(from));
    for (const f of forms) {
      const k = join(folder, f);
      if (this.keys.has(k)) return k;
    }
    for (const f of forms) {
      const clean = f.replace(/^(\.\.?\/)+/, "");
      const found = (this.byName.get(clean.slice(clean.lastIndexOf("/") + 1)) ?? []).filter((k) => k === clean || k.endsWith(`/${clean}`));
      if (found.length) return found.sort((a, b) => depth(a) - depth(b) || a.length - b.length || (a < b ? -1 : 1))[0];
    }
    return null;
  }
}

/** Headings are matched by their words: `[[A#Costs: 2027]]` finds "Costs 2027". */
export const headingKey = (s: string): string => s.normalize("NFC").toLowerCase().replace(/[^\p{L}\p{N}]+/gu, " ").trim();

/** The part of a note that an embed with an anchor shows; the whole text when it is not found. */
export function section(text: string, anchor: string): string {
  if (!anchor) return text;
  const lines = text.split("\n");
  if (anchor.startsWith("^")) {
    const end = lines.findIndex((l) => l.trimEnd().endsWith(anchor) && /(^|\s)\^[\w-]+\s*$/.test(l));
    if (end < 0) return text;
    if (/^\s*(?:[-*+]|\d+[.)])\s/.test(lines[end])) return lines[end].trimStart();
    let start = end;
    while (start > 0 && lines[start - 1].trim() && !/^(#{1,6}\s|\s*(```|~~~))/.test(lines[start - 1])) start--;
    return lines.slice(start, end + 1).join("\n");
  }
  let fence = "";
  let from = -1;
  let level = 0;
  for (let i = 0; i < lines.length; i++) {
    const f = lines[i].match(/^\s*(```+|~~~+)/)?.[1];
    if (f && (!fence || lines[i].trim().startsWith(fence))) fence = fence ? "" : f;
    const h = fence || f ? null : lines[i].match(/^(#{1,6})\s+(.*?)\s*#*\s*$/);
    if (!h) continue;
    if (from >= 0 && h[1].length <= level) return lines.slice(from, i).join("\n");
    if (from < 0 && headingKey(h[2]) === headingKey(anchor)) [from, level] = [i, h[1].length];
  }
  return from < 0 ? text : lines.slice(from).join("\n");
}
