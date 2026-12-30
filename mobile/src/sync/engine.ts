// Sync of one vault (design D5): pull Dropbox's changes, push the phone's edits, fetch what is
// missing. It never compares two folder trees: Dropbox says what changed, the edits say what the user
// did, and Dropbox checks every write against the revision the edit started from.
import { CHUNK, MAX_UPLOAD } from "../config";
import type { DropboxClient, FileMeta, Meta } from "../dropbox/client";
import { DropboxError, isKind } from "../dropbox/errors";
import { blockHashes, concat, contentHash, joinHashes, type Bytes } from "../dropbox/hash";
import { isPhoneFull, keyOf, type ChunkRec, type Db, type EditRec, type FileRec, type TextRec, type Tx, type Vault } from "../store/db";
import { conflictName, isExcluded, isNote } from "./names";

export type SyncEvent =
  | { type: "changed"; vault: string; keys: string[] }
  | { type: "conflict"; vault: string; path: string; key: string; copy: string; copyKey: string }
  | { type: "deletion_dropped"; vault: string; path: string }
  | { type: "progress"; vault: string; progress: Progress };

export interface Progress {
  files: number;
  totalFiles: number;
  bytes: number;
  totalBytes: number;
}

export class PhoneFull extends Error {
  constructor() {
    super("There is no space left on this phone for the vault");
  }
}

const NOTES_AT_ONCE = 4;
const FILES_AT_ONCE = 2;
const STORES = ["vaults", "files", "texts", "edits", "chunks"] as const;
const NOTHING: Bytes = new Uint8Array(0);

/** Where the file is in Dropbox. */
const remotePath = (v: Vault, f: { path: string; remote?: string }): string => `${v.path}/${f.remote ?? f.path}`;

export const chunkCount = (size: number, chunk = CHUNK): number => Math.ceil(size / chunk);

export class SyncEngine {
  constructor(
    private readonly db: Db,
    private readonly dbx: DropboxClient,
    private readonly emit: (e: SyncEvent) => void = () => {},
    private readonly chunk = CHUNK,
  ) {}

  // ------------------------------------------------------------------ pull

  async pull(id: string): Promise<void> {
    for (;;) {
      const v = await this.db.get<Vault>("vaults", id);
      if (!v) return;
      let page;
      try {
        page = v.cursor === null ? await this.dbx.listAll(v.path) : await this.dbx.listMore(v.cursor);
      } catch (e) {
        if (isKind(e, "reset")) {
          await this.update(id, { cursor: null });
          continue;
        }
        if (isKind(e, "not_found") && v.cursor === null) {
          await this.update(id, { gone: true });
          throw new DropboxError("not_found", `The folder ${v.path} is no longer in Dropbox`);
        }
        throw e;
      }
      const fresh = v.cursor === null;
      const keys = await this.db.tx([...STORES], "readwrite", async (t) => {
        const cur = await t.get<Vault>("vaults", id);
        if (!cur) return [];
        const next: Vault = { ...cur, cursor: page.cursor, gone: false };
        if (fresh) Object.assign(next, { gen: cur.gen + 1, listing: true });
        const touched: string[] = [];
        for (const m of page.entries) await this.apply(t, next, m, touched);
        if (next.listing && !page.has_more) {
          // End of a full list: what it did not contain is no longer in Dropbox.
          for (const f of await t.all<FileRec>("files", id)) {
            if (f.gen === next.gen) continue;
            await t.removeFile(f);
            touched.push(f.key);
          }
          next.listing = false;
        }
        await t.put("vaults", next);
        return touched;
      });
      if (keys.length) this.emit({ type: "changed", vault: id, keys });
      if (!page.has_more) return;
    }
  }

  private async update(id: string, patch: Partial<Vault>): Promise<void> {
    await this.db.tx(["vaults"], "readwrite", async (t) => {
      const v = await t.get<Vault>("vaults", id);
      if (v) await t.put("vaults", { ...v, ...patch });
    });
  }

  private async apply(t: Tx, v: Vault, m: Meta, touched: string[]): Promise<void> {
    const root = v.path.toLowerCase();
    if (m.path_lower === root) {
      if (m[".tag"] === "deleted") v.gone = true;
      return;
    }
    if (!m.path_lower.startsWith(`${root}/`)) return;
    const raw = m.path_display.length === m.path_lower.length ? m.path_display.slice(root.length + 1) : m.path_lower.slice(root.length + 1);
    const path = raw.normalize("NFC");
    const key = keyOf(path);
    if (isExcluded(path)) return;
    // The vault's folder was deleted or moved: keep the phone's copy, the user decides.
    if (m[".tag"] === "deleted") {
      if (v.gone) return;
      for (const f of await t.tree(v.id, key)) {
        await t.removeFile(f);
        touched.push(f.key);
      }
      return;
    }
    const old = await t.get<FileRec>("files", [v.id, key]);
    const base = { vault: v.id, key, path, gen: v.gen, ...(raw !== path ? { remote: raw } : {}) };
    if (m[".tag"] === "folder") {
      if (old && old.kind !== "folder") await t.removeFile(old);
      if (!old || old.kind !== "folder" || old.path !== path) touched.push(key);
      await t.put("files", { ...base, kind: "folder", rev: "", hash: "", size: 0, modified: 0, state: "ready" } satisfies FileRec);
      return;
    }
    if (old?.kind === "folder") for (const f of await t.tree(v.id, key)) await t.removeFile(f);
    await this.record(t, base, m, old?.kind === "folder" ? undefined : old);
    if (old?.rev !== m.rev || old.path !== path) touched.push(key);
  }

  /** Save what Dropbox says about a file. Content already on the phone is kept. */
  private async record(t: Tx, base: Pick<FileRec, "vault" | "key" | "path" | "gen" | "remote">, m: FileMeta, old?: FileRec): Promise<void> {
    const hash = m.content_hash ?? m.rev;
    const kind = isNote(base.path) ? "note" : "file";
    const f: FileRec = { ...base, kind, rev: m.rev, hash, size: m.size, modified: Date.parse(m.client_modified), state: "missing" };
    if (m.is_downloadable === false) Object.assign(f, { state: "failed", error: "Dropbox cannot download this kind of file" });
    else if (kind === "note") {
      const text = await t.get<TextRec>("texts", [f.vault, f.key]);
      if (text && old?.hash === hash && old.state === "ready") {
        f.state = "ready";
        if (text.rev !== m.rev) await t.put("texts", { ...text, rev: m.rev });
      }
    } else if ((await t.chunkKeys(f.vault, hash)).length === chunkCount(m.size, this.chunk)) f.state = "ready";
    await t.put("files", f);
    if (old?.kind === "file" && old.hash !== hash && (await t.countHash(old.vault, old.hash)) === 0) await t.dropChunks(old.vault, old.hash);
  }

  // ------------------------------------------------------------------ push

  /** Send the phone's changes, oldest first. A change that cannot be sent does not stop the others. */
  async push(id: string): Promise<void> {
    const edits = (await this.db.all<EditRec>("edits", id)).sort((a, b) => a.createdAt - b.createdAt || a.seq - b.seq);
    let full: DropboxError | null = null;
    for (const e of edits) {
      const v = await this.db.get<Vault>("vaults", id);
      if (!v || v.gone) return;
      // A copy is deleted only once its text is safe in the note.
      if (e.after && (await this.db.get<EditRec>("edits", [id, e.after]))) continue;
      try {
        await (e.op === "write" ? this.pushWrite(v, e) : this.pushDelete(v, e));
      } catch (err) {
        if (isKind(err, "network", "auth", "outside") || !(err instanceof DropboxError)) throw err;
        if (err.kind === "no_space") full = err;
        await this.editEdit(e, (cur) => ({ ...cur, error: err.message }));
        this.emit({ type: "changed", vault: id, keys: [e.key] });
      }
    }
    if (full) throw full;
  }

  /** Change a pending edit, whatever was typed meanwhile. */
  private async editEdit(e: EditRec, patch: (cur: EditRec) => EditRec): Promise<EditRec | undefined> {
    return this.db.tx(["edits"], "readwrite", async (t) => {
      const cur = await t.get<EditRec>("edits", [e.vault, e.key]);
      if (!cur) return undefined;
      const next = patch(cur);
      await t.put("edits", next);
      return next;
    });
  }

  private async pushWrite(v: Vault, first: EditRec): Promise<void> {
    if (first.bytes.length > MAX_UPLOAD) throw new DropboxError("other", "The file is too large to upload from the phone (150 MB at most)");
    const hash = await contentHash(first.bytes);
    // Recorded before sending: if the answer is lost, finding this content is not a conflict.
    let e = await this.editEdit(first, (c) => ({ ...c, sent: c.sent.includes(hash) ? c.sent : [...c.sent, hash] }));
    for (let attempt = 0; e && e.op === "write" && attempt < 4; attempt++) {
      let meta: FileMeta;
      try {
        meta = await this.dbx.upload(remotePath(v, e), first.bytes, e.baseRev, first.editedAt);
      } catch (err) {
        if (!isKind(err, "conflict")) throw err;
        const there = await this.dbx.metadata(remotePath(v, e));
        if (there === null) {
          // Deleted elsewhere: the edited note is kept.
          e = await this.editEdit(e, (c) => ({ ...c, baseRev: null }));
          continue;
        }
        if (there[".tag"] !== "file") return this.uploadCopy(v, first, null);
        if (there.content_hash === hash) meta = there;
        else if (there.content_hash && e.sent.includes(there.content_hash)) {
          // An earlier version of this same edit, whose answer was lost.
          e = await this.editEdit(e, (c) => ({ ...c, baseRev: there.rev }));
          continue;
        } else return this.uploadCopy(v, first, there);
      }
      return this.settle(v, first, meta);
    }
    if (e) throw new DropboxError("network", "The note keeps changing in Dropbox");
  }

  /** Dropbox holds `sent`'s content as `meta`: it becomes the base of anything typed since. */
  private async settle(v: Vault, sent: EditRec, meta: FileMeta): Promise<void> {
    await this.db.tx([...STORES], "readwrite", async (t) => {
      const cur = await t.get<EditRec>("edits", [sent.vault, sent.key]);
      if (cur && cur.seq === sent.seq) await t.del("edits", [sent.vault, sent.key]);
      else if (cur) await t.put("edits", { ...cur, baseRev: meta.rev, sent: [], error: undefined });
      await this.stored(t, v, sent.key, sent, meta);
    });
    this.emit({ type: "changed", vault: sent.vault, keys: [sent.key] });
  }

  /** Record a file whose content was just uploaded from `sent`. */
  private async stored(t: Tx, v: Vault, key: string, sent: { path: string; remote?: string; bytes: Bytes }, meta: FileMeta): Promise<void> {
    const gen = (await t.get<Vault>("vaults", v.id))?.gen ?? v.gen;
    const old = await t.get<FileRec>("files", [v.id, key]);
    const base = { vault: v.id, key, path: sent.path, gen, ...(sent.remote ? { remote: sent.remote } : {}) };
    if (isNote(sent.path)) {
      await t.put("texts", { vault: v.id, key, bytes: sent.bytes, rev: meta.rev } satisfies TextRec);
      await t.put("files", { ...base, kind: "note", rev: meta.rev, hash: meta.content_hash ?? meta.rev, size: meta.size, modified: Date.parse(meta.client_modified), state: "ready" } satisfies FileRec);
    } else await this.record(t, base, meta, old);
  }

  /** Both versions are kept: Dropbox's under the note's name, the phone's as a conflict copy. */
  private async uploadCopy(v: Vault, sent: EditRec, there: FileMeta | null): Promise<void> {
    const hash = await contentHash(sent.bytes);
    // A copy with this very content is ours, from an upload whose answer was lost.
    const taken = await this.db.tx(["files", "edits"], "readonly", async (t) =>
      new Set([...(await t.all<FileRec>("files", v.id)).filter((f) => f.hash !== hash), ...(await t.all<EditRec>("edits", v.id))].map((f) => f.key)));
    for (let n = 1; ; n++) {
      const path = conflictName(sent.path, n);
      const remote = sent.remote ? conflictName(sent.remote, n) : undefined;
      const key = keyOf(path);
      if (taken.has(key)) continue;
      let meta: FileMeta;
      try {
        meta = await this.dbx.upload(remotePath(v, { path, remote }), sent.bytes, null, sent.editedAt);
      } catch (err) {
        if (!isKind(err, "conflict")) throw err;
        const other = await this.dbx.metadata(remotePath(v, { path, remote }));
        if (other?.[".tag"] === "file" && other.content_hash === hash) meta = other;
        else continue;
      }
      await this.db.tx([...STORES], "readwrite", async (t) => {
        const cur = await t.get<EditRec>("edits", [sent.vault, sent.key]);
        await t.del("edits", [sent.vault, sent.key]);
        await this.stored(t, v, key, { path, remote, bytes: sent.bytes }, meta);
        // Typed during the upload: it goes on in the copy.
        if (cur && cur.seq !== sent.seq && cur.op === "write") {
          await t.put("edits", { ...cur, key, path, remote, baseRev: meta.rev, sent: [], error: undefined } satisfies EditRec);
        }
        if (there) {
          const old = await t.get<FileRec>("files", [v.id, sent.key]);
          const gen = (await t.get<Vault>("vaults", v.id))?.gen ?? v.gen;
          await this.record(t, { vault: v.id, key: sent.key, path: sent.path, gen, ...(sent.remote ? { remote: sent.remote } : {}) }, there, old);
        }
      });
      this.emit({ type: "changed", vault: v.id, keys: [sent.key, key] });
      this.emit({ type: "conflict", vault: v.id, path: sent.path, key: sent.key, copy: path, copyKey: key });
      return;
    }
  }

  private async pushDelete(v: Vault, first: EditRec): Promise<void> {
    let rev = first.baseRev;
    for (let attempt = 0; attempt < 3; attempt++) {
      try {
        // Never confirmed by Dropbox, but it may have arrived: look before deciding.
        if (rev === null) throw new DropboxError("conflict", "");
        await this.dbx.remove(remotePath(v, first), rev);
        break;
      } catch (err) {
        if (isKind(err, "not_found")) break;
        if (!isKind(err, "conflict")) throw err;
        const there = await this.dbx.metadata(remotePath(v, first));
        if (there === null) break;
        if (there[".tag"] === "file" && there.content_hash && first.sent.includes(there.content_hash) && there.rev !== rev) {
          rev = there.rev;
          continue;
        }
        // Changed elsewhere: the note is kept.
        await this.db.tx([...STORES], "readwrite", async (t) => {
          await t.del("edits", [first.vault, first.key]);
          if (there[".tag"] !== "file") return;
          const gen = (await t.get<Vault>("vaults", v.id))?.gen ?? v.gen;
          const old = await t.get<FileRec>("files", [v.id, first.key]);
          await this.record(t, { vault: v.id, key: first.key, path: first.path, gen, ...(first.remote ? { remote: first.remote } : {}) }, there, old);
        });
        this.emit({ type: "changed", vault: v.id, keys: [first.key] });
        this.emit({ type: "deletion_dropped", vault: v.id, path: first.path });
        return;
      }
    }
    await this.db.tx([...STORES], "readwrite", async (t) => {
      const cur = await t.get<EditRec>("edits", [first.vault, first.key]);
      if (cur && cur.op === "write") {
        // Created again with the same name during the deletion.
        await t.put("edits", { ...cur, baseRev: null, sent: [] });
      } else await t.del("edits", [first.vault, first.key]);
      const f = await t.get<FileRec>("files", [first.vault, first.key]);
      if (f) await t.removeFile(f);
    });
    this.emit({ type: "changed", vault: v.id, keys: [first.key] });
  }

  // ------------------------------------------------------------------ fetch

  async progress(id: string): Promise<Progress> {
    const files = (await this.db.all<FileRec>("files", id)).filter((f) => f.kind !== "folder" && f.state !== "failed");
    const ready = files.filter((f) => f.state === "ready");
    const sum = (l: FileRec[]) => l.reduce((n, f) => n + f.size, 0);
    return { files: ready.length, totalFiles: files.length, bytes: sum(ready), totalBytes: sum(files) };
  }

  /** Download what is missing: notes, then attachments, smallest first. Stops early, to be called
   *  again, when `pause` says that something more urgent is waiting. */
  async fetchMissing(id: string, pause: () => boolean = () => false): Promise<"done" | "paused"> {
    const v = await this.db.get<Vault>("vaults", id);
    if (!v || v.gone) return "done";
    const missing = (await this.db.all<FileRec>("files", id)).filter((f) => f.kind !== "folder" && f.state === "missing").sort((a, b) => a.size - b.size);
    if (!missing.length) return "done";
    const p = await this.progress(id);
    const report = (bytes: number, files: number) => {
      p.bytes += bytes;
      p.files += files;
      this.emit({ type: "progress", vault: id, progress: { ...p } });
    };
    report(0, 0);
    let paused = false;
    const all = async (list: FileRec[], atOnce: number, one: (f: FileRec) => Promise<boolean>) => {
      const queue = [...list];
      let stop: unknown = null;
      await Promise.all(Array.from({ length: atOnce }, async () => {
        while (queue.length && !stop && !paused) {
          if (pause()) {
            paused = true;
            return;
          }
          const f = queue.shift()!;
          try {
            if (!(await one(f))) paused = true;
          } catch (e) {
            if (isPhoneFull(e)) stop = new PhoneFull();
            else if (isKind(e, "network", "auth", "outside") || !(e instanceof DropboxError)) stop = e;
            else if (e.kind !== "not_found") await this.fail(f, e.message);
          }
        }
      }));
      if (stop) throw stop;
    };
    await all(missing.filter((f) => f.kind === "note"), NOTES_AT_ONCE, async (f) => {
      await this.fetchNote(v, f);
      report(f.size, 1);
      return true;
    });
    if (!paused) await all(missing.filter((f) => f.kind === "file"), FILES_AT_ONCE, (f) => this.fetchFile(v, f, pause, report));
    return paused ? "paused" : "done";
  }

  private async fail(f: FileRec, error: string): Promise<void> {
    await this.db.tx(["files"], "readwrite", async (t) => {
      const cur = await t.get<FileRec>("files", [f.vault, f.key]);
      if (cur?.rev === f.rev) await t.put("files", { ...cur, state: "failed", error });
    });
    this.emit({ type: "changed", vault: f.vault, keys: [f.key] });
  }

  /** Files that failed get another chance (called at the start of a session and on "Sync now"). */
  async retryFailed(id: string): Promise<void> {
    await this.db.tx(["files", "edits"], "readwrite", async (t) => {
      for (const f of await t.all<FileRec>("files", id)) if (f.state === "failed") await t.put("files", { ...f, state: "missing", error: undefined });
      for (const e of await t.all<EditRec>("edits", id)) if (e.error) await t.put("edits", { ...e, error: undefined });
    });
  }

  private async fetchNote(v: Vault, f: FileRec): Promise<void> {
    const bytes = await this.dbx.download({ path: remotePath(v, f), rev: f.rev });
    if (bytes.length !== f.size || (f.hash !== f.rev && (await contentHash(bytes)) !== f.hash)) throw new DropboxError("other", "The downloaded note was damaged");
    await this.db.tx(["files", "texts"], "readwrite", async (t) => {
      const cur = await t.get<FileRec>("files", [f.vault, f.key]);
      if (cur?.rev !== f.rev) return;
      await t.put("texts", { vault: f.vault, key: f.key, bytes, rev: f.rev } satisfies TextRec);
      await t.put("files", { ...cur, state: "ready", error: undefined });
    });
    this.emit({ type: "changed", vault: f.vault, keys: [f.key] });
  }

  /** `false` when paused before the file was complete: the pieces already here are kept. */
  private async fetchFile(v: Vault, f: FileRec, pause: () => boolean, report: (bytes: number, files: number) => void): Promise<boolean> {
    const total = chunkCount(f.size, this.chunk);
    const have = new Set((await this.db.tx(["chunks"], "readonly", (t) => t.chunkKeys(f.vault, f.hash))).map((k) => (k as [string, string, number])[2]));
    let counted = 0;
    for (let i = 0; i < total; i++) {
      const length = Math.min(this.chunk, f.size - i * this.chunk);
      if (!have.has(i)) {
        if (pause()) {
          report(-counted, 0);
          return false;
        }
        const data = await this.dbx.download({ path: remotePath(v, f), rev: f.rev }, { from: i * this.chunk, length });
        if (data.length !== length) throw new DropboxError("network", "The download was interrupted");
        await this.db.put("chunks", { vault: f.vault, hash: f.hash, index: i, data, blocks: await blockHashes(data) } satisfies ChunkRec);
      }
      counted += length;
      report(length, 0);
    }
    const blocks: Bytes[] = [];
    for (let i = 0; i < total; i++) blocks.push((await this.db.get<ChunkRec>("chunks", [f.vault, f.hash, i]))?.blocks ?? NOTHING);
    if (f.hash !== f.rev && (await joinHashes(blocks)) !== f.hash) {
      await this.db.tx(["chunks"], "readwrite", (t) => t.dropChunks(f.vault, f.hash));
      throw new DropboxError("other", "The downloaded file was damaged");
    }
    await this.db.tx(["files", "chunks"], "readwrite", async (t) => {
      const cur = await t.get<FileRec>("files", [f.vault, f.key]);
      if (cur?.hash === f.hash) await t.put("files", { ...cur, state: "ready", error: undefined });
      else if ((await t.countHash(f.vault, f.hash)) === 0) await t.dropChunks(f.vault, f.hash);
    });
    report(0, 1);
    this.emit({ type: "changed", vault: f.vault, keys: [f.key] });
    return true;
  }
}

/** The whole content of an attachment, or `null` when it is not complete on the phone. */
export async function readAttachment(db: Db, f: FileRec, chunk = CHUNK): Promise<Bytes | null> {
  const parts: Bytes[] = [];
  for (let i = 0; i < chunkCount(f.size, chunk); i++) {
    const c = await db.get<ChunkRec>("chunks", [f.vault, f.hash, i]);
    if (!c) return null;
    parts.push(c.data);
  }
  return concat(parts);
}
