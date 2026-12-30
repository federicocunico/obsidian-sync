import { describe, expect, it } from "vitest";
import { mayRead, parseRange, parseVaultUrl, PART, vaultResponse, type VaultFile } from "./vaultfile";

const CHUNK = 10;
const data = Uint8Array.from({ length: 35 }, (_, i) => i);
const piece = async (_: VaultFile, i: number) => (i * CHUNK < data.length ? data.slice(i * CHUNK, (i + 1) * CHUNK) : null);
const file: VaultFile = { vault: "v1", hash: "abc", size: 35, type: "video/mp4" };
const get = async (range: string | null, f = file) => {
  const r = await vaultResponse(f, range, piece, CHUNK);
  return { status: r.status, range: r.headers.get("Content-Range"), length: r.headers.get("Content-Length"), bytes: [...new Uint8Array(await r.arrayBuffer())], headers: r.headers };
};

describe("vault files from the service worker", () => {
  it("reads the address", () => {
    expect(parseVaultUrl("https://x.test/_vault/v-1/abc/My%20clip.MP4?size=35")).toEqual({ vault: "v-1", hash: "abc", size: 35, type: "video/mp4" });
    expect(parseVaultUrl("https://x.test/_vault/v-1/abc/a%ZZ.png?size=1")?.type).toBe("image/png");
    for (const bad of ["/_vault/v/abc/a.png", "/_vault/v/abc/a.png?size=-1", "/_vault/v/abc?size=1", "/_vault/../abc/x?size=1", "/_vault/v/a/b/c.png?size=1"]) {
      if (bad.endsWith("a.png")) expect(parseVaultUrl(`https://x.test${bad}`)?.size ?? 0).toBe(0);
      else expect(parseVaultUrl(`https://x.test${bad}`), bad).toBeNull();
    }
  });

  it("sends the whole file", async () => {
    const r = await get(null);
    expect([r.status, r.length, r.bytes]).toEqual([200, "35", [...data]]);
    expect(r.headers.get("Accept-Ranges")).toBe("bytes");
  });

  it.each([
    ["bytes=0-1", 0, 1],
    ["bytes=8-12", 8, 12],
    ["bytes=30-", 30, 34],
    ["bytes=30-99", 30, 34],
    ["bytes=-5", 30, 34],
    ["bytes=10-19", 10, 19],
  ])("sends a part: %s", async (range, from, to) => {
    const r = await get(range);
    expect([r.status, r.range, r.length]).toEqual([206, `bytes ${from}-${to}/35`, String(to - from + 1)]);
    expect(r.bytes).toEqual([...data.slice(from, to + 1)]);
  });

  it("limits an open range and refuses a wrong one", async () => {
    expect(parseRange("bytes=0-", PART * 3)).toEqual({ from: 0, to: PART - 1 });
    expect(await get("bytes=35-")).toMatchObject({ status: 416, range: "bytes */35" });
    expect(parseRange("lines=1-2", 35)).toBe("whole");
  });

  it("answers an empty file and a missing piece", async () => {
    expect(await get(null, { ...file, size: 0 })).toMatchObject({ status: 200, bytes: [] });
    expect(await get(null, { ...file, size: 45 })).toMatchObject({ status: 404 });
  });

  it("is never a page, a script or a frame", async () => {
    const r = (mode: string, destination: string, method = "GET") => mayRead({ mode, destination, method } as Request);
    expect(r("no-cors", "image") && r("no-cors", "video") && r("cors", "")).toBe(true);
    for (const [m, d] of [["navigate", "document"], ["navigate", "iframe"], ["no-cors", "script"], ["same-origin", "worker"], ["no-cors", "object"], ["no-cors", "style"]]) expect(r(m, d), d).toBe(false);
    expect(r("cors", "", "POST")).toBe(false);
    expect((await get(null)).headers.get("Content-Security-Policy")).toContain("sandbox");
  });
});
