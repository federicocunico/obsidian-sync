// @vitest-environment jsdom
// mobile-app spec, "Notes cannot run code".
import { describe, expect, it } from "vitest";
import { toHtml } from "./markdown";
import { sanitize } from "./sanitize";

const show = (note: string): HTMLElement => {
  const el = document.createElement("div");
  el.append(sanitize(toHtml(note, { exists: () => true, line: 0 })));
  return el;
};

const ATTACKS = [
  "<script>window.hacked = 1</script>",
  "<img src=x onerror='window.hacked = 1'>",
  "<svg onload='window.hacked = 1'><script>window.hacked = 1</script></svg>",
  "<iframe srcdoc='<script>parent.hacked = 1</script>'></iframe>",
  "<a href='javascript:window.hacked = 1'>x</a>",
  "<a href=' java\nscript:window.hacked = 1'>x</a>",
  "[x](javascript:window.hacked=1)",
  "[x](data:text/html;base64,PHNjcmlwdD4=)",
  "<form action='https://evil.example'><input name=q><button>x</button></form>",
  "<style>body { display: none }</style>",
  "<p style='position:fixed;inset:0'>x</p>",
  "<math><mtext><table><mglyph><style><img src=x onerror=window.hacked=1></style></mglyph></table></mtext></math>",
  "<object data='x.html'></object><embed src='x.html'>",
  "<base href='https://evil.example/'><meta http-equiv=refresh content='0;url=https://evil.example'><link rel=stylesheet href=x>",
  "<details open ontoggle='window.hacked = 1'>x</details>",
  "[[x\" onclick=\"window.hacked=1]]",
  "![[x\" onerror=\"window.hacked=1|y\" onclick=\"z]]",
  "> [!x\" onclick=\"window.hacked=1] t",
  "```x\" onclick=\"window.hacked=1\ncode\n```",
  "$</span><img src=x onerror=window.hacked=1>$",
];

describe("sanitize", () => {
  it.each(ATTACKS)("defuses %s", (note) => {
    const el = show(`before\n\n${note}\n\nafter`);
    document.body.append(el);
    expect((window as unknown as { hacked?: number }).hacked).toBeUndefined();
    expect(el.querySelector("script,style,iframe,object,embed,form,input,button,svg,math,base,meta,link")).toBeNull();
    for (const x of el.querySelectorAll("*")) {
      for (const a of x.attributes) {
        expect(a.name.startsWith("on") || a.name === "style", `${x.tagName} ${a.name}`).toBe(false);
        if (a.name === "href" || a.name === "src") expect(a.value).not.toMatch(/^\s*(java\s*script|vbscript|data:text)/i);
      }
    }
    expect(el.textContent).toContain("before");
    expect(el.textContent).toContain("after");
    el.remove();
  });

  it("keeps harmless HTML and the app's own attributes", () => {
    const el = show("<b>bold</b> <kbd>K</kbd>\n\n- [ ] task\n\n[[Note]] ![[a.png|20]] [web](https://a.example)");
    expect(el.querySelector("b")?.textContent).toBe("bold");
    expect(el.querySelector(".task-box")?.getAttribute("data-line")).toBe("2");
    expect(el.querySelector("a.internal")?.getAttribute("data-link")).toBe("Note");
    expect(el.querySelector(".embed")?.getAttribute("data-width")).toBe("20");
    const web = el.querySelector<HTMLAnchorElement>('a[target="_blank"]')!;
    expect([web.getAttribute("href"), web.rel]).toEqual(["https://a.example", "noopener noreferrer"]);
  });

  it("treats a relative image in HTML as a file of the vault", () => {
    const img = show('<img src="assets/p.png">').querySelector("img")!;
    expect([img.hasAttribute("src"), img.getAttribute("data-embed")]).toEqual([false, "assets/p.png"]);
  });
});
