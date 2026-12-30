// The reading view: turns a note into a page and connects links, embeds, tasks, math and code.
import { parse } from "yaml";
import type { Model } from "../app/model";
import { headingKey, parseLink, section, type LinkIndex } from "../notes/links";
import { toHtml } from "../notes/markdown";
import { title } from "../notes/names";
import { sanitize } from "../notes/sanitize";
import { decode, encode, splitProperties, toggleTask } from "../notes/text";
import { mediaOf, mimeOf } from "../notes/types";
import type { Item } from "../store/vaultstore";
import { clear, count, h, icon, size, toast } from "./kit";
import { go, to } from "./nav";

const MAX_DEPTH = 3;

export interface Page {
  model: Model;
  vault: string;
  items: Map<string, Item>;
  links: LinkIndex;
  /** Object URLs and observers to release when the page goes away. */
  cleanup: (() => void)[];
  /** Asked when a link points to a note that does not exist. */
  onMissing(target: string): void;
}

export async function openPage(model: Model, vault: string, onMissing: (target: string) => void): Promise<Page> {
  const [items, links] = await Promise.all([model.items(vault), model.links(vault)]);
  return { model, vault, items: new Map(items.map((i) => [i.key, i])), links, cleanup: [], onMissing };
}

function propertyValue(v: unknown, page: Page, from: string): Node {
  if (Array.isArray(v)) return h("span", { class: "chips" }, ...v.map((x) => h("span", { class: "chip" }, propertyValue(x, page, from))));
  if (typeof v === "boolean") return h("span", {}, v ? "Yes" : "No");
  if (v instanceof Date) return h("span", {}, v.toISOString().slice(0, 10));
  if (v && typeof v === "object") return h("code", {}, JSON.stringify(v));
  const s = v == null ? "" : String(v);
  const link = s.match(/^\[\[([^\]|]+)(?:\|([^\]]+))?\]\]$/);
  if (link) return h("a", { class: `internal${page.links.find(parseLink(link[1]).target, from) ? "" : " unresolved"}`, href: "#", "data-link": link[1] }, link[2] ?? link[1]);
  if (/^https?:\/\/\S+$/.test(s)) return h("a", { href: s, target: "_blank", rel: "noopener noreferrer" }, s);
  return h("span", {}, s);
}

function properties(yaml: string, page: Page, from: string): HTMLElement | null {
  if (!yaml.trim()) return null;
  let data: unknown;
  try {
    data = parse(yaml, { maxAliasCount: 20 });
  } catch {
    data = null;
  }
  if (!data || typeof data !== "object" || Array.isArray(data)) return h("pre", { class: "properties-raw", "data-lang": "properties" }, h("code", {}, yaml));
  return h("dl", { class: "properties" }, ...Object.entries(data).flatMap(([k, v]) => [h("dt", {}, k), h("dd", {}, propertyValue(v, page, from))]));
}

/** Fill `el` with a note. `chain` holds the notes being shown around it. */
export async function renderNote(el: HTMLElement, text: string, key: string, page: Page, chain: string[] = [], anchor = ""): Promise<void> {
  const embedded = chain.length > 0;
  const { yaml, body, line } = splitProperties(text);
  const html = toHtml(anchor ? section(body, anchor) : body, { exists: (t) => page.links.find(parseLink(t).target, key) !== null, line });
  const content = sanitize(html);
  el.dataset.note = key;
  clear(el, !embedded && yaml !== null && properties(yaml, page, key), content as unknown as Node);
  for (const box of el.querySelectorAll<HTMLElement>(".task-box")) {
    // An embedded note may show only a part of its text, so line numbers would be wrong.
    if (embedded) {
      box.removeAttribute("tabindex");
      box.setAttribute("aria-disabled", "true");
    }
  }
  await Promise.all([
    ...[...el.querySelectorAll<HTMLElement>("[data-embed]")].map((e) => fillEmbed(e, key, page, [...chain, key]).catch(() => e.classList.add("missing"))),
    drawMath(el),
    colorCode(el),
  ]);
}

function placeholder(e: HTMLElement, text: string): void {
  e.className = "embed missing";
  clear(e, icon("file", 18), document.createTextNode(text));
}

export function fileCard(item: Item, vault: string): HTMLElement {
  const kind = mediaOf(item.path);
  return h("a", { class: "file-card", href: to.file(vault, item.key) },
    icon(kind === "image" ? "image" : kind === "video" || kind === "audio" ? "play" : "file"),
    h("span", { class: "grow" }, h("span", { class: "file-name" }, title(item.path)), h("span", { class: "muted" }, item.ready ? size(item.size) : "Not on this phone yet")));
}

async function fillEmbed(e: HTMLElement, from: string, page: Page, chain: string[]): Promise<void> {
  const { target, anchor } = parseLink(e.dataset.embed ?? "");
  const key = page.links.find(target, from);
  const item = key ? page.items.get(key) : undefined;
  if (!key || !item) return placeholder(e, target);
  if (item.kind === "note") {
    const link = h("a", { class: "internal", href: "#", "data-link": e.dataset.embed ?? "" }, title(item.path));
    if (chain.includes(key) || chain.length >= MAX_DEPTH) {
      e.className = "embed";
      return clear(e, link);
    }
    const doc = decode((await page.model.store(page.vault).read(key)) ?? new Uint8Array());
    if (!doc) return clear(e, link);
    const box = h("div", { class: "note-embed" }, h("div", { class: "note-embed-title" }, link));
    const inner = h("div", { class: "prose" });
    box.append(inner);
    replaceEmbed(e, box);
    return renderNote(inner, doc.text, key, page, chain, anchor);
  }
  const kind = mediaOf(item.path);
  if (kind === "pdf" || kind === "other") return replaceEmbed(e, fileCard(item, page.vault));
  if (!item.ready) {
    e.dataset.waiting = key;
    return placeholder(e, item.error ? `${title(item.path)}: ${item.error}` : title(item.path));
  }
  const src = await page.model.fileUrl(page.vault, item, mimeOf(item.path));
  if (!src) return placeholder(e, title(item.path));
  page.cleanup.push(src.release);
  const width = e.dataset.width;
  if (kind === "image") {
    const img = h("img", { src: src.url, alt: e.dataset.alt || title(item.path), loading: "lazy", ...(width ? { width } : {}), ...(e.dataset.height ? { height: e.dataset.height } : {}) });
    img.addEventListener("error", () => placeholder(e, title(item.path)));
    const link = h("a", { class: "image-embed", href: to.file(page.vault, key) }, img);
    if (e.closest("a")) replaceEmbed(e, img);
    else replaceEmbed(e, link);
  } else {
    const m = h(kind, { src: src.url, controls: true, preload: "metadata", ...(width && kind === "video" ? { width } : {}) });
    if (kind === "video") m.setAttribute("playsinline", "");
    replaceEmbed(e, m);
  }
}

/** Block content cannot stay inside a paragraph's `span`: the wrapper becomes a plain container. */
function replaceEmbed(e: HTMLElement, node: HTMLElement): void {
  if (e.tagName === "IMG") e.replaceWith(node);
  else {
    e.className = "embed-block";
    clear(e, node);
  }
}

async function drawMath(el: HTMLElement): Promise<void> {
  const list = [...el.querySelectorAll<HTMLElement>("[data-math]")].filter((m) => !m.closest("[data-embed]"));
  if (!list.length) return;
  const { default: katex } = await import("katex");
  for (const m of list) {
    // MathML only: no fonts and no styles to load.
    katex.render(m.textContent ?? "", m, { output: "mathml", displayMode: m.dataset.math === "display", throwOnError: false, trust: false });
  }
}

async function colorCode(el: HTMLElement): Promise<void> {
  const list = [...el.querySelectorAll<HTMLElement>("pre[data-lang] > code")];
  if (!list.length) return;
  const { default: hljs } = await import("highlight.js/lib/common");
  for (const code of list) {
    const lang = code.parentElement!.dataset.lang ?? "";
    if (hljs.getLanguage(lang)) code.innerHTML = hljs.highlight(code.textContent ?? "", { language: lang }).value; // escapes its input
  }
}

/** Scroll to a heading or a block. */
export function scrollToAnchor(el: HTMLElement, anchor: string): boolean {
  const found = anchor.startsWith("^")
    ? el.querySelector(`[data-block="${CSS.escape(anchor.slice(1))}"]`)
    : [...el.querySelectorAll("h1,h2,h3,h4,h5,h6")].find((x) => headingKey(x.textContent ?? "") === headingKey(anchor));
  found?.scrollIntoView({ block: "start" });
  return !!found;
}

/** One listener for everything a note can be tapped on. */
export function connect(el: HTMLElement, page: () => Page | null): void {
  const act = (e: Event) => {
    const p = page();
    const t = e.target as HTMLElement;
    if (!p) return;
    const from = t.closest<HTMLElement>("[data-note]")?.dataset.note ?? "";
    const box = t.closest<HTMLElement>(".task-box");
    if (box && !box.hasAttribute("aria-disabled")) {
      e.preventDefault();
      return void tick(p, from, Number(box.dataset.line));
    }
    const a = t.closest<HTMLElement>("a");
    if (!a || e.type !== "click") return;
    if (a.dataset.link !== undefined) {
      e.preventDefault();
      const { target, anchor } = parseLink(a.dataset.link);
      const key = p.links.find(target, from);
      if (!key) return p.onMissing(target);
      if (!target && anchor) return void scrollToAnchor(el, anchor);
      return go(p.items.get(key)?.kind === "note" ? to.note(p.vault, key, anchor) : to.file(p.vault, key));
    }
    if (a.dataset.tag !== undefined) {
      e.preventDefault();
      return go(to.search(p.vault, `#${a.dataset.tag}`));
    }
    const href = a.getAttribute("href") ?? "";
    if (href.startsWith("#") && !href.startsWith("#/")) {
      // Footnotes: ids are prefixed by the sanitizer.
      e.preventDefault();
      el.querySelector(`[id="user-content-${CSS.escape(href.slice(1))}"]`)?.scrollIntoView({ block: "center" });
    }
  };
  el.addEventListener("click", act);
  el.addEventListener("keydown", (e) => {
    if ((e.key === " " || e.key === "Enter") && (e.target as HTMLElement).closest(".task-box")) act(e);
  });
}

async function tick(p: Page, key: string, line: number): Promise<void> {
  const done = await p.model.change(p.vault, key, (bytes) => {
    const doc = decode(bytes);
    const next = doc && toggleTask(doc.text, line);
    return doc && next !== null ? encode(doc, next) : null;
  });
  if (!done) toast("This task changed in the meantime. Open the note again.");
}

export const wordCount = (text: string): string => count((text.match(/[\p{L}\p{N}]+/gu) ?? []).length, "word");
