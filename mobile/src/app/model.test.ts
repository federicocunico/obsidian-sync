import "fake-indexeddb/auto";
import { IDBFactory } from "fake-indexeddb";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { FAKE_ACCOUNT, FakeDropbox } from "../demo/fakedropbox";
import { Db } from "../store/db";
import { Model } from "./model";

const V = "/Obsidian/Work";
const enc = (s: string) => new TextEncoder().encode(s);
let dbx: FakeDropbox;
let db: Db;
let kv: Map<string, string>;

const start = () => Model.start({ db, fetch: dbx.fetch, storage: { getItem: (k) => kv.get(k) ?? null, setItem: (k, v) => void kv.set(k, v), removeItem: (k) => void kv.delete(k) } });
async function login(): Promise<Model> {
  const m = await start();
  await m.startLogin(null);
  await m.connect("code");
  return m;
}

beforeEach(async () => {
  dbx = new FakeDropbox();
  db = await Db.open("test", new IDBFactory());
  kv = new Map();
  await dbx.put(`${V}/.obsidian/app.json`, "{}");
  await dbx.put(`${V}/Plan.md`, "plan [[Trip]]");
  await dbx.put(`${V}/Trip.md`, "Caffè Florian");
  await dbx.put("/Obsidian/Plain folder/a.md", "a");
});

describe("account", () => {
  it("keeps the login for the next start", async () => {
    await login();
    const again = await start();
    expect(again.login?.email).toBe(FAKE_ACCOUNT.email);
  });

  it("refuses another account while vaults of the first are on the phone", async () => {
    const m = await login();
    await m.addVault({ name: "Work", path: V });
    const first = FAKE_ACCOUNT.account_id;
    FAKE_ACCOUNT.account_id = "dbid:other";
    try {
      await m.startLogin(null);
      await expect(m.connect("code")).rejects.toThrow(FAKE_ACCOUNT.email);
      expect(m.login?.accountId).toBe(first);
      expect(m.vaults).toHaveLength(1);
      await m.logout();
      await m.startLogin(null);
      await m.connect("code");
      expect(m.login?.accountId).toBe("dbid:other");
    } finally {
      FAKE_ACCOUNT.account_id = first;
    }
    m.runner.stop();
  });

  it("log out names what would be lost, removes everything here and nothing in Dropbox", async () => {
    const m = await login();
    const v = await m.addVault({ name: "Work", path: V });
    await m.runner.syncNow();
    dbx.fault = () => "offline";
    await m.change(v.id, "plan.md", () => enc("changed offline"));
    expect(await m.waiting()).toEqual(["Plan.md"]);
    await m.logout();
    dbx.fault = () => null;
    for (const s of ["kv", "vaults", "files", "texts", "edits", "chunks"] as const) expect(await db.all(s), s).toEqual([]);
    expect(m.login).toBeNull();
    expect(dbx.text(`${V}/Plan.md`)).toBe("plan [[Trip]]");
  });
});

describe("vaults", () => {
  it("offers only folders that Obsidian opened, and reports a missing vault folder", async () => {
    const m = await login();
    expect((await m.remoteVaults())?.map((v) => v.name)).toEqual(["Work"]);
    await m.setFolder("/Nowhere");
    expect(await m.remoteVaults()).toBeNull();
    m.runner.stop();
  });

  it("measures a vault before adding it, without the files left out on the phone", async () => {
    const m = await login();
    await dbx.put(`${V}/.trash/old.md`, "x".repeat(1000));
    vi.stubGlobal("navigator", { storage: { estimate: async () => ({ quota: 100, usage: 40 }), persist: async () => true } });
    expect(await m.measure({ name: "Work", path: V })).toEqual({ files: 2, bytes: 13 + 14, free: 60 });
    vi.unstubAllGlobals();
    m.runner.stop();
  });

  it("finds text offline, also after an edit, and puts the last opened note first", async () => {
    const m = await login();
    const { id } = await m.addVault({ name: "Work", path: V });
    await m.runner.syncNow();
    dbx.fault = () => "offline";
    expect((await m.searchNotes(id)).find((n) => n.key === "trip.md")?.text).toContain("Florian");
    await m.change(id, "trip.md", () => enc("Harbour"));
    expect((await m.searchNotes(id)).find((n) => n.key === "trip.md")?.text).toContain("Harbour");
    await m.opened(id, "plan.md");
    await new Promise((r) => setTimeout(r, 1100)); // Dropbox times have whole seconds
    await m.opened(id, "plan.md");
    expect((await m.recent(id))[0].key).toBe("plan.md");
    expect((await m.links(id)).find("Trip", "plan.md")).toBe("trip.md");
    m.runner.stop();
  });

  it("removes one vault from the phone only", async () => {
    const m = await login();
    const { id } = await m.addVault({ name: "Work", path: V });
    await m.runner.syncNow();
    await m.removeVault(id);
    expect(m.vaults).toEqual([]);
    expect(await db.all("texts")).toEqual([]);
    expect(dbx.files()).toHaveLength(4);
    m.runner.stop();
  });
});
