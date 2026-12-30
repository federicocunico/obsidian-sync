// What the user sees and does in a vault: Dropbox's files as last seen, with the phone's pending
// edits on top.
import { CHUNK } from "../config";
import type { Bytes } from "../dropbox/hash";
import { readAttachment } from "../sync/engine";
import { isNote, originalOf } from "../sync/names";
import { keyOf, type Db, type EditRec, type FileRec, type Kind, type TextRec, type Tx, type Vault } from "./db";

export interface Item {
  key: string;
  path: string;
  kind: Kind;
  size: number;
  modified: number;
  /** Its content can be opened. */
  ready: boolean;
  /** Waits to be uploaded. */
  pending: boolean;
  error?: string;
  hash: string;
}

export interface Conflict {
  /** The note's path, also when only copies exist. */
  path: string;
  note: Item | null;
  copies: Item[];
}

/** A note's content and the Dropbox revision it is based on (`null`: not in Dropbox yet). */
export interface Seen {
  bytes: Bytes;
  rev: string | null;
}

const EMPTY: Bytes = new Uint8Array(0);
let lastSeq = 0;
/** Always increasing, also across restarts and tabs. */
const nextSeq = (): number => (lastSeq = Math.max(lastSeq + 1, Date.now() * 1000));

export function sameBytes(a: Uint8Array, b: Uint8Array): boolean {
  return a.length === b.length && a.every((x, i) => x === b[i]);
}

export const byName = new Intl.Collator(undefined, { numeric: true, sensitivity: "base" }).compare;

export class VaultStore {
  constructor(private readonly db: Db, readonly vault: string, private readonly chunk = CHUNK) {}

  async items(): Promise<Item[]> {
    const [files, edits, texts] = await this.db.tx(["files", "edits", "texts"], "readonly", async (t) => [
      await t.all<FileRec>("files", this.vault),
      await t.all<EditRec>("edits", this.vault),
      new Set((await t.keys("texts", this.vault)).map((k) => (k as [string, string])[1])),
    ] as const);
    const out = new Map<string, Item>();
    for (const f of files) {
      const ready = f.kind === "note" ? texts.has(f.key) : f.state === "ready";
      out.set(f.key, { key: f.key, path: f.path, kind: f.kind, size: f.size, modified: f.modified, ready, pending: false, error: f.error, hash: f.hash });
    }
    for (const e of edits) {
      if (e.op === "delete") out.delete(e.key);
      else out.set(e.key, { key: e.key, path: e.path, kind: isNote(e.path) ? "note" : "file", size: e.bytes.length, modified: e.editedAt, ready: true, pending: true, error: e.error, hash: out.get(e.key)?.hash ?? "" });
    }
    return [...out.values()];
  }

  /** A note's current content: the user's edit, else Dropbox's. */
  async open(key: string): Promise<Seen | null> {
    return this.db.tx(["edits", "texts"], "readonly", async (t) => {
      const e = await t.get<EditRec>("edits", [this.vault, key]);
      if (e) return e.op === "write" ? { bytes: e.bytes, rev: e.baseRev } : null;
      const text = await t.get<TextRec>("texts", [this.vault, key]);
      return text ? { bytes: text.bytes, rev: text.rev } : null;
    });
  }

  async read(key: string): Promise<Bytes | null> {
    return (await this.open(key))?.bytes ?? null;
  }

  /** Every note's content, for the search. */
  async readAll(): Promise<Map<string, Bytes>> {
    return this.db.tx(["edits", "texts"], "readonly", async (t) => {
      const out = new Map((await t.all<TextRec>("texts", this.vault)).map((x) => [x.key, x.bytes]));
      for (const e of await t.all<EditRec>("edits", this.vault)) {
        if (e.op === "delete") out.delete(e.key);
        else if (isNote(e.path)) out.set(e.key, e.bytes);
      }
      return out;
    });
  }

  /** The content of any file, `null` when it is not on the phone. */
  async readFile(key: string): Promise<Bytes | null> {
    const f = await this.db.get<FileRec>("files", [this.vault, key]);
    const own = await this.read(key);
    if (own || !f || f.kind !== "file") return own;
    return f.state === "ready" ? readAttachment(this.db, f, this.chunk) : null;
  }

  private write<T>(body: (t: Tx) => Promise<T>): Promise<T> {
    return this.db.tx(["files", "texts", "edits"], "readwrite", body);
  }

  private async putWrite(t: Tx, path: string, bytes: Bytes, seen?: Seen): Promise<void> {
    const key = keyOf(path);
    const cur = await t.get<EditRec>("edits", [this.vault, key]);
    const text = await t.get<TextRec>("texts", [this.vault, key]);
    const file = await t.get<FileRec>("files", [this.vault, key]);
    const now = Date.now();
    await t.put("edits", {
      vault: this.vault,
      key,
      path: file?.path ?? cur?.path ?? path,
      ...(file?.remote ? { remote: file.remote } : {}),
      op: "write",
      bytes,
      // The revision of the text the user started from, not a newer one that arrived meanwhile or is
      // still downloading: Dropbox then reports a conflict instead of losing that version.
      baseRev: cur ? cur.baseRev : seen && !(text && sameBytes(text.bytes, seen.bytes)) ? seen.rev : (text?.rev ?? file?.rev ?? null),
      seq: nextSeq(),
      createdAt: cur?.createdAt ?? now,
      editedAt: now,
      sent: cur?.sent ?? [],
    } satisfies EditRec);
  }

  /** Save an edit of the text `seen` by the user. Returns whether it waits to be uploaded. */
  async save(path: string, bytes: Bytes, seen?: Seen): Promise<boolean> {
    const key = keyOf(path);
    return this.write(async (t) => {
      const cur = await t.get<EditRec>("edits", [this.vault, key]);
      const text = await t.get<TextRec>("texts", [this.vault, key]);
      if (cur?.op === "write" && sameBytes(cur.bytes, bytes)) return true;
      if (!cur && seen && sameBytes(seen.bytes, bytes)) return false;
      if (text && sameBytes(text.bytes, bytes) && (!cur || (cur.sent.length === 0 && cur.baseRev === text.rev))) {
        // Back to Dropbox's text, and nothing else was ever sent.
        if (cur) await t.del("edits", [this.vault, key]);
        return false;
      }
      await this.putWrite(t, path, bytes, seen);
      return true;
    });
  }

  /** Change a note as it is now, in one step. `false` when `change` finds nothing to do. */
  async change(key: string, change: (bytes: Bytes) => Bytes | null): Promise<boolean> {
    return this.write(async (t) => {
      const cur = await t.get<EditRec>("edits", [this.vault, key]);
      const text = await t.get<TextRec>("texts", [this.vault, key]);
      const file = await t.get<FileRec>("files", [this.vault, key]);
      const bytes = cur ? (cur.op === "write" ? cur.bytes : null) : text?.bytes;
      const next = bytes ? change(bytes) : null;
      if (!next) return false;
      await this.putWrite(t, cur?.path ?? file?.path ?? key, next);
      return true;
    });
  }

  /** `false` when something already has that name. */
  async create(path: string, bytes: Bytes = EMPTY): Promise<boolean> {
    const key = keyOf(path);
    return this.write(async (t) => {
      const cur = await t.get<EditRec>("edits", [this.vault, key]);
      if (cur ? cur.op === "write" : await t.get<FileRec>("files", [this.vault, key])) return false;
      await this.putWrite(t, path, bytes);
      return true;
    });
  }

  private async putDelete(t: Tx, key: string, after?: string): Promise<void> {
    const cur = await t.get<EditRec>("edits", [this.vault, key]);
    const file = await t.get<FileRec>("files", [this.vault, key]);
    if (!file && (!cur || (cur.baseRev === null && cur.sent.length === 0))) {
      await t.del("edits", [this.vault, key]);
      return;
    }
    const text = await t.get<TextRec>("texts", [this.vault, key]);
    const now = Date.now();
    await t.put("edits", {
      vault: this.vault,
      key,
      path: file?.path ?? cur!.path,
      ...(file?.remote ? { remote: file.remote } : {}),
      op: "delete",
      bytes: EMPTY,
      baseRev: cur ? cur.baseRev : (text?.rev ?? file?.rev ?? null),
      seq: nextSeq(),
      createdAt: now,
      editedAt: now,
      sent: cur?.sent ?? [],
      ...(after ? { after } : {}),
    } satisfies EditRec);
  }

  remove(key: string): Promise<void> {
    return this.write((t) => this.putDelete(t, key));
  }

  // ------------------------------------------------------------ conflicts

  static conflicts(items: Item[]): Conflict[] {
    const byKey = new Map(items.map((i) => [i.key, i]));
    const out = new Map<string, Conflict>();
    for (const i of items) {
      if (i.kind === "folder") continue;
      const path = originalOf(i.path);
      if (!path) continue;
      const key = keyOf(path);
      const c = out.get(key) ?? { path, note: byKey.get(key) ?? null, copies: [] };
      c.copies.push(i);
      out.set(key, c);
    }
    for (const c of out.values()) c.copies.sort((a, b) => byName(a.path, b.path));
    return [...out.values()].sort((a, b) => byName(a.path, b.path));
  }

  /** Keep `kept` as the note and delete `dropped`. `kept` may be the note itself or a copy. */
  async resolve(c: Conflict, kept: Item, dropped: Item[]): Promise<void> {
    const noteKey = keyOf(c.path);
    if (kept.key === noteKey) {
      await this.write(async (t) => {
        for (const d of dropped) if (d.key !== noteKey) await this.putDelete(t, d.key);
      });
      return;
    }
    const bytes = await this.readFile(kept.key);
    if (!bytes) throw new Error("This version is not on the phone yet");
    await this.write(async (t) => {
      await this.putWrite(t, c.path, bytes);
      for (const d of [kept, ...dropped]) if (d.key !== noteKey) await this.putDelete(t, d.key, noteKey);
    });
  }
}

/** Edits waiting in any vault, by vault and path. */
export async function pendingEdits(db: Db): Promise<{ vault: Vault; path: string }[]> {
  const vaults = new Map((await db.all<Vault>("vaults")).map((v) => [v.id, v]));
  return (await db.all<EditRec>("edits")).flatMap((e) => {
    const vault = vaults.get(e.vault);
    return vault ? [{ vault, path: e.path }] : [];
  });
}
