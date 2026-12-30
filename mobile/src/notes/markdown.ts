// Obsidian's Markdown to HTML (design D6). What needs the vault or a library (links, embeds, tasks,
// math, code colors) is left as `data-` attributes for the reading view to connect.
import createParser, { type MarkdownIt, type StateBlock as Block, type StateCore as Core, type StateInline as Inline, type Token } from "markdown-it";
import footnote from "markdown-it-footnote";

export interface RenderEnv {
  /** Whether a link's target exists; unknown links look different. */
  exists(target: string): boolean;
  /** Line of the note where the rendered text starts. */
  line: number;
  [key: string]: unknown;
}

/** What our own rules store on their tokens. */
interface Meta {
  label: string;
  display: boolean;
  block?: boolean;
  type: string;
  fold: string;
  task: string;
  line: number;
}
const metaOf = (t: Token): Meta => t.meta as unknown as Meta;
const attr = (t: Token, name: string): string => String(t.attrGet(name) ?? "");

const isRemote = (href: string): boolean => /^[a-z][a-z0-9+.-]*:/i.test(href) || href.startsWith("//");

const decodeUri = (s: string): string => {
  try {
    return decodeURIComponent(s);
  } catch {
    return s;
  }
};

/** `400` or `400x300` after a `|`. */
export function parseSize(s: string): { width: string; height: string } | null {
  const m = s.trim().match(/^(\d{1,4})(?:x(\d{1,4}))?$/);
  return m ? { width: m[1], height: m[2] ?? "" } : null;
}

function embedHtml(esc: (s: string) => string, target: string, label: string): string {
  const parts = label.split("|");
  const size = parseSize(parts[parts.length - 1]);
  if (size) parts.pop();
  const alt = parts.join("|").trim();
  const dims = size ? ` data-width="${size.width}"${size.height ? ` data-height="${size.height}"` : ""}` : "";
  return `<span class="embed" data-embed="${esc(target)}" data-alt="${esc(alt)}"${dims}>${esc(alt || target)}</span>`;
}

function wikilink(state: Inline, silent: boolean): boolean {
  const embed = state.src[state.pos] === "!";
  const start = state.pos + (embed ? 1 : 0);
  if (!state.src.startsWith("[[", start)) return false;
  const end = state.src.indexOf("]]", start + 2);
  if (end < 0) return false;
  const inner = state.src.slice(start + 2, end);
  if (!inner.trim() || /[\n[]/.test(inner)) return false;
  if (!silent) {
    const bar = inner.indexOf("|");
    const target = (bar < 0 ? inner : inner.slice(0, bar)).replace(/\\$/, "").trim();
    const t = state.push(embed ? "embed" : "wikilink", "", 0);
    t.content = target;
    t.meta = { label: bar < 0 ? "" : inner.slice(bar + 1).trim() };
  }
  state.pos = end + 2;
  return true;
}

function comment(state: Inline, silent: boolean): boolean {
  if (!state.src.startsWith("%%", state.pos)) return false;
  const end = state.src.indexOf("%%", state.pos + 2);
  if (end < 0) return false;
  if (!silent) state.pending += "";
  state.pos = end + 2;
  return true;
}

function commentBlock(state: Block, start: number, end: number, silent: boolean): boolean {
  const lineText = (n: number) => state.src.slice(state.bMarks[n] + state.tShift[n], state.eMarks[n]);
  const first = lineText(start);
  if (!first.startsWith("%%")) return false;
  const closes = first.indexOf("%%", 2);
  if (closes >= 0 && first.slice(closes + 2).trim()) return false; // Text follows on the line.
  if (silent) return true;
  let next = start;
  if (closes < 0) {
    next++;
    while (next < end && !lineText(next).includes("%%")) next++;
  }
  state.line = Math.min(next + 1, end);
  return true;
}

function highlight(state: Inline, silent: boolean): boolean {
  const { src, pos, posMax } = state;
  if (!src.startsWith("==", pos) || /\s|=/.test(src[pos + 2] ?? " ")) return false;
  const end = src.indexOf("==", pos + 2);
  if (end < 0 || end + 2 > posMax || /\s/.test(src[end - 1])) return false;
  if (!silent) {
    state.push("mark_open", "mark", 1);
    state.pos = pos + 2;
    state.posMax = end;
    state.md.inline.tokenize(state);
    state.push("mark_close", "mark", -1);
  }
  state.pos = end + 2;
  state.posMax = posMax;
  return true;
}

function tag(state: Inline, silent: boolean): boolean {
  if (state.src[state.pos] !== "#") return false;
  if (state.pos > 0 && !/[\s([]/.test(state.src[state.pos - 1])) return false;
  const m = state.src.slice(state.pos, state.posMax).match(/^#[\p{L}\p{N}_/-]+/u);
  if (!m || /^#[\d]+$/.test(m[0])) return false;
  if (!silent) state.push("tag", "", 0).content = m[0];
  state.pos += m[0].length;
  return true;
}

function mathInline(state: Inline, silent: boolean): boolean {
  const { src, pos } = state;
  if (src[pos] !== "$") return false;
  const display = src[pos + 1] === "$";
  const open = pos + (display ? 2 : 1);
  if (!display && /\s/.test(src[open] ?? " ")) return false;
  let end = open;
  for (;;) {
    end = src.indexOf(display ? "$$" : "$", end);
    if (end < 0 || end >= state.posMax) return false;
    if (src[end - 1] !== "\\") break;
    end++;
  }
  if (end === open) return false;
  // "$5 and $10" is not math.
  if (!display && (/\s/.test(src[end - 1]) || /\d/.test(src[end + 1] ?? ""))) return false;
  if (!silent) {
    const t = state.push("math", "", 0);
    t.content = src.slice(open, end);
    t.meta = { display };
  }
  state.pos = end + (display ? 2 : 1);
  return true;
}

function mathBlock(state: Block, start: number, end: number, silent: boolean): boolean {
  const lineText = (n: number) => state.src.slice(state.bMarks[n] + state.tShift[n], state.eMarks[n]);
  const first = lineText(start);
  if (!first.startsWith("$$")) return false;
  const one = first.trim().match(/^\$\$(.+)\$\$$/);
  let next = start;
  let content = one?.[1] ?? first.slice(2);
  if (!one) {
    for (;;) {
      if (++next >= end) return false;
      const l = lineText(next);
      if (l.trimEnd().endsWith("$$")) {
        content += `\n${l.trimEnd().slice(0, -2)}`;
        break;
      }
      content += `\n${l}`;
    }
  }
  if (silent) return true;
  const t = state.push("math", "", 0);
  t.content = content.trim();
  t.meta = { display: true, block: true };
  t.map = [start, next + 1];
  state.line = next + 1;
  return true;
}

/** `> [!note]- Title` quotes become boxes. Runs before inline parsing, so titles can hold links. */
function callouts(state: Core): void {
  const stack: (Token | null)[] = [];
  const out: Token[] = [];
  const t = state.tokens;
  for (let i = 0; i < t.length; i++) {
    const tok = t[i];
    if (tok.type === "blockquote_open") {
      const inline = t[i + 1]?.type === "paragraph_open" ? t[i + 2] : null;
      const m = inline?.content.match(/^\[!([^\]\n]+)\]([+-]?)[ \t]*([^\n]*)(?:\n|$)/);
      if (!inline || !m) {
        stack.push(null);
        out.push(tok);
        continue;
      }
      const type = m[1].split("|")[0].trim().toLowerCase();
      tok.type = "callout_open";
      tok.meta = { type, fold: m[2] };
      stack.push(tok);
      const open = new state.Token("callout_title_open", "", 1);
      open.meta = tok.meta;
      const text = new state.Token("inline", "", 0);
      text.content = m[3] || type[0].toUpperCase() + type.slice(1);
      text.children = [];
      const close = new state.Token("callout_title_close", "", -1);
      close.meta = tok.meta;
      out.push(tok, open, text, close);
      inline.content = inline.content.slice(m[0].length);
      if (inline.content.trim()) out.push(t[i + 1], inline, t[i + 3]);
      i += 3;
    } else if (tok.type === "blockquote_close") {
      const open = stack.pop();
      if (open) {
        tok.type = "callout_close";
        tok.meta = open.meta;
      }
      out.push(tok);
    } else out.push(tok);
  }
  state.tokens = out;
}

/** Block ids (`^id` at the end of a block) and task checkboxes. Runs before inline parsing. */
function blocksAndTasks(state: Core): void {
  const line = (state.env as unknown as RenderEnv).line;
  const t = state.tokens;
  for (let i = 0; i < t.length; i++) {
    if (t[i].type !== "inline") continue;
    const id = t[i].content.match(/(?:^|\s)\^([\w-]+)\s*$/);
    if (id) {
      t[i].content = t[i].content.slice(0, id.index);
      t[i - 1]?.attrSet("data-block", id[1]);
      if (t[i - 1]?.hidden) t[i - 2]?.attrSet("data-block", id[1]);
    }
    const item = t[i - 2];
    const task = t[i].content.match(/^\[(.)\](?:\s|$)/u);
    if (!task || t[i - 1]?.type !== "paragraph_open" || item?.type !== "list_item_open" || !item.map) continue;
    item.attrJoin("class", task[1] === " " ? "task" : "task done");
    t[i].content = t[i].content.slice(task[0].length);
    t[i].meta = { task: task[1], line: line + item.map[0] };
  }
}

/** Put the checkbox in front of a task's text. Runs after inline parsing. */
function checkboxes(state: Core): void {
  for (const t of state.tokens) {
    if (t.type !== "inline" || !t.meta?.task) continue;
    const box = new state.Token("task_box", "", 0);
    box.meta = t.meta;
    t.children?.unshift(box);
  }
}

function create(): MarkdownIt {
  const md = createParser({ html: true, breaks: true, linkify: true });
  const esc = md.utils.escapeHtml;
  // Only addresses that say so: "readme.md" in a sentence is not a website.
  md.linkify.set({ fuzzyLink: false, fuzzyEmail: false });
  md.use(footnote);
  md.block.ruler.before("fence", "math", mathBlock, { alt: ["paragraph", "blockquote", "list"] });
  md.block.ruler.before("fence", "comment", commentBlock, { alt: ["paragraph", "blockquote", "list"] });
  md.inline.ruler.before("link", "wikilink", wikilink);
  md.inline.ruler.before("link", "comment", comment);
  md.inline.ruler.before("emphasis", "highlight", highlight);
  md.inline.ruler.before("emphasis", "tag", tag);
  md.inline.ruler.before("escape", "math", mathInline);
  md.core.ruler.after("block", "callouts", callouts);
  md.core.ruler.after("callouts", "blocks_tasks", blocksAndTasks);
  md.core.ruler.after("inline", "checkboxes", checkboxes);

  const r = md.renderer.rules;
  const env = (e: unknown) => e as RenderEnv;
  r.wikilink = (t, i, _o, e) => {
    const target = t[i].content;
    const shown = metaOf(t[i]).label || target.replace(/^#\^?/, "").replace(/#\^?/g, " > ");
    return `<a class="internal${env(e).exists(target) ? "" : " unresolved"}" data-link="${esc(target)}" href="#">${esc(shown)}</a>`;
  };
  r.embed = (t, i) => embedHtml(esc, t[i].content, metaOf(t[i]).label);
  r.tag = (t, i) => `<a class="tag" data-tag="${esc(t[i].content.slice(1))}" href="#">${esc(t[i].content)}</a>`;
  r.math = (t, i) => {
    const { block, display } = metaOf(t[i]);
    const tag = block ? "div" : "span";
    return `<${tag} class="math" data-math="${display ? "display" : "inline"}">${esc(t[i].content)}</${tag}>`;
  };
  r.task_box = (t, i) => {
    const { task, line } = metaOf(t[i]);
    return `<span class="task-box" role="checkbox" tabindex="0" aria-checked="${task !== " "}" data-line="${line}"></span>`;
  };
  r.callout_open = (t, i) => {
    const { type, fold } = metaOf(t[i]);
    const cls = `class="callout" data-callout="${esc(type)}"`;
    return fold ? `<details ${cls}${fold === "+" ? " open" : ""}>` : `<div ${cls}>`;
  };
  r.callout_close = (t, i) => (metaOf(t[i]).fold ? "</details>" : "</div>");
  r.callout_title_open = (t, i) => (metaOf(t[i]).fold ? '<summary class="callout-title">' : '<div class="callout-title">');
  r.callout_title_close = (t, i) => (metaOf(t[i]).fold ? "</summary>" : "</div>");
  r.fence = (t, i) => {
    const lang = t[i].info.trim().split(/\s+/)[0] ?? "";
    return `<pre${lang ? ` data-lang="${esc(lang)}"` : ""}><code>${esc(t[i].content)}</code></pre>`;
  };
  r.table_open = () => '<div class="table-wrap"><table>';
  r.table_close = () => "</table></div>";
  r.image = (t, i) => {
    const src = attr(t[i], "src");
    const alt = t[i].content;
    if (!isRemote(src)) return embedHtml(esc, decodeUri(src), alt);
    const parts = alt.split("|");
    const size = parts.length > 1 ? parseSize(parts[parts.length - 1]) : null;
    const dims = size ? ` width="${size.width}"${size.height ? ` height="${size.height}"` : ""}` : "";
    return `<img src="${esc(src)}" alt="${esc(size ? parts.slice(0, -1).join("|") : alt)}" loading="lazy"${dims}>`;
  };
  r.link_open = (t, i, o, e, self) => {
    const href = attr(t[i], "href");
    if (!isRemote(href) && !href.startsWith("#fn")) {
      const target = decodeUri(href);
      t[i].attrSet("data-link", target);
      t[i].attrSet("class", `internal${env(e).exists(target) ? "" : " unresolved"}`);
      t[i].attrSet("href", "#");
    }
    return self.renderToken(t, i, o);
  };
  return md;
}

let md: MarkdownIt | null = null;

/** Not sanitized: only for `sanitize` in sanitize.ts. */
export function toHtml(text: string, env: Pick<RenderEnv, "exists" | "line">): string {
  md ??= create();
  return md.render(text, { ...env });
}
