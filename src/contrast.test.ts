// Appearance spec: both themes legible (WCAG contrast), every color tokenized.
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

const read = (path: string) => readFileSync(new URL(path, import.meta.url), "utf8").replace(/\r\n/g, "\n");
const css = read("./tokens.css");

function block(name: string): string {
  const m = css.match(new RegExp(`/\\* tokens:${name}:start \\*/([\\s\\S]*?)/\\* tokens:${name}:end \\*/`));
  if (!m) throw new Error(`token block ${name} not found`);
  return m[1];
}

function tokens(name: string): Map<string, string> {
  const out = new Map<string, string>();
  for (const m of block(name).matchAll(/--([\w-]+):\s*([^;]+);/g)) out.set(m[1], m[2].trim());
  return out;
}

function luminance(hex: string): number {
  const h = hex.replace("#", "");
  const full = h.length === 3 ? [...h].map((c) => c + c).join("") : h;
  const [r, g, b] = [0, 2, 4].map((i) => parseInt(full.slice(i, i + 2), 16) / 255)
    .map((c) => (c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

export function contrast(a: string, b: string): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

/** [text, background, minimum]: 4.5 for text, 3 for large text and UI shapes. */
const PAIRS: [string, string, number][] = [
  ["fg", "bg", 4.5], ["fg", "surface", 4.5], ["fg", "surface-2", 4.5],
  ["fg-2", "surface", 4.5], ["muted", "surface", 4.5], ["muted", "bg", 4.5],
  ["accent", "surface", 4.5], ["accent-fg", "accent", 4.5], ["accent-fg", "accent-hover", 4.5],
  ["accent-soft-fg", "accent-soft", 4.5],
  ["ok-fg", "ok-bg", 4.5], ["warn-fg", "warn-bg", 4.5], ["warn-fg", "warn-surface", 4.5],
  ["error-fg", "error-bg", 4.5], ["error-fg", "surface", 4.5], ["info-fg", "info-bg", 4.5],
  ["on-warn-solid", "warn-solid", 4.5], ["on-danger-solid", "danger-solid", 4.5], ["on-brand", "brand", 4.5],
  ["dropbox-fg", "dropbox-bg", 4.5], ["onedrive-fg", "onedrive-bg", 4.5],
  ["danger-solid", "surface", 3], ["warn-solid", "surface", 3], ["brand", "bg", 3], ["sync", "surface", 3],
];

describe("theme tokens", () => {
  const light = tokens("light");
  const dark = new Map([...light, ...tokens("dark")]);

  for (const [name, t] of [["light", light], ["dark", dark]] as const) {
    it(`${name} theme meets WCAG contrast`, () => {
      const bad = PAIRS.map(([f, b, min]) => ({ f, b, min, c: contrast(t.get(f)!, t.get(b)!) }))
        .filter((p) => !(p.c >= p.min))
        .map((p) => `${p.f} on ${p.b}: ${p.c.toFixed(2)} < ${p.min}`);
      expect(bad).toEqual([]);
    });
  }

  it("dark tokens override every light color token", () => {
    const colors = [...light].filter(([, v]) => /#|rgba?\(/.test(v)).map(([k]) => k);
    expect(colors.filter((k) => !tokens("dark").has(k))).toEqual([]);
  });

  it("forced dark equals system dark", () => {
    expect([...tokens("dark-forced")]).toEqual([...tokens("dark")]);
  });

  it.each(["./tokens.css", "./styles.css", "../mobile/src/styles.css"])("no color outside the token blocks: %s", (path) => {
    const rest = read(path).replace(/\/\* tokens:([\w-]+):start \*\/[\s\S]*?\/\* tokens:\1:end \*\//g, "");
    expect(rest.match(/#[0-9a-fA-F]{3,8}\b|rgba?\(|hsla?\(/g) ?? []).toEqual([]);
  });

  it("contrast math matches known values", () => {
    expect(contrast("#ffffff", "#000000")).toBeCloseTo(21, 1);
    expect(contrast("#777777", "#ffffff")).toBeCloseTo(4.48, 1);
  });
});
