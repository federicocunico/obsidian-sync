// mobile-notes spec: exact edits, names, links, search, rendering.
import { describe, expect, it } from "vitest";
import { headingKey, LinkIndex, parseLink, section } from "./links";
import { toHtml } from "./markdown";
import { nameProblem, notePath, title } from "./names";
import { fold, search, searchable } from "./search";
import { decode, encode, splitProperties, toggleTask } from "./text";

const enc = (s: string) => new TextEncoder().encode(s);
const dec = (b: Uint8Array) => new TextDecoder("utf-8", { ignoreBOM: true }).decode(b);
const edit = (original: string, change: (text: string) => string) => {
  const d = decode(enc(original))!;
  return dec(encode(d, change(d.text)));
};

describe("edits change only what was typed", () => {
  it("keeps Windows line endings", () => {
    expect(edit("one\r\ntwo\r\nthree\r\n", (t) => t.replace("two", "2"))).toBe("one\r\n2\r\nthree\r\n");
    expect(edit("one\r\ntwo", (t) => `${t}\nnew`)).toBe("one\r\ntwo\r\nnew");
  });

  it("keeps mixed line endings and the byte order mark", () => {
    const mixed = "\ufeffa\r\nb\nc\r\nd\re";
    expect(edit(mixed, (t) => t)).toBe(mixed);
    expect(edit(mixed, (t) => t.replace("b\nc", "b\nX\nc"))).toBe("\ufeffa\r\nb\nX\r\nc\r\nd\re");
    expect(edit(mixed, (t) => t.replace("a\n", ""))).toBe("\ufeffb\nc\r\nd\re");
  });

  it("round-trips any text unchanged", () => {
    for (const s of ["", "\n", "\r\n\r\n", "no end", "end\n", "\ufeff", "🎸\n\tè\r\n"]) expect(edit(s, (t) => t)).toBe(s);
  });

  it("refuses bytes that are not UTF-8", () => {
    expect(decode(new Uint8Array([0x63, 0xe8, 0x0a]))).toBeNull();
  });

  it("ticks one task", () => {
    const t = "- [ ] Milk\n- [ ] Bread\n> 1. [x] Done\n- [link](x)";
    expect(toggleTask(t, 1)).toBe(t.replace("[ ] Bread", "[x] Bread"));
    expect(toggleTask(t, 2)).toBe(t.replace("[x] Done", "[ ] Done"));
    expect(toggleTask(t, 3)).toBeNull();
    expect(toggleTask(t, 9)).toBeNull();
  });

  it("splits properties from the text", () => {
    expect(splitProperties("---\na: 1\n---\n# T")).toEqual({ yaml: "a: 1", body: "# T", line: 3 });
    expect(splitProperties("---\n---\nx")).toEqual({ yaml: "", body: "x", line: 2 });
    expect(splitProperties("text\n---\n")).toEqual({ yaml: null, body: "text\n---\n", line: 0 });
  });
});

describe("names", () => {
  it("refuses what Windows, macOS or Obsidian cannot use", () => {
    expect(nameProblem("Costs: 2027")).toContain(":");
    for (const n of ["", "  ", "a/b", "a\\b", "a*", "a?", 'a"', "a<", "a|b", "a#b", "a[b", "a^", ".hidden", "CON", "nul", "com1.x", "~$a", "a\tb", "x".repeat(250)]) expect(nameProblem(n), n).not.toBeNull();
    for (const n of ["Ideas", "Caffè 2027", "v1.2", "console", "a (2)", "日記"]) expect(nameProblem(n), n).toBeNull();
  });
  it("builds paths and titles", () => {
    expect(notePath("Work", " Ideas ")).toBe("Work/Ideas.md");
    expect(notePath("", "Ideas")).toBe("Ideas.md");
    expect([title("a/B.md"), title("a/p.png")]).toEqual(["B", "p.png"]);
  });
});

describe("links", () => {
  const ix = new LinkIndex(["plan.md", "clients/rossi.md", "clients/old/rossi.md", "archive/plan.md", "assets/map.png", "v1.2.md", "clients/notes.md", "caffè.md"]);
  it.each([
    ["Rossi", "plan.md", "clients/rossi.md"],
    ["Old/Rossi", "plan.md", "clients/old/rossi.md"],
    ["Plan", "archive/x.md", "plan.md"],
    ["notes", "clients/rossi.md", "clients/notes.md"],
    ["./Notes.md", "clients/rossi.md", "clients/notes.md"],
    ["../assets/map.png", "clients/rossi.md", "assets/map.png"],
    ["map.png", "clients/rossi.md", "assets/map.png"],
    ["v1.2", "plan.md", "v1.2.md"],
    ["/Clients/Rossi", "plan.md", "clients/rossi.md"],
    ["Caffe\u0300", "plan.md", "caffè.md"],
    ["", "Clients/Rossi.md", "clients/rossi.md"],
    ["Missing", "plan.md", null],
    ["ossi", "plan.md", null],
  ])("%s from %s", (target, from, found) => expect(ix.find(target, from)).toBe(found));

  it("reads anchors", () => {
    expect(parseLink("Rossi#Contacts")).toEqual({ target: "Rossi", anchor: "Contacts" });
    expect(parseLink("#A#B")).toEqual({ target: "", anchor: "B" });
    expect(parseLink("A#^id")).toEqual({ target: "A", anchor: "^id" });
    expect(headingKey("Costs: 2027!")).toBe(headingKey("costs 2027"));
  });

  it("cuts the embedded part of a note", () => {
    const n = "intro\n# A\na\n## A1\n```\n# not a heading\n```\nx\n# B\nb text ^b1\n\n- item ^i1";
    expect(section(n, "A")).toBe("# A\na\n## A1\n```\n# not a heading\n```\nx");
    expect(section(n, "A1")).toBe("## A1\n```\n# not a heading\n```\nx");
    expect(section(n, "^b1")).toBe("b text ^b1");
    expect(section(n, "^i1")).toBe("- item ^i1");
    expect(section(n, "None")).toBe(n);
  });
});

describe("search", () => {
  const notes = [
    searchable("trip.md", "Trip.md", `${"x ".repeat(100)}Lunch at Caffè Florian in Venice`),
    searchable("florian.md", "Florian.md", "a person"),
    searchable("other.md", "Other.md", "Florian was at the caffe"),
  ];
  it("ignores case and accents, and shows the passage", () => {
    const [h] = search(notes, "caffe florian");
    expect(h.path).toBe("Trip.md");
    expect(h.marks.map(([a, b]) => h.passage.slice(a, b))).toEqual(["Caffè Florian"]);
    expect(h.passage.length).toBeLessThanOrEqual(160);
  });
  it("puts names first and needs every word", () => {
    expect(search(notes, "florian").map((h) => h.path)).toEqual(["Florian.md", "Trip.md", "Other.md"].sort((a, b) => (a === "Florian.md" ? -1 : b === "Florian.md" ? 1 : a.length - b.length)));
    expect(search(notes, "florian missing")).toEqual([]);
    expect(search(notes, "  ")).toEqual([]);
  });
  it("folds one character to one character", () => {
    for (const s of ["İstanbul", "Straße", "🎸 Ünï", "ﬁ"]) expect(fold(s)).toHaveLength(s.length);
  });
});

describe("rendering", () => {
  const html = (text: string, line = 0) => toHtml(text, { exists: (t) => !t.startsWith("Missing"), line });

  it("links", () => {
    expect(html("[[Rossi#Contacts]]")).toContain('<a class="internal" data-link="Rossi#Contacts" href="#">Rossi &gt; Contacts</a>');
    expect(html("[[Rossi|the client]]")).toContain(">the client</a>");
    expect(html("[[Missing]]")).toContain("internal unresolved");
    expect(html("[x](My%20Note.md)")).toContain('data-link="My Note.md"');
    expect(html("[x](https://a.example/b)")).toContain('href="https://a.example/b"');
    expect(html("`[[code]]`")).not.toContain("data-link");
    expect(html("| a |\n|---|\n| [[Rossi\\|R]] |")).toContain('data-link="Rossi" href="#">R</a>');
  });

  it("embeds", () => {
    expect(html("![[map.png|200]]")).toMatch(/data-embed="map.png"[^>]*data-width="200"/);
    expect(html("![[map.png|A map|200x100]]")).toMatch(/data-alt="A map" data-width="200" data-height="100"/);
    expect(html("![alt](assets/my%20map.png)")).toContain('data-embed="assets/my map.png"');
    expect(html("![alt|50](https://a.example/i.png)")).toMatch(/<img src="https:\/\/a.example\/i.png" alt="alt"[^>]* width="50"/);
  });

  it("callouts", () => {
    const h = html("> [!warning] Deadline\n> Friday");
    expect(h).toMatch(/<div class="callout" data-callout="warning"><div class="callout-title">Deadline<\/div><p>Friday<\/p>\s*<\/div>/);
    expect(html("> [!note]")).toContain('<div class="callout-title">Note</div>');
    expect(html("> [!tip]- Closed\n> x")).toMatch(/^<details class="callout" data-callout="tip"><summary/);
    expect(html("> [!tip]+ Open\n> x")).toMatch(/^<details [^>]* open>/);
    expect(html("> [!a] A\n> > [!b] B\n> > x")).toMatch(/data-callout="a".*data-callout="b"/s);
    expect(html("> plain")).toContain("<blockquote>");
  });

  it("tasks know their line, also after properties", () => {
    const h = html("text\n\n- [ ] Milk\n- [x] Bread\n  - [ ] Rye", 4);
    expect([...h.matchAll(/aria-checked="(\w+)" data-line="(\d+)"/g)].map((m) => [m[1], m[2]])).toEqual([["false", "6"], ["true", "7"], ["false", "8"]]);
    expect(h).toContain('<li class="task done">');
    expect(html("- [link](a.md)")).not.toContain("task");
  });

  it("line breaks, highlights, tags, comments", () => {
    expect(html("a\nb")).toContain("<br>");
    expect(html("==**hi**== a == b")).toContain("<mark><strong>hi</strong></mark> a == b");
    expect(html("#work/2027 and #12 a#b")).toMatch(/<a class="tag" data-tag="work\/2027" href="#">#work\/2027<\/a> and #12 a#b/);
    expect(html("a %%hidden%% b\n\n%%\nhidden\n\nhidden\n%%\n\nend")).not.toContain("hidden");
    expect(html("# Heading")).toContain("<h1>");
  });

  it("math, not prices", () => {
    expect(html("$x^2$ and $$y$$")).toMatch(/data-math="inline">x\^2<.*data-math="display">y</);
    expect(html("$$\na < b\n$$")).toContain('<div class="math" data-math="display">a &lt; b</div>');
    expect(html("costs $5 and $10")).not.toContain("math");
  });

  it("code, unsupported blocks, tables, footnotes, block ids", () => {
    expect(html("```mermaid\ngraph TD\n```")).toBe('<pre data-lang="mermaid"><code>graph TD\n</code></pre>');
    expect(html("| a |\n|---|\n| b |")).toContain('<div class="table-wrap"><table>');
    expect(html("a[^1]\n\n[^1]: note")).toContain("footnote");
    expect(html("para ^abc")).toBe('<p data-block="abc">para</p>\n');
  });
});
