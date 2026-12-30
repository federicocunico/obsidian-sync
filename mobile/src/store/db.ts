// The phone's database (design D4). Small promise layer over IndexedDB: every multi-step change is
// one transaction, so the app can be stopped at any point.
import type { Bytes } from "../dropbox/hash";

export const DB_NAME = "obsidian-manager";
export const DB_VERSION = 1;

export interface Vault {
  id: string;
  name: string;
  /** Path in Dropbox as shown, e.g. `/Obsidian/Work`. */
  path: string;
  /** Position in Dropbox's list of changes; `null` before the first list. */
  cursor: string | null;
  /** Number of the current full list, and whether it is still being read. */
  gen: number;
  listing: boolean;
  addedAt: number;
  syncedAt: number | null;
  /** The vault's folder is no longer in Dropbox. */
  gone: boolean;
}

export type Kind = "note" | "file" | "folder";

export interface FileRec {
  vault: string;
  /** Lower-case vault-relative path, NFC. */
  key: string;
  /** Vault-relative path as shown, NFC. */
  path: string;
  kind: Kind;
  /** The name Dropbox uses, when NFC changed it. */
  remote?: string;
  rev: string;
  hash: string;
  size: number;
  modified: number;
  state: "missing" | "ready" | "failed";
  error?: string;
  gen: number;
}

/** A note's content as last seen in Dropbox. */
export interface TextRec {
  vault: string;
  key: string;
  bytes: Bytes;
  rev: string;
}

/** A change made on the phone and not confirmed by Dropbox yet. */
export interface EditRec {
  vault: string;
  key: string;
  path: string;
  remote?: string;
  op: "write" | "delete";
  bytes: Bytes;
  /** The revision the change started from; `null` for a new file. */
  baseRev: string | null;
  /** Changes with every keystroke saved: tells whether the edit is still the one that was sent. */
  seq: number;
  createdAt: number;
  editedAt: number;
  /** Content hashes sent to Dropbox without a confirmed answer: finding one there is no conflict. */
  sent: string[];
  /** Key of another edit that must be uploaded before this one is sent. */
  after?: string;
  error?: string;
}

export interface ChunkRec {
  vault: string;
  hash: string;
  index: number;
  data: Bytes;
  blocks: Bytes;
}

export const keyOf = (path: string): string => path.normalize("NFC").toLowerCase();

const req = <T>(r: IDBRequest<T>): Promise<T> =>
  new Promise((resolve, reject) => {
    r.onsuccess = () => resolve(r.result);
    r.onerror = () => reject(r.error);
  });

const under = (...prefix: string[]) => IDBKeyRange.bound(prefix, [...prefix, []]);

export type StoreName = "kv" | "vaults" | "files" | "texts" | "edits" | "chunks";

/** The stores of one transaction. */
export class Tx {
  constructor(private readonly t: IDBTransaction) {}
  private s(name: StoreName) {
    return this.t.objectStore(name);
  }
  get<T>(store: StoreName, key: IDBValidKey): Promise<T | undefined> {
    return req(this.s(store).get(key)) as Promise<T | undefined>;
  }
  put(store: StoreName, value: unknown, key?: IDBValidKey): Promise<IDBValidKey> {
    return req(this.s(store).put(value, key));
  }
  del(store: StoreName, key: IDBValidKey | IDBKeyRange): Promise<undefined> {
    return req(this.s(store).delete(key));
  }
  all<T>(store: StoreName, vault?: string): Promise<T[]> {
    return req(this.s(store).getAll(vault === undefined ? undefined : under(vault))) as Promise<T[]>;
  }
  allKeys(store: StoreName): Promise<IDBValidKey[]> {
    return req(this.s(store).getAllKeys());
  }
  keys(store: StoreName, vault: string): Promise<IDBValidKey[]> {
    return req(this.s(store).getAllKeys(under(vault)));
  }
  /** Files at `key` and below it. */
  async tree(vault: string, key: string): Promise<FileRec[]> {
    const self = await this.get<FileRec>("files", [vault, key]);
    const below = (await req(this.s("files").getAll(IDBKeyRange.bound([vault, `${key}/`], [vault, `${key}/\uffff`])))) as FileRec[];
    return self ? [self, ...below] : below;
  }
  countHash(vault: string, hash: string): Promise<number> {
    return req(this.s("files").index("hash").count([vault, hash]));
  }
  chunkKeys(vault: string, hash: string): Promise<IDBValidKey[]> {
    return req(this.s("chunks").getAllKeys(under(vault, hash)));
  }
  async dropChunks(vault: string, hash: string): Promise<void> {
    await this.del("chunks", under(vault, hash));
  }
  /** Remove a file record with its content, unless another file in the vault has the same content. */
  async removeFile(f: FileRec): Promise<void> {
    await this.del("files", [f.vault, f.key]);
    await this.del("texts", [f.vault, f.key]);
    if (f.kind === "file" && (await this.countHash(f.vault, f.hash)) === 0) await this.dropChunks(f.vault, f.hash);
  }
  async removeVault(id: string): Promise<void> {
    for (const s of ["files", "texts", "edits", "chunks"] as const) await this.del(s, under(id));
    await this.del("vaults", id);
  }
}

export class NewerDatabase extends Error {
  constructor() {
    super("This phone's data was saved by a newer version of the app. Close the app and open it again to update it.");
  }
}

export class Db {
  private constructor(private readonly db: IDBDatabase) {}

  static open(name = DB_NAME, factory: IDBFactory = indexedDB, version = DB_VERSION): Promise<Db> {
    return new Promise((resolve, reject) => {
      const r = factory.open(name, version);
      r.onupgradeneeded = () => {
        const d = r.result;
        d.createObjectStore("kv");
        d.createObjectStore("vaults", { keyPath: "id" });
        d.createObjectStore("files", { keyPath: ["vault", "key"] }).createIndex("hash", ["vault", "hash"]);
        d.createObjectStore("texts", { keyPath: ["vault", "key"] });
        d.createObjectStore("edits", { keyPath: ["vault", "key"] });
        d.createObjectStore("chunks", { keyPath: ["vault", "hash", "index"] });
      };
      r.onsuccess = () => {
        r.result.onversionchange = () => r.result.close();
        resolve(new Db(r.result));
      };
      r.onerror = () => reject(r.error?.name === "VersionError" ? new NewerDatabase() : r.error);
    });
  }

  /** Run `body` in one transaction and wait until it is stored. */
  async tx<T>(stores: StoreName[], mode: IDBTransactionMode, body: (t: Tx) => Promise<T>): Promise<T> {
    const t = this.db.transaction(stores, mode);
    const done = new Promise<void>((resolve, reject) => {
      t.oncomplete = () => resolve();
      t.onabort = () => reject(t.error ?? new Error("The change was not stored"));
      t.onerror = () => {};
    });
    done.catch(() => {});
    let out: T;
    try {
      out = await body(new Tx(t));
    } catch (e) {
      try {
        t.abort();
      } catch {
        // Already finished or aborted.
      }
      throw e;
    }
    await done;
    return out;
  }

  get<T>(store: StoreName, key: IDBValidKey): Promise<T | undefined> {
    return this.tx([store], "readonly", (t) => t.get<T>(store, key));
  }
  all<T>(store: StoreName, vault?: string): Promise<T[]> {
    return this.tx([store], "readonly", (t) => t.all<T>(store, vault));
  }
  async put(store: StoreName, value: unknown, key?: IDBValidKey): Promise<void> {
    await this.tx([store], "readwrite", (t) => t.put(store, value, key));
  }
  async del(store: StoreName, key: IDBValidKey): Promise<void> {
    await this.tx([store], "readwrite", (t) => t.del(store, key));
  }
  close(): void {
    this.db.close();
  }
}

export const isPhoneFull = (e: unknown): boolean => (e as { name?: string } | null)?.name === "QuotaExceededError";
