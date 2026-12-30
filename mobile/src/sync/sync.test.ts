// mobile-sync spec, against an in-memory Dropbox.
import { IDBFactory } from "fake-indexeddb";
import "fake-indexeddb/auto";
import { beforeEach, describe, expect, it } from "vitest";
import { HASH_BLOCK } from "../config";
import { FakeDropbox, type Fault } from "../demo/fakedropbox";
import { DropboxClient } from "../dropbox/client";
import { Db, NewerDatabase, type ChunkRec, type EditRec, type FileRec, type Vault } from "../store/db";
import { VaultStore, type Conflict } from "../store/vaultstore";
import { readAttachment, SyncEngine, type SyncEvent } from "./engine";
import { conflictName, isExcluded, originalOf } from "./names";
import { SyncRunner, type SyncState } from "./runner";

const CHUNK = HASH_BLOCK; // smallest valid piece
const enc = (s: string) => new TextEncoder().encode(s);
const dec = (b: Uint8Array | null | undefined) => (b ? new TextDecoder().decode(b) : null);
const W = "/Obsidian/Work";

/** Bytes that differ from piece to piece, so that swapped pieces are noticed. */
function pattern(size: number): Uint8Array<ArrayBuffer> {
  const out = new Uint8Array(size);
  for (let i = 0; i < size; i++) out[i] = i % 253;
  return out;
}

/** One phone. */
async function phone(dbx: FakeDropbox, name = "db", factory = new IDBFactory()) {
  const db = await Db.open(name, factory);
  const events: SyncEvent[] = [];
  const client = new DropboxClient({ token: async () => "t" }, () => "/Obsidian", dbx.fetch, async () => {});
  const engine = new SyncEngine(db, client, (e) => events.push(e), CHUNK);
  const vault: Vault = { id: "v", name: "Work", path: W, cursor: null, gen: 0, listing: false, addedAt: 1, syncedAt: null, gone: false };
  await db.put("vaults", vault);
  const store = new VaultStore(db, "v", CHUNK);
  return {
    db, events, client, engine, store, factory,
    async sync() {
      await engine.pull("v");
      await engine.push("v");
      await engine.fetchMissing("v");
    },
    text: async (path: string) => dec(await store.read(path.toLowerCase())),
    edits: () => db.all<EditRec>("edits", "v"),
    paths: async () => (await store.items()).filter((i) => i.kind !== "folder").map((i) => i.path).sort(),
    file: (path: string) => db.get<FileRec>("files", ["v", path.toLowerCase()]),
  };
}

let dbx: FakeDropbox;
beforeEach(() => {
  dbx = new FakeDropbox();
});
/** Requests since the last call, by endpoint. */
const calls = (endpoint: string) => {
  const l = dbx.calls.filter((c) => c.startsWith(endpoint));
  dbx.calls.length = 0;
  return l;
};
const failOnce = (endpoint: string, fault: Fault) => {
  let done = false;
  dbx.fault = (e) => (!done && e === endpoint ? ((done = true), fault) : null);
};

describe("names", () => {
  it.each([
    ["Plan.md", 1, "Plan.conflict1.md"],
    ["a.b/Plan v1.2.md", 2, "a.b/Plan v1.2.conflict2.md"],
    ["a.b/README", 1, "a.b/README.conflict1"],
    ["Plan.conflict1.md", 1, "Plan.conflict1.conflict1.md"],
  ])("copy of %s", (path, n, copy) => {
    expect(conflictName(path, n)).toBe(copy);
    expect(originalOf(copy)).toBe(path);
  });

  it("knows what is not a copy", () => {
    for (const p of ["Plan.md", "conflict1.md", ".conflict1", "Plan.conflict.md", "x.conflict1/Plan.md"]) expect(originalOf(p)).toBeNull();
  });

  it("leaves out Obsidian's settings, trash and system files", () => {
    for (const p of [".obsidian/app.json", ".trash/a.md", "a/.DS_Store", "Thumbs.db", "a/desktop.ini", "a/._b.md", "~$x.docx", "Icon\r", ".ogl-probe-1"]) expect(isExcluded(p), p).toBe(true);
    for (const p of ["a.md", "a/.obsidian/x.md", ".hidden/a.md", "Icon", "my.obsidian/a.md"]) expect(isExcluded(p), p).toBe(false);
  });
});

describe("database", () => {
  it("refuses data of a newer version without changing it", async () => {
    const f = new IDBFactory();
    (await Db.open("x", f, 2)).close();
    await expect(Db.open("x", f, 1)).rejects.toBeInstanceOf(NewerDatabase);
  });

  it("removes a vault and nothing else", async () => {
    await dbx.put(`${W}/a.md`, "a");
    await dbx.put(`${W}/p.png`, "png");
    const p = await phone(dbx);
    await p.sync();
    await p.db.put("files", { ...(await p.file("a.md"))!, vault: "v2" });
    const before = dbx.files();
    await p.db.tx(["vaults", "files", "texts", "edits", "chunks"], "readwrite", (t) => t.removeVault("v"));
    expect(await p.db.all("files")).toHaveLength(1);
    expect(await p.db.all("texts")).toHaveLength(0);
    expect(await p.db.all("chunks")).toHaveLength(0);
    expect(dbx.files()).toEqual(before);
  });
});

describe("pull and fetch", () => {
  it("downloads everything, notes first, without what is left out", async () => {
    await dbx.put(`${W}/small.png`, "x");
    const note = await dbx.put(`${W}/Sub/Long note.md`, "text ".repeat(100));
    await dbx.put(`${W}/.obsidian/app.json`, "{}");
    const p = await phone(dbx);
    await p.sync();
    const downloads = calls("files/download");
    expect(downloads).toHaveLength(2);
    expect(downloads[0]).toContain(note.rev);
    expect(await p.paths()).toEqual(["Sub/Long note.md", "small.png"]);
    expect(await p.text("Sub/Long note.md")).toContain("text");
    expect(dec(await readAttachment(p.db, (await p.file("small.png"))!, CHUNK))).toBe("x");
  });

  it("continues a large file after an interruption", async () => {
    const data = pattern(CHUNK * 3 + 10);
    await dbx.put(`${W}/video.mp4`, data);
    const p = await phone(dbx);
    await p.engine.pull("v");
    let n = 0;
    dbx.fault = (e) => (e === "files/download" && ++n === 3 ? "offline" : null);
    await expect(p.engine.fetchMissing("v")).rejects.toMatchObject({ kind: "network" });
    calls("");
    dbx.fault = () => null;
    await p.engine.fetchMissing("v");
    expect(calls("files/download")).toHaveLength(2);
    // Compared as buffers: `toEqual` takes seconds on millions of bytes.
    expect(Buffer.compare((await readAttachment(p.db, (await p.file("video.mp4"))!, CHUNK))!, data)).toBe(0);
  });

  it("stops between pieces when something urgent waits", async () => {
    await dbx.put(`${W}/video.mp4`, new Uint8Array(CHUNK * 2));
    const p = await phone(dbx);
    await p.engine.pull("v");
    let n = 0;
    expect(await p.engine.fetchMissing("v", () => ++n > 2)).toBe("paused");
    expect(await p.engine.fetchMissing("v")).toBe("done");
    expect((await p.file("video.mp4"))!.state).toBe("ready");
  });

  it("downloads only what changed, and removes what was deleted", async () => {
    await dbx.put(`${W}/a.md`, "a");
    await dbx.put(`${W}/b.md`, "b");
    await dbx.put(`${W}/Dir/c.png`, "c");
    const p = await phone(dbx);
    await p.sync();
    calls("");
    await dbx.put(`${W}/a.md`, "a2");
    dbx.delete(`${W}/Dir`);
    await p.sync();
    expect(calls("files/download")).toHaveLength(1);
    expect(await p.text("a.md")).toBe("a2");
    expect(await p.paths()).toEqual(["a.md", "b.md"]);
    expect(await p.db.all<ChunkRec>("chunks")).toHaveLength(0);
  });

  it("reads the whole list again after a reset, in pages, keeping edits", async () => {
    dbx.pageSize = 2;
    for (const n of ["a", "b", "c", "d"]) await dbx.put(`${W}/${n}.md`, n);
    const p = await phone(dbx);
    await p.sync();
    await p.store.save("b.md", enc("mine"));
    dbx.delete(`${W}/d.md`);
    await dbx.put(`${W}/c.md`, "c2");
    dbx.resetCursors();
    calls("");
    await p.sync();
    expect(calls("files/download")).toHaveLength(1);
    expect(await p.paths()).toEqual(["a.md", "b.md", "c.md"]);
    expect(dbx.text(`${W}/b.md`)).toBe("mine");
  });

  it("keeps a full list right when the app is stopped in the middle", async () => {
    dbx.pageSize = 2;
    for (const n of ["a", "b", "c", "d"]) await dbx.put(`${W}/${n}.md`, n);
    const p = await phone(dbx);
    await p.sync();
    dbx.delete(`${W}/d.md`);
    dbx.resetCursors();
    let n = 0;
    dbx.fault = (e) => (e === "files/list_folder/continue" && ++n === 2 ? "offline" : null);
    await expect(p.sync()).rejects.toMatchObject({ kind: "network" });
    dbx.fault = () => null;
    await p.sync();
    expect(await p.paths()).toEqual(["a.md", "b.md", "c.md"]);
  });

  it("does not store content twice, and keeps it while a file still uses it", async () => {
    await dbx.put(`${W}/a.png`, "same");
    await dbx.put(`${W}/b.png`, "same");
    const p = await phone(dbx);
    await p.sync();
    expect(await p.db.all("chunks")).toHaveLength(1);
    dbx.delete(`${W}/a.png`);
    await p.sync();
    expect(dec(await p.store.readFile("b.png"))).toBe("same");
  });

  it("keeps the phone's copy when the vault's folder disappears", async () => {
    await dbx.put(`${W}/a.md`, "a");
    const p = await phone(dbx);
    await p.sync();
    dbx.delete(W);
    await p.sync();
    expect((await p.db.get<Vault>("vaults", "v"))!.gone).toBe(true);
    expect(await p.text("a.md")).toBe("a");
  });

  it("lists a file that cannot be downloaded and goes on", async () => {
    await dbx.put(`${W}/a.png`, "aa");
    await dbx.put(`${W}/b.png`, "bbb");
    const p = await phone(dbx);
    await p.engine.pull("v");
    const rec = (await p.file("a.png"))!;
    await p.db.put("files", { ...rec, hash: "0".repeat(64) });
    await p.engine.fetchMissing("v");
    expect((await p.file("a.png"))!).toMatchObject({ state: "failed", error: "The downloaded file was damaged" });
    expect((await p.file("b.png"))!.state).toBe("ready");
  });

  it("finds names written with separate accents", async () => {
    await dbx.put(`${W}/Caffe\u0300.md`, "x");
    const p = await phone(dbx);
    await p.sync();
    expect(await p.text("caff\u00e8.md")).toBe("x");
    await p.store.save("Caff\u00e8.md", enc("y"));
    await p.sync();
    expect(dbx.files()).toEqual([`${W}/Caffe\u0300.md`]);
    expect(dbx.text(`${W}/Caffe\u0300.md`)).toBe("y");
  });
});

describe("push", () => {
  async function withNote(text = "base") {
    await dbx.put(`${W}/Plan.md`, text);
    const p = await phone(dbx);
    await p.sync();
    calls("");
    return p;
  }

  it("uploads an edit with its time", async () => {
    const p = await withNote();
    expect(await p.store.save("Plan.md", enc("mine"))).toBe(true);
    expect((await p.store.items()).find((i) => i.key === "plan.md")!.pending).toBe(true);
    await p.sync();
    expect(dbx.text(`${W}/Plan.md`)).toBe("mine");
    expect(await p.edits()).toEqual([]);
    expect(await p.text("Plan.md")).toBe("mine");
    await p.sync();
    expect(calls("files/download")).toEqual([]);
  });

  it("uploads nothing when nothing was typed, or when it was undone", async () => {
    const p = await withNote();
    expect(await p.store.save("Plan.md", enc("base"))).toBe(false);
    await p.store.save("Plan.md", enc("x"));
    await p.store.save("Plan.md", enc("base"));
    expect(await p.edits()).toEqual([]);
  });

  it("keeps both versions when the note changed elsewhere", async () => {
    const p = await withNote();
    await p.store.save("Plan.md", enc("phone"));
    await dbx.put(`${W}/Plan.md`, "computer");
    await p.sync();
    expect(dbx.text(`${W}/Plan.md`)).toBe("computer");
    expect(dbx.text(`${W}/Plan.conflict1.md`)).toBe("phone");
    expect(await p.text("Plan.md")).toBe("computer");
    expect(await p.text("Plan.conflict1.md")).toBe("phone");
    expect(p.events).toContainEqual({ type: "conflict", vault: "v", path: "Plan.md", key: "plan.md", copy: "Plan.conflict1.md", copyKey: "plan.conflict1.md" });
    expect(await p.edits()).toEqual([]);
  });

  it("detects a change that arrives between the list and the upload", async () => {
    const p = await withNote();
    await p.store.save("Plan.md", enc("phone"));
    await p.engine.pull("v");
    await dbx.put(`${W}/Plan.md`, "computer");
    await p.engine.push("v");
    await p.sync();
    expect([dbx.text(`${W}/Plan.md`), dbx.text(`${W}/Plan.conflict1.md`)]).toEqual(["computer", "phone"]);
    expect(await p.text("Plan.md")).toBe("computer");
  });

  it("takes the next free number for the copy", async () => {
    const p = await withNote();
    await dbx.put(`${W}/Plan.conflict1.md`, "old copy");
    await p.sync();
    await dbx.put(`${W}/Plan.conflict2.md`, "not seen yet");
    await p.store.save("Plan.md", enc("phone"));
    await dbx.put(`${W}/Plan.md`, "computer");
    await p.engine.push("v");
    expect(dbx.text(`${W}/Plan.conflict1.md`)).toBe("old copy");
    expect(dbx.text(`${W}/Plan.conflict2.md`)).toBe("not seen yet");
    expect(dbx.text(`${W}/Plan.conflict3.md`)).toBe("phone");
  });

  it("makes no copy when both sides made the same change", async () => {
    const p = await withNote();
    await p.store.save("Plan.md", enc("same"));
    await dbx.put(`${W}/Plan.md`, "same");
    await p.sync();
    expect(dbx.files()).toEqual([`${W}/Plan.md`]);
    expect(await p.edits()).toEqual([]);
  });

  it("makes no copy when Dropbox's answer was lost", async () => {
    const p = await withNote();
    await p.store.save("Plan.md", enc("one"));
    failOnce("files/upload", "lost");
    await expect(p.sync()).rejects.toMatchObject({ kind: "network" });
    // Typed on before the next attempt.
    await p.store.save("Plan.md", enc("one two"));
    await p.sync();
    expect(dbx.files()).toEqual([`${W}/Plan.md`]);
    expect(dbx.text(`${W}/Plan.md`)).toBe("one two");
  });

  it("sends an undo when the undone text may already be in Dropbox", async () => {
    const p = await withNote();
    await p.store.save("Plan.md", enc("typo"));
    failOnce("files/upload", "lost");
    await expect(p.sync()).rejects.toThrow();
    await p.store.save("Plan.md", enc("base"));
    await p.sync();
    expect(dbx.text(`${W}/Plan.md`)).toBe("base");
    expect(dbx.files()).toHaveLength(1);
  });

  it("makes one copy when the answer to the copy's upload was lost", async () => {
    const p = await withNote();
    await p.store.save("Plan.md", enc("phone"));
    await dbx.put(`${W}/Plan.md`, "computer");
    dbx.fault = (e, path) => (e === "files/upload" && path.includes("conflict") ? "lost" : null);
    await expect(p.sync()).rejects.toThrow();
    dbx.fault = () => null;
    await p.sync();
    expect(dbx.files()).toEqual([`${W}/Plan.conflict1.md`, `${W}/Plan.md`]);
  });

  it("keeps what was typed during the upload", async () => {
    const p = await withNote();
    await p.store.save("Plan.md", enc("a"));
    let typed = false;
    dbx.fault = (e) => {
      if (e === "files/upload" && !typed) {
        typed = true;
        void p.store.save("Plan.md", enc("ab"));
      }
      return null;
    };
    await p.sync();
    expect(await p.text("Plan.md")).toBe("ab");
    await p.sync();
    expect(dbx.text(`${W}/Plan.md`)).toBe("ab");
    expect(dbx.files()).toHaveLength(1);
  });

  it("moves what is being typed to the copy", async () => {
    const p = await withNote();
    await p.store.save("Plan.md", enc("a"));
    await dbx.put(`${W}/Plan.md`, "computer");
    dbx.fault = (e, path) => {
      if (e === "files/upload" && path.includes("conflict1")) void p.store.save("Plan.md", enc("ab"));
      return null;
    };
    await p.engine.push("v");
    dbx.fault = () => null;
    await p.sync();
    expect(dbx.text(`${W}/Plan.conflict1.md`)).toBe("ab");
    expect(dbx.text(`${W}/Plan.md`)).toBe("computer");
    expect(dbx.files()).toHaveLength(2);
  });

  it("starts from the text the user saw, not from one still downloading", async () => {
    const p = await withNote();
    await dbx.put(`${W}/Plan.md`, "computer");
    await p.engine.pull("v");
    await p.store.save("Plan.md", enc("base + phone"));
    await p.sync();
    expect([dbx.text(`${W}/Plan.md`), dbx.text(`${W}/Plan.conflict1.md`)]).toEqual(["computer", "base + phone"]);
  });

  it("starts from the text open in the editor, not from one that arrived meanwhile", async () => {
    const p = await withNote();
    const seen = (await p.store.open("plan.md"))!;
    await dbx.put(`${W}/Plan.md`, "computer");
    await p.sync();
    expect(await p.text("Plan.md")).toBe("computer");
    await p.store.save("Plan.md", enc("base + phone"), seen);
    await p.sync();
    expect([dbx.text(`${W}/Plan.md`), dbx.text(`${W}/Plan.conflict1.md`)]).toEqual(["computer", "base + phone"]);
  });

  it("goes on typing after an upload without a conflict", async () => {
    const p = await withNote();
    const first = (await p.store.open("plan.md"))!;
    await p.store.save("Plan.md", enc("a"), first);
    await p.sync();
    await p.store.save("Plan.md", enc("ab"), { bytes: enc("a"), rev: first.rev });
    await p.sync();
    expect(dbx.text(`${W}/Plan.md`)).toBe("ab");
    expect(dbx.files()).toHaveLength(1);
  });

  it("changes a note in one step", async () => {
    const p = await withNote("- [ ] a");
    expect(await p.store.change("plan.md", () => enc("- [x] a"))).toBe(true);
    expect(await p.store.change("plan.md", () => null)).toBe(false);
    await p.sync();
    expect(dbx.text(`${W}/Plan.md`)).toBe("- [x] a");
  });

  it("an edit wins over a deletion elsewhere", async () => {
    const p = await withNote();
    await p.store.save("Plan.md", enc("phone"));
    dbx.delete(`${W}/Plan.md`);
    await p.sync();
    expect(dbx.text(`${W}/Plan.md`)).toBe("phone");
    expect(dbx.files()).toHaveLength(1);
  });

  it("an edit elsewhere wins over a deletion on the phone", async () => {
    const p = await withNote();
    await p.store.remove("plan.md");
    expect(await p.paths()).toEqual([]);
    await dbx.put(`${W}/Plan.md`, "computer");
    await p.sync();
    expect(dbx.text(`${W}/Plan.md`)).toBe("computer");
    expect(await p.text("Plan.md")).toBe("computer");
    expect(p.events).toContainEqual({ type: "deletion_dropped", vault: "v", path: "Plan.md" });
  });

  it("deletes a note, also after a lost answer", async () => {
    const p = await withNote();
    await p.store.remove("plan.md");
    failOnce("files/delete_v2", "lost");
    await expect(p.sync()).rejects.toThrow();
    await p.sync();
    expect(dbx.files()).toEqual([]);
    expect(await p.edits()).toEqual([]);
  });

  it("creates, and forgets a new note deleted before it was sent", async () => {
    const p = await withNote();
    expect(await p.store.create("New/Ideas.md", enc("hi"))).toBe(true);
    expect(await p.store.create("new/ideas.md")).toBe(false);
    expect(await p.store.create("plan.md")).toBe(false);
    await p.store.create("Temp.md");
    await p.store.remove("temp.md");
    await p.sync();
    expect(dbx.files()).toEqual([`${W}/New/Ideas.md`, `${W}/Plan.md`]);
  });

  it("creates a note where another device created one", async () => {
    const p = await withNote();
    await p.store.create("Ideas.md", enc("phone"));
    await dbx.put(`${W}/Ideas.md`, "computer");
    await p.sync();
    expect([dbx.text(`${W}/Ideas.md`), dbx.text(`${W}/Ideas.conflict1.md`)]).toEqual(["computer", "phone"]);
  });

  it("creates again a note deleted a moment before", async () => {
    const p = await withNote();
    await p.store.remove("plan.md");
    expect(await p.store.create("Plan.md", enc("again"))).toBe(true);
    await p.sync();
    expect(dbx.text(`${W}/Plan.md`)).toBe("again");
    expect(dbx.files()).toHaveLength(1);
  });

  it("keeps the edit when Dropbox is full, and still downloads", async () => {
    const p = await withNote();
    await p.store.save("Plan.md", enc("phone"));
    await dbx.put(`${W}/b.md`, "b");
    dbx.fault = (e) => (e === "files/upload" ? "full" : null);
    await p.engine.pull("v");
    await expect(p.engine.push("v")).rejects.toThrow("Your Dropbox is full");
    await p.engine.fetchMissing("v");
    expect((await p.edits())[0].error).toBe("Your Dropbox is full");
    expect(await p.text("b.md")).toBe("b");
    dbx.fault = () => null;
    await p.sync();
    expect(dbx.text(`${W}/Plan.md`)).toBe("phone");
  });
});

describe("conflicts", () => {
  const list = async (p: Awaited<ReturnType<typeof phone>>): Promise<Conflict[]> => VaultStore.conflicts(await p.store.items());

  it("keeps the copy", async () => {
    await dbx.put(`${W}/Plan.md`, "note");
    await dbx.put(`${W}/Plan.conflict1.md`, "copy");
    const p = await phone(dbx);
    await p.sync();
    const [c] = await list(p);
    expect([c.path, c.note!.path, c.copies.map((x) => x.path)]).toEqual(["Plan.md", "Plan.md", ["Plan.conflict1.md"]]);
    await p.store.resolve(c, c.copies[0], [c.note!]);
    expect(await list(p)).toEqual([]);
    await p.sync();
    expect(dbx.files()).toEqual([`${W}/Plan.md`]);
    expect(dbx.text(`${W}/Plan.md`)).toBe("copy");
  });

  it("keeps the note", async () => {
    await dbx.put(`${W}/Plan.md`, "note");
    await dbx.put(`${W}/Plan.conflict1.md`, "copy");
    const p = await phone(dbx);
    await p.sync();
    const [c] = await list(p);
    await p.store.resolve(c, c.note!, [c.copies[0]]);
    await p.sync();
    expect(dbx.files()).toEqual([`${W}/Plan.md`]);
    expect(dbx.text(`${W}/Plan.md`)).toBe("note");
  });

  it("turns one of the desktop's two copies into the note", async () => {
    await dbx.put(`${W}/Plan.conflict1.md`, "one");
    await dbx.put(`${W}/Plan.conflict2.md`, "two");
    const p = await phone(dbx);
    await p.sync();
    const [c] = await list(p);
    expect(c.note).toBeNull();
    await p.store.resolve(c, c.copies[1], [c.copies[0]]);
    await p.sync();
    expect(dbx.files()).toEqual([`${W}/Plan.md`]);
    expect(dbx.text(`${W}/Plan.md`)).toBe("two");
  });

  it("works for attachments", async () => {
    await dbx.put(`${W}/p.png`, "one");
    await dbx.put(`${W}/p.conflict1.png`, "two");
    const p = await phone(dbx);
    await p.sync();
    const [c] = await list(p);
    await p.store.resolve(c, c.copies[0], [c.note!]);
    await p.sync();
    expect(dbx.files()).toEqual([`${W}/p.png`]);
    expect(dbx.text(`${W}/p.png`)).toBe("two");
    expect(dec(await p.store.readFile("p.png"))).toBe("two");
  });

  it("deletes the copy only once its text is in the note", async () => {
    await dbx.put(`${W}/Plan.md`, "note");
    await dbx.put(`${W}/Plan.conflict1.md`, "copy");
    const p = await phone(dbx);
    await p.sync();
    const [c] = await list(p);
    await p.store.resolve(c, c.copies[0], [c.note!]);
    dbx.fault = (e) => (e === "files/upload" ? "full" : null);
    await expect(p.sync()).rejects.toThrow();
    expect(dbx.text(`${W}/Plan.conflict1.md`)).toBe("copy");
    dbx.fault = () => null;
    await p.sync();
    expect(dbx.files()).toEqual([`${W}/Plan.md`]);
  });
});

describe("runner", () => {
  async function running(p: Awaited<ReturnType<typeof phone>>, online = () => true) {
    const timers: { fn: () => void; ms: number }[] = [];
    const states: SyncState[] = [];
    let held = 0;
    let most = 0;
    const r = new SyncRunner(p.db, p.engine, (s) => states.push(s), {
      set: (fn, ms) => timers[timers.push({ fn, ms }) - 1],
      clear: (id) => void (timers.includes(id as never) && timers.splice(timers.indexOf(id as never), 1)),
    }, async (body) => {
      most = Math.max(most, ++held);
      try {
        return await body();
      } finally {
        held--;
      }
    }, online);
    return { r, timers, states, most: () => most };
  }

  it("syncs at start and then every minute", async () => {
    await dbx.put(`${W}/a.md`, "a");
    const p = await phone(dbx);
    const { r, timers } = await running(p);
    r.start();
    await r.request();
    expect(await p.text("a.md")).toBe("a");
    expect(timers.map((t) => t.ms)).toEqual([60_000]);
    expect((await p.db.get<Vault>("vaults", "v"))!.syncedAt).toBeGreaterThan(0);
    r.stop();
    expect(timers).toEqual([]);
  });

  it("runs one sync at a time and once more for requests meanwhile", async () => {
    const p = await phone(dbx);
    dbx.mkdir(W);
    const { r, most } = await running(p);
    await Promise.all([r.syncNow(), r.syncNow(), r.syncNow()]);
    expect(most()).toBe(1);
    expect(calls("files/list_folder").length).toBeLessThanOrEqual(2);
  });

  it("uploads an edit before the rest of a long download", async () => {
    await dbx.put(`${W}/a.md`, "a");
    await dbx.put(`${W}/video.mp4`, new Uint8Array(CHUNK * 3));
    const p = await phone(dbx);
    const { r } = await running(p);
    let typed = false;
    dbx.fault = (e, path) => {
      if (e === "files/download" && !typed && path && dbx.calls.filter((c) => c.startsWith("files/download")).length === 2) {
        typed = true;
        void p.store.save("a.md", enc("b")).then(() => r.request());
      }
      return null;
    };
    await r.syncNow();
    const order = dbx.calls.map((c) => c.split(" ")[0]);
    expect(order.indexOf("files/upload")).toBeLessThan(order.lastIndexOf("files/download"));
    expect(dbx.text(`${W}/a.md`)).toBe("b");
    expect((await p.file("video.mp4"))!.state).toBe("ready");
  });

  it("waits longer after each network failure, then recovers", async () => {
    dbx.mkdir(W);
    const p = await phone(dbx);
    const { r, timers } = await running(p);
    r.start();
    dbx.fault = () => "offline";
    const waits: number[] = [];
    for (let i = 0; i < 8; i++) {
      await r.request();
      waits.push(timers[0].ms);
    }
    expect(waits[0]).toBeLessThan(10_000);
    expect(waits.slice(-4)).toEqual([60_000, 60_000, 60_000, 60_000]);
    expect(waits).toEqual([...waits].sort((a, b) => a - b));
    expect(r.state.offline).toBe(true);
    dbx.fault = () => null;
    await r.request();
    expect(r.state).toMatchObject({ offline: false, phase: "idle", errors: {} });
  });

  it("asks for a login, keeps edits, and sends them afterwards", async () => {
    await dbx.put(`${W}/a.md`, "a");
    const p = await phone(dbx);
    await p.sync();
    await p.store.save("a.md", enc("b"));
    const { r } = await running(p);
    dbx.fault = () => "401";
    await r.syncNow();
    expect(r.state.needsLogin).toBe(true);
    expect(await p.text("a.md")).toBe("b");
    dbx.fault = () => null;
    await r.syncNow();
    expect(r.state.needsLogin).toBe(false);
    expect(dbx.text(`${W}/a.md`)).toBe("b");
  });

  it("explains a full Dropbox and still downloads", async () => {
    await dbx.put(`${W}/a.md`, "a");
    const p = await phone(dbx);
    await p.sync();
    await p.store.save("a.md", enc("b"));
    await dbx.put(`${W}/c.md`, "c");
    dbx.fault = (e) => (e === "files/upload" ? "full" : null);
    const { r } = await running(p);
    await r.syncNow();
    expect(r.state.errors).toEqual({ v: "Your Dropbox is full" });
    expect(await p.text("c.md")).toBe("c");
  });

  it("does not try without a connection", async () => {
    const p = await phone(dbx);
    const { r } = await running(p, () => false);
    await r.syncNow();
    expect(dbx.calls).toEqual([]);
    expect(r.state.offline).toBe(true);
  });
});

/** Small repeatable random numbers. */
function mulberry(seed: number) {
  return () => {
    seed = (seed + 0x6d2b79f5) | 0;
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

describe("two devices", () => {
  // Texts are unique. A text may disappear only when a later edit started from it (it was seen and
  // replaced) or it was deleted by someone who saw it.
  it("lose no text in 500 random histories", async () => {
    for (let seed = 1; seed <= 500; seed++) {
      const rnd = mulberry(seed);
      const pick = <T>(l: T[]): T => l[Math.floor(rnd() * l.length)];
      const box = new FakeDropbox();
      await box.put(`${W}/a.md`, "start-a");
      await box.put(`${W}/b.md`, "start-b");
      const phones = [await phone(box, "p0"), await phone(box, "p1")];
      const replaced = new Set<string>();
      const written = new Set(["start-a", "start-b"]);
      let n = 0;
      for (let step = 0; step < 25; step++) {
        const i = Math.floor(rnd() * 2);
        const p = phones[i];
        const items = (await p.store.items()).filter((x) => x.kind === "note" && x.ready);
        const r = rnd();
        if (r < 0.4) {
          const path = rnd() < 0.8 && items.length ? pick(items).path : `${pick(["a", "b", "c"])}.md`;
          const seen = await p.text(path);
          const text = `t${seed}-${++n}`;
          if (seen === null) {
            if (await p.store.create(path, enc(text))) written.add(text);
          } else {
            await p.store.save(path, enc(text));
            written.add(text);
            replaced.add(seen);
          }
        } else if (r < 0.5 && items.length) {
          const it = pick(items);
          const seen = await p.text(it.key);
          await p.store.remove(it.key);
          if (seen) replaced.add(seen);
        } else {
          box.fault = () => (rnd() < 0.12 ? (rnd() < 0.5 ? "lost" : "offline") : null);
          await p.sync().catch((e) => {
            if (e.kind !== "network") throw e;
          });
          box.fault = () => null;
          if (rnd() < 0.2) {
            // The app was closed and opened again.
            p.db.close();
            phones[i] = await reopen(box, `p${i}`, p.factory);
          }
        }
      }
      for (let k = 0; k < 3; k++) for (const p of phones) await p.sync();
      const final = new Set(box.files().map((f) => box.text(f)));
      const lost = [...written].filter((t) => !final.has(t) && !replaced.has(t));
      expect(lost, `seed ${seed}`).toEqual([]);
      for (const p of phones) {
        expect(await p.edits(), `seed ${seed}`).toEqual([]);
        expect((await p.paths()).map((x) => `${W}/${x}`), `seed ${seed}`).toEqual(box.files());
        for (const f of await p.paths()) expect(await p.text(f), `seed ${seed} ${f}`).toBe(box.text(`${W}/${f}`));
      }
    }
  }, 120_000);

  async function reopen(box: FakeDropbox, name: string, factory: IDBFactory) {
    const db = await Db.open(name, factory);
    const vault = await db.get<Vault>("vaults", "v");
    db.close();
    const p = await phone(box, name, factory);
    await p.db.put("vaults", vault);
    return p;
  }
});
