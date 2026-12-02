// project-docs spec: a release build contains no demo data or demo code path. `make check` and
// CI run `npm run build` before the tests; without a dist/ (plain `npm test`) this is skipped.
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { DEMO_MARKER } from "./fixtures";

const dist = join(process.cwd(), "dist");

describe.skipIf(!existsSync(dist))("production build", () => {
  it("contains no demo code or data", () => {
    const files = readdirSync(dist, { recursive: true, withFileTypes: true })
      .filter((f) => f.isFile() && /\.(js|html)$/.test(f.name))
      .map((f) => join(f.parentPath, f.name));
    expect(files.length).toBeGreaterThan(0);
    for (const f of files) {
      const text = readFileSync(f, "utf8");
      for (const needle of [DEMO_MARKER, "installDemo", "mockIPC", "alex.work@example.com"]) {
        expect(text.includes(needle), `${needle} in ${f}`).toBe(false);
      }
    }
  });
});
