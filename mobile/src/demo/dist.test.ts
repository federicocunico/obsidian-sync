// mobile-app spec: the published phone app has no demo data, and sends nothing anywhere but to
// Dropbox. `make check` and CI build it before the tests; without dist-mobile/ this is skipped.
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join, relative } from "node:path";
import { describe, expect, it } from "vitest";
import { DEMO_MARKER } from "./demo";
import { FAKE_ACCOUNT } from "./fakedropbox";

const dist = join(process.cwd(), "dist-mobile");
const files = () => readdirSync(dist, { recursive: true, withFileTypes: true }).filter((f) => f.isFile()).map((f) => join(f.parentPath, f.name));

describe.skipIf(!existsSync(dist))("production build of the phone app", () => {
  it("contains no demo code or data", () => {
    const code = files().filter((f) => /\.(m?js|html)$/.test(f));
    expect(code.length).toBeGreaterThan(3);
    for (const f of code) {
      const text = readFileSync(f, "utf8");
      for (const needle of [DEMO_MARKER, FAKE_ACCOUNT.email, "FakeDropbox", "Lincoln-Petersen"]) expect(text.includes(needle), `${needle} in ${f}`).toBe(false);
    }
  });

  it("keeps every file of the app for offline use", () => {
    const sw = readFileSync(join(dist, "sw.js"), "utf8");
    const missing = files().map((f) => `/${relative(dist, f).replaceAll("\\", "/")}`).filter((f) => f !== "/sw.js" && !/\/cmaps\/|LICENSE/.test(f) && !sw.includes(f));
    expect(missing).toEqual([]);
  });
});

describe("rules of the published site (vercel.json)", () => {
  const config = JSON.parse(readFileSync(join(process.cwd(), "vercel.json"), "utf8")) as { headers: { source: string; headers: { key: string; value: string }[] }[]; functions?: unknown };
  const all = Object.fromEntries(config.headers.find((x) => x.source === "/(.*)")!.headers.map((x) => [x.key, x.value]));
  const csp = Object.fromEntries(all["Content-Security-Policy"].split("; ").map((d) => [d.split(" ")[0], d.split(" ").slice(1)]));

  it("scripts only from the app, requests only to Dropbox", () => {
    expect(csp["default-src"]).toEqual(["'none'"]);
    expect(csp["script-src"]).toEqual(["'self'"]);
    expect(csp["connect-src"]).toEqual(["'self'", "https://api.dropboxapi.com", "https://content.dropboxapi.com"]);
    for (const d of ["base-uri", "form-action", "frame-ancestors"]) expect(csp[d]).toEqual(["'none'"]);
    expect(all["Referrer-Policy"]).toBe("no-referrer");
  });

  it("has no functions", () => {
    expect(config.functions).toBeUndefined();
    expect(existsSync(join(process.cwd(), "api"))).toBe(false);
  });
});
