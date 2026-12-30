// mobile-account and mobile-sync specs: Dropbox client, login, content hash, fake Dropbox.
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { BUILT_IN_APP_KEY, HASH_BLOCK } from "../config";
import { FakeDropbox } from "../demo/fakedropbox";
import { DropboxClient, headerJson } from "./client";
import { blockHashes, contentHash, joinHashes } from "./hash";
import { challenge, finishLogin, readReturn, Session, startLogin, type KeyValue, type Login } from "./login";

const memory = (): KeyValue => {
  const m = new Map<string, string>();
  return { getItem: (k) => m.get(k) ?? null, setItem: (k, v) => void m.set(k, v), removeItem: (k) => void m.delete(k) };
};
const answer = (status: number, body: unknown) => (async () => new Response(JSON.stringify(body), { status })) as typeof fetch;

function setup(root = "/Obsidian") {
  const dbx = new FakeDropbox();
  const renewals: boolean[] = [];
  const waits: number[] = [];
  const client = new DropboxClient(
    { token: async (renew = false) => (renew && renewals.push(true), "t") },
    () => root,
    dbx.fetch,
    async (ms) => void waits.push(ms),
  );
  return { dbx, client, renewals, waits };
}

describe("content hash", () => {
  // Computed with Python's hashlib following Dropbox's description.
  it.each([
    [0, "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"],
    [5, "bc28a60c33a6f37c5bda604baa083a78afc1b70eb8ba19d779385c607c853ec6"],
    [HASH_BLOCK + 1, "5f858b62ccd88447586305aec6fd53c96747cfebf527cbba129a6dfed47d9624"],
  ])("of %i bytes", async (n, expected) => {
    expect(await contentHash(new Uint8Array(n).fill(97))).toBe(expected);
  });

  it("is the same from pieces", async () => {
    const data = new Uint8Array(HASH_BLOCK * 3 + 7).map((_, i) => i % 251);
    const pieces = [await blockHashes(data.slice(0, HASH_BLOCK * 2)), await blockHashes(data.slice(HASH_BLOCK * 2))];
    expect(await joinHashes(pieces)).toBe(await contentHash(data));
  });
});

describe("client", () => {
  it("renews the token once after a 401", async () => {
    const { dbx, client, renewals } = setup();
    let first = true;
    dbx.fault = () => (first ? ((first = false), "401") : null);
    expect((await client.account()).email).toContain("@example.com");
    expect(renewals).toEqual([true]);
  });

  it("asks for a new login when a renewed token is refused too", async () => {
    const { dbx, client } = setup();
    dbx.fault = () => "401";
    await expect(client.account()).rejects.toMatchObject({ kind: "auth" });
  });

  it("waits as long as Dropbox says", async () => {
    const { dbx, client, waits } = setup();
    dbx.retryAfter = "7";
    let n = 0;
    dbx.fault = () => (n++ < 2 ? "429" : null);
    await client.account();
    expect(waits).toEqual([7000, 7000]);
  });

  it("tells failures apart", async () => {
    const { dbx, client } = setup();
    const f = await dbx.put("/Obsidian/a.md", "one");
    const bytes = new TextEncoder().encode("two");
    await expect(client.upload("/Obsidian/a.md", bytes, "old", 0)).rejects.toMatchObject({ kind: "conflict" });
    await expect(client.upload("/Obsidian/a.md", bytes, null, 0)).rejects.toMatchObject({ kind: "conflict" });
    await expect(client.remove("/Obsidian/a.md", "old")).rejects.toMatchObject({ kind: "conflict" });
    await expect(client.remove("/Obsidian/none.md", "old")).rejects.toMatchObject({ kind: "not_found" });
    expect(await client.metadata("/Obsidian/none.md")).toBeNull();
    dbx.fault = () => "full";
    await expect(client.upload("/Obsidian/a.md", bytes, f.rev, 0)).rejects.toMatchObject({ kind: "no_space" });
    dbx.fault = () => "offline";
    await expect(client.account()).rejects.toMatchObject({ kind: "network" });
    dbx.fault = () => "500";
    await expect(client.account()).rejects.toMatchObject({ kind: "network" });
  });

  it("never sends a path outside the vault folder", async () => {
    const { dbx, client } = setup();
    const data = new Uint8Array();
    for (const p of ["/Photos/a.md", "/Obsidian2/a.md", "/Obsidian/../Photos/a.md", ""]) {
      await expect(client.upload(p, data, null, 0)).rejects.toMatchObject({ kind: "outside" });
      await expect(client.remove(p, "r")).rejects.toMatchObject({ kind: "outside" });
      await expect(client.metadata(p)).rejects.toMatchObject({ kind: "outside" });
      await expect(client.download({ path: p, rev: "r" })).rejects.toMatchObject({ kind: "outside" });
      expect(() => client.listAll(p)).toThrow();
    }
    expect(dbx.calls).toEqual([]);
  });

  it("downloads a part, also when the range is ignored", async () => {
    const { dbx, client } = setup();
    const f = await dbx.put("/Obsidian/v.bin", "0123456789");
    const file = { path: "/Obsidian/v.bin", rev: f.rev };
    expect(new TextDecoder().decode(await client.download(file, { from: 2, length: 3 }))).toBe("234");
    const whole = new DropboxClient({ token: async () => "t" }, () => "/Obsidian", (async () => new Response("0123456789")) as typeof fetch);
    expect(new TextDecoder().decode(await whole.download(file, { from: 2, length: 3 }))).toBe("234");
  });

  it("sends any file name in ASCII headers", () => {
    const s = headerJson({ path: "/Obsidian/Caffè 🎸.md" });
    expect(s).toMatch(/^[\x20-\x7e]*$/);
    expect(JSON.parse(s)).toEqual({ path: "/Obsidian/Caffè 🎸.md" });
  });
});

describe("login", () => {
  it("uses the same public app key as the desktop app", () => {
    const rust = readFileSync(new URL("../../../src-tauri/src/accounts/public_apps.rs", import.meta.url), "utf8");
    expect(rust).toContain(`DROPBOX_APP_KEY: &str = "${BUILT_IN_APP_KEY}"`);
  });

  it("asks for the needed permissions only, with PKCE and no secret", async () => {
    const store = memory();
    const q = new URL(await startLogin("https://app.example/", store)).searchParams;
    expect(q.get("scope")).toBe("account_info.read files.metadata.read files.content.read files.content.write");
    expect(q.get("token_access_type")).toBe("offline");
    expect(q.get("code_challenge_method")).toBe("S256");
    expect(q.get("redirect_uri")).toBe("https://app.example/");
    expect([...q.keys()].some((k) => k.includes("secret"))).toBe(false);
    // RFC 7636, appendix B.
    expect(await challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk")).toBe("E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
  });

  it("accepts only its own return", async () => {
    const store = memory();
    const state = new URL(await startLogin("https://app.example/", store, 0)).searchParams.get("state")!;
    expect(readReturn("", store, 1)).toBeNull();
    expect(readReturn(`?code=c&state=${state}`, store, 1)).toEqual({ code: "c" });
    expect(readReturn("?code=c&state=other", store, 1)).toHaveProperty("error");
    expect(readReturn(`?code=c&state=${state}`, store, 2 * 60 * 60_000)).toHaveProperty("error");
    expect(readReturn(`?error=access_denied&state=${state}`, store, 1)).toEqual({ error: "Access was not granted." });
    expect(readReturn("?code=c&state=x", memory(), 1)).toHaveProperty("error");
  });

  it("logs in with a pasted code, without a redirect address", async () => {
    const store = memory();
    const q = new URL(await startLogin(null, store)).searchParams;
    expect(q.has("redirect_uri")).toBe(false);
    let sent: URLSearchParams | undefined;
    const login = await finishLogin(" abc ", store, (async (_: unknown, init?: RequestInit) => {
      sent = init?.body as URLSearchParams;
      return new Response(JSON.stringify({ access_token: "a", refresh_token: "r", expires_in: 100, account_id: "id" }));
    }) as typeof fetch, 1000 + Date.now());
    expect(login).toMatchObject({ accessToken: "a", refreshToken: "r", accountId: "id" });
    expect(sent!.get("code")).toBe("abc");
    expect(sent!.has("redirect_uri")).toBe(false);
    expect(sent!.has("client_secret")).toBe(false);
  });

  it("says to get a new code when Dropbox refuses it", async () => {
    const store = memory();
    await startLogin(null, store);
    await expect(finishLogin("bad", store, answer(400, { error: "invalid_grant" }))).rejects.toThrow(/new one/);
  });

  const old: Login = { refreshToken: "r", accessToken: "old", expiresAt: 1000, accountId: "", email: "", name: "" };

  it("renews an expiring token once for many callers", async () => {
    let calls = 0;
    const s = new Session(old, async () => {}, (async () => {
      calls++;
      return new Response(JSON.stringify({ access_token: "new", expires_in: 14400 }));
    }) as typeof fetch, () => 0);
    expect(await Promise.all([s.token(), s.token(), s.token()])).toEqual(["new", "new", "new"]);
    expect(await s.token()).toBe("new");
    expect(calls).toBe(1);
  });

  it("asks for a new login when the access was revoked, not when offline", async () => {
    const revoked = new Session(old, async () => {}, answer(400, { error: "invalid_grant" }));
    await expect(revoked.token()).rejects.toMatchObject({ kind: "auth" });
    const offline = new Session(old, async () => {}, (async () => Promise.reject(new TypeError())) as typeof fetch);
    await expect(offline.token()).rejects.toMatchObject({ kind: "network" });
  });
});

describe("fake Dropbox", () => {
  it("lists changes from a cursor, in pages, and resets", async () => {
    const { dbx, client } = setup();
    dbx.pageSize = 2;
    await dbx.put("/Obsidian/W/a.md", "a");
    await dbx.put("/Obsidian/W/b.md", "b");
    let page = await client.listAll("/Obsidian/W");
    const seen = [...page.entries];
    while (page.has_more) seen.push(...(page = await client.listMore(page.cursor)).entries);
    expect(seen.map((e) => e.path_display)).toEqual(["/Obsidian/W", "/Obsidian/W/a.md", "/Obsidian/W/b.md"]);
    await dbx.put("/Obsidian/W/b.md", "b2");
    dbx.delete("/Obsidian/W/a.md");
    page = await client.listMore(page.cursor);
    expect(page.entries.map((e) => [e[".tag"], e.path_lower])).toEqual([["file", "/obsidian/w/b.md"], ["deleted", "/obsidian/w/a.md"]]);
    dbx.resetCursors();
    await expect(client.listMore(page.cursor)).rejects.toMatchObject({ kind: "reset" });
  });
});
