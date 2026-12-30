// The app's state behind the screens: login, vaults on the phone, and cached views of each vault.
import { CHUNK, DEFAULT_VAULT_FOLDER } from "../config";
import { DropboxClient } from "../dropbox/client";
import { DropboxError, isKind } from "../dropbox/errors";
import type { Bytes } from "../dropbox/hash";
import { finishLogin, readReturn, Session, startLogin, withAccount, type KeyValue, type Login } from "../dropbox/login";
import { LinkIndex } from "../notes/links";
import { searchable, type SearchNote } from "../notes/search";
import { decode } from "../notes/text";
import { type Db, type Vault } from "../store/db";
import { pendingEdits, VaultStore, type Item, type Seen } from "../store/vaultstore";
import { SyncEngine, type Progress, type SyncEvent } from "../sync/engine";
import { isExcluded } from "../sync/names";
import { SyncRunner, type SyncState } from "../sync/runner";

export interface RemoteVault {
  name: string;
  path: string;
}

export type ModelEvent =
  | { type: "state" }
  | { type: "vaults" }
  | { type: "changed"; vault: string; keys: string[] }
  | { type: "conflict"; vault: string; path: string; key: string; copy: string; copyKey: string }
  | { type: "notice"; text: string };

export interface ModelOptions {
  db: Db;
  fetch?: typeof fetch;
  storage?: KeyValue;
  chunk?: number;
}

const RECENT = 30;

export class WrongAccount extends Error {
  constructor(email: string) {
    super(`The vaults on this phone belong to ${email}. Log in with that account, or log out first to remove them.`);
  }
}

export class Model {
  readonly db: Db;
  private session: Session | null = null;
  client: DropboxClient;
  private engine: SyncEngine;
  readonly runner: SyncRunner;
  folder = DEFAULT_VAULT_FOLDER;
  vaults: Vault[] = [];
  progress: Record<string, Progress> = {};
  private readonly storage: KeyValue;
  private readonly doFetch: typeof fetch;
  private readonly chunk: number;
  private readonly listeners = new Set<(e: ModelEvent) => void>();
  private readonly itemCache = new Map<string, Promise<Item[]>>();
  private readonly linkCache = new Map<string, Promise<LinkIndex>>();
  private readonly searchCache = new Map<string, Map<string, SearchNote>>();
  private readonly channel = typeof BroadcastChannel === "undefined" ? null : new BroadcastChannel("om-changes");

  private constructor(o: ModelOptions) {
    this.db = o.db;
    this.storage = o.storage ?? localStorage;
    this.doFetch = o.fetch ?? ((...a) => fetch(...a));
    this.chunk = o.chunk ?? CHUNK;
    this.client = this.makeClient();
    this.engine = new SyncEngine(this.db, this.client, (e) => this.onSync(e), this.chunk);
    this.runner = new SyncRunner(this.db, this.engine, () => this.emit({ type: "state" }));
    // Another tab changed the database.
    this.channel?.addEventListener("message", (m: MessageEvent<{ vault: string; keys: string[] }>) => this.applyChange(m.data.vault, m.data.keys));
  }

  static async start(o: ModelOptions): Promise<Model> {
    const m = new Model(o);
    const login = await m.db.get<Login>("kv", "login");
    if (login) m.session = new Session(login, (l) => m.db.put("kv", l, "login"), m.doFetch);
    m.folder = (await m.db.get<string>("kv", "folder")) ?? DEFAULT_VAULT_FOLDER;
    await m.loadVaults();
    return m;
  }

  private makeClient(): DropboxClient {
    return new DropboxClient(
      { token: (renew) => (this.session ? this.session.token(renew) : Promise.reject(new DropboxError("auth", "No account is connected"))) },
      () => this.folder,
      this.doFetch,
    );
  }

  // ------------------------------------------------------------------ events

  on(fn: (e: ModelEvent) => void): () => void {
    this.listeners.add(fn);
    return () => this.listeners.delete(fn);
  }

  private emit(e: ModelEvent): void {
    for (const f of [...this.listeners]) f(e);
  }

  notice(text: string): void {
    this.emit({ type: "notice", text });
  }

  private onSync(e: SyncEvent): void {
    if (e.type === "progress") {
      this.progress[e.vault] = e.progress;
      this.emit({ type: "state" });
    } else if (e.type === "changed") {
      this.changed(e.vault, e.keys);
    } else if (e.type === "conflict") {
      this.emit(e);
    } else {
      this.notice(`"${e.path}" was changed on another device, so it was not deleted.`);
    }
  }

  private changed(vault: string, keys: string[]): void {
    this.applyChange(vault, keys);
    this.channel?.postMessage({ vault, keys });
  }

  private applyChange(vault: string, keys: string[]): void {
    this.itemCache.delete(vault);
    this.linkCache.delete(vault);
    const s = this.searchCache.get(vault);
    if (s) for (const k of keys) s.delete(k);
    this.emit({ type: "changed", vault, keys });
  }

  // ------------------------------------------------------------------ login

  get login(): Login | null {
    return this.session?.current ?? null;
  }

  get state(): SyncState {
    return this.runner.state;
  }

  startLogin(redirect: string | null): Promise<string> {
    return startLogin(redirect, this.storage);
  }

  /** Complete a login if the app was opened by Dropbox's page. Returns an error to show, if any. */
  async returned(search: string): Promise<string | null> {
    const r = readReturn(search, this.storage);
    if (!r) return null;
    if ("error" in r) return r.error;
    try {
      await this.connect(r.code);
      return null;
    } catch (e) {
      return e instanceof Error ? e.message : "The login failed";
    }
  }

  async connect(code: string): Promise<void> {
    const login = await finishLogin(code, this.storage, this.doFetch);
    const session = new Session(login, async () => {}, this.doFetch);
    const probe = new DropboxClient(session, () => this.folder, this.doFetch);
    const known = await this.db.get<{ id: string; email: string }>("kv", "account");
    const account = await probe.account();
    if (known && known.id !== account.account_id && this.vaults.length) {
      await probe.revoke().catch(() => {});
      throw new WrongAccount(known.email);
    }
    const full = withAccount(session.current, account);
    await this.db.tx(["kv"], "readwrite", async (t) => {
      await t.put("kv", full, "login");
      await t.put("kv", { id: account.account_id, email: account.email }, "account");
    });
    this.session = new Session(full, (l) => this.db.put("kv", l, "login"), this.doFetch);
    await navigator.storage?.persist?.().catch(() => false);
    this.emit({ type: "vaults" });
    this.runner.start();
  }

  /** Notes whose edits would be lost. */
  async waiting(vault?: string): Promise<string[]> {
    return (await pendingEdits(this.db)).filter((p) => !vault || p.vault.id === vault).map((p) => p.path);
  }

  /** End the access and remove everything from this phone. */
  async logout(): Promise<void> {
    this.runner.stop();
    await this.client.revoke().catch(() => {});
    await this.runner.alone(async () => {
      this.session = null;
      await this.db.tx(["kv", "vaults", "files", "texts", "edits", "chunks"], "readwrite", async (t) => {
        for (const v of this.vaults) await t.removeVault(v.id);
        for (const k of await t.allKeys("kv")) await t.del("kv", k);
      });
    });
    this.folder = DEFAULT_VAULT_FOLDER;
    this.itemCache.clear();
    this.linkCache.clear();
    this.searchCache.clear();
    this.progress = {};
    await this.loadVaults();
  }

  // ------------------------------------------------------------------ vaults

  private async loadVaults(): Promise<void> {
    this.vaults = (await this.db.all<Vault>("vaults")).sort((a, b) => a.addedAt - b.addedAt);
    this.emit({ type: "vaults" });
  }

  /** Read again what the last sync saved about the vaults. */
  refreshVaults(): Promise<void> {
    return this.loadVaults();
  }

  async setFolder(path: string): Promise<void> {
    this.folder = path;
    await this.db.put("kv", path, "folder");
    this.emit({ type: "vaults" });
  }

  /** Folders of any place in the account, for choosing the vault folder. */
  async subfolders(path: string): Promise<RemoteVault[]> {
    return (await this.client.browse(path))
      .filter((m) => m[".tag"] === "folder")
      .map((m) => ({ name: m.name, path: m.path_display }))
      .sort((a, b) => a.name.localeCompare(b.name));
  }

  /** Vaults in the vault folder; `null` when that folder does not exist. */
  async remoteVaults(): Promise<RemoteVault[] | null> {
    let folders: RemoteVault[];
    try {
      folders = await this.subfolders(this.folder);
    } catch (e) {
      if (isKind(e, "not_found")) return null;
      throw e;
    }
    const isVault: boolean[] = [];
    const queue = folders.map((f, i) => ({ f, i }));
    await Promise.all(Array.from({ length: 6 }, async () => {
      for (let x = queue.shift(); x; x = queue.shift()) isVault[x.i] = (await this.client.metadata(`${x.f.path}/.obsidian`)) !== null;
    }));
    return folders.filter((_, i) => isVault[i]);
  }

  /** What adding a vault would download, and how much the phone still accepts. */
  async measure(v: RemoteVault): Promise<{ files: number; bytes: number; free: number | null }> {
    let [files, bytes] = [0, 0];
    let page = await this.client.listAll(v.path);
    for (;;) {
      for (const m of page.entries) {
        if (m[".tag"] !== "file" || isExcluded(m.path_lower.slice(v.path.length + 1))) continue;
        files++;
        bytes += m.size;
      }
      if (!page.has_more) break;
      page = await this.client.listMore(page.cursor);
    }
    const e = await navigator.storage?.estimate?.().catch(() => null);
    return { files, bytes, free: e?.quota ? e.quota - (e.usage ?? 0) : null };
  }

  async addVault(v: RemoteVault): Promise<Vault> {
    const vault: Vault = { id: crypto.randomUUID(), name: v.name, path: v.path, cursor: null, gen: 0, listing: false, addedAt: Date.now(), syncedAt: null, gone: false };
    await this.db.put("vaults", vault);
    await this.loadVaults();
    void this.runner.syncNow();
    return vault;
  }

  async removeVault(id: string): Promise<void> {
    await this.runner.alone(() =>
      this.db.tx(["vaults", "files", "texts", "edits", "chunks", "kv"], "readwrite", async (t) => {
        await t.removeVault(id);
        await t.del("kv", `recent:${id}`);
      }));
    delete this.progress[id];
    this.itemCache.delete(id);
    this.linkCache.delete(id);
    this.searchCache.delete(id);
    await this.loadVaults();
    void this.runner.request();
  }

  // ------------------------------------------------------------------ one vault

  store(vault: string): VaultStore {
    return new VaultStore(this.db, vault, this.chunk);
  }

  items(vault: string): Promise<Item[]> {
    let p = this.itemCache.get(vault);
    if (!p) this.itemCache.set(vault, (p = this.store(vault).items()));
    return p;
  }

  links(vault: string): Promise<LinkIndex> {
    let p = this.linkCache.get(vault);
    if (!p) this.linkCache.set(vault, (p = this.items(vault).then((l) => new LinkIndex(l.filter((i) => i.kind !== "folder").map((i) => i.key)))));
    return p;
  }

  async searchNotes(vault: string): Promise<SearchNote[]> {
    const items = (await this.items(vault)).filter((i) => i.kind === "note");
    let cache = this.searchCache.get(vault);
    if (!cache) this.searchCache.set(vault, (cache = new Map()));
    const missing = items.filter((i) => i.ready && !cache.has(i.key));
    if (missing.length > 20) {
      const all = await this.store(vault).readAll();
      for (const i of missing) cache.set(i.key, searchable(i.key, i.path, decode(all.get(i.key) ?? new Uint8Array())?.text ?? ""));
    } else {
      for (const i of missing) cache.set(i.key, searchable(i.key, i.path, decode((await this.store(vault).read(i.key)) ?? new Uint8Array())?.text ?? ""));
    }
    return items.map((i) => cache.get(i.key) ?? searchable(i.key, i.path, ""));
  }

  private edited(vault: string, key: string): void {
    this.changed(vault, [key]);
    this.runner.edited();
  }

  async save(vault: string, path: string, key: string, bytes: Bytes, seen: Seen): Promise<void> {
    if (await this.store(vault).save(path, bytes, seen)) this.edited(vault, key);
    else this.changed(vault, [key]);
  }

  async change(vault: string, key: string, change: (b: Bytes) => Bytes | null): Promise<boolean> {
    const done = await this.store(vault).change(key, change);
    if (done) this.edited(vault, key);
    return done;
  }

  async create(vault: string, path: string, key: string): Promise<boolean> {
    const done = await this.store(vault).create(path);
    if (done) this.edited(vault, key);
    return done;
  }

  async remove(vault: string, key: string): Promise<void> {
    await this.store(vault).remove(key);
    this.edited(vault, key);
  }

  async resolve(vault: string, ...args: Parameters<VaultStore["resolve"]>): Promise<void> {
    await this.store(vault).resolve(...args);
    this.itemCache.delete(vault);
    this.edited(vault, args[1].key);
  }

  // ------------------------------------------------------------------ recent notes

  async opened(vault: string, key: string): Promise<void> {
    await this.db.tx(["kv"], "readwrite", async (t) => {
      const old = (await t.get<Record<string, number>>("kv", `recent:${vault}`)) ?? {};
      const next = Object.entries({ ...old, [key]: Date.now() }).sort((a, b) => b[1] - a[1]).slice(0, RECENT);
      await t.put("kv", Object.fromEntries(next), `recent:${vault}`);
    });
  }

  /** Notes opened on this phone or changed anywhere, latest first. */
  async recent(vault: string, limit = 6): Promise<Item[]> {
    const opened = (await this.db.get<Record<string, number>>("kv", `recent:${vault}`)) ?? {};
    const at = (i: Item) => Math.max(opened[i.key] ?? 0, i.modified || 0);
    return (await this.items(vault)).filter((i) => i.kind === "note").sort((a, b) => at(b) - at(a)).slice(0, limit);
  }

  // ------------------------------------------------------------------ files

  /** Address of an attachment for an element's `src`: from the service worker, which can answer in
   *  parts, else from memory. */
  async fileUrl(vault: string, item: Item, type: string): Promise<{ url: string; release(): void } | null> {
    if (!item.ready) return null;
    if (item.hash && !item.pending && navigator.serviceWorker?.controller) {
      const name = encodeURIComponent(item.path.slice(item.path.lastIndexOf("/") + 1));
      return { url: `/_vault/${vault}/${item.hash}/${name}?size=${item.size}`, release: () => {} };
    }
    const bytes = await this.store(vault).readFile(item.key);
    if (!bytes) return null;
    const url = URL.createObjectURL(new Blob([bytes], { type }));
    return { url, release: () => URL.revokeObjectURL(url) };
  }
}
