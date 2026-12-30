// An in-memory Dropbox behind `fetch` (design D10): revisions, change cursors, conditional writes,
// ranges and injected faults. Used by the tests and by the demo mode, never by a release build.
import { contentHash, type Bytes } from "../dropbox/hash";
import type { FileMeta, Meta } from "../dropbox/client";

interface Stored {
  kind: "file" | "folder";
  id: string;
  path: string;
  rev: string;
  data: Bytes;
  hash: string;
  modified: string;
}

/** What to do with a request: `lost` applies it but drops the answer. */
export type Fault = "offline" | "lost" | "401" | "429" | "500" | "full";

export const FAKE_ACCOUNT = { account_id: "dbid:demo", email: "alex.phone@example.com", name: { display_name: "Alex Demo" } };

const json = (status: number, body: unknown, headers: Record<string, string> = {}) =>
  new Response(JSON.stringify(body), { status, headers: { "Content-Type": "application/json", ...headers } });
const err409 = (summary: string) => json(409, { error_summary: `${summary}/..`, error: {} });

export class FakeDropbox {
  private items = new Map<string, Stored>();
  private revs = new Map<string, { data: Bytes; path: string }>();
  private log: { path: string; meta: () => Meta }[] = [];
  private epoch = 0;
  private n = 0;
  /** Requests as `endpoint path`, for assertions. */
  readonly calls: string[] = [];
  /** Decides a fault for each request. */
  fault: (endpoint: string, path: string) => Fault | null = () => null;
  pageSize = 1000;
  retryAfter = "1";

  /** Put a file as another device would. */
  async put(path: string, data: string | Bytes, modified = Date.now()): Promise<FileMeta> {
    const bytes = typeof data === "string" ? new TextEncoder().encode(data) : data;
    return this.store(path, bytes, new Date(modified).toISOString().replace(/\.\d+Z/, "Z"));
  }

  mkdir(path: string): void {
    const key = path.toLowerCase();
    if (this.items.has(key) || !path) return;
    this.mkdir(path.slice(0, path.lastIndexOf("/")));
    this.items.set(key, { kind: "folder", id: `id:f${++this.n}`, path, rev: "", data: new Uint8Array(), hash: "", modified: "" });
    this.changed(key);
  }

  delete(path: string): void {
    const key = path.toLowerCase();
    const shown = this.items.get(key)?.path ?? path;
    for (const k of [...this.items.keys()]) if (k === key || k.startsWith(`${key}/`)) this.items.delete(k);
    this.log.push({ path: key, meta: () => ({ ".tag": "deleted", name: shown.split("/").pop()!, path_lower: key, path_display: shown }) });
  }

  text(path: string): string | null {
    const f = this.items.get(path.toLowerCase());
    return f?.kind === "file" ? new TextDecoder("utf-8", { ignoreBOM: true }).decode(f.data) : null;
  }

  bytes(path: string): Bytes | null {
    return this.items.get(path.toLowerCase())?.data ?? null;
  }

  files(): string[] {
    return [...this.items.values()].filter((i) => i.kind === "file").map((i) => i.path).sort();
  }

  /** Every text any revision ever had. */
  history(): string[] {
    return [...this.revs.values()].map((r) => new TextDecoder().decode(r.data));
  }

  /** Invalidate every cursor given so far. */
  resetCursors(): void {
    this.epoch++;
  }

  private async store(path: string, data: Bytes, modified: string): Promise<FileMeta> {
    const hash = await contentHash(data);
    this.mkdir(path.slice(0, path.lastIndexOf("/")));
    const key = path.toLowerCase();
    const old = this.items.get(key);
    const rev = `r${(++this.n).toString(16).padStart(12, "0")}`;
    this.items.set(key, { kind: "file", id: old?.id ?? `id:${this.n}`, path: old?.path ?? path, rev, data, hash, modified });
    this.revs.set(rev, { data, path: key });
    this.changed(key);
    return this.meta(key) as FileMeta;
  }

  private changed(key: string): void {
    this.log.push({ path: key, meta: () => this.meta(key) });
  }

  private meta(key: string): Meta {
    const i = this.items.get(key);
    const name = (i?.path ?? key).split("/").pop()!;
    if (!i) return { ".tag": "deleted", name, path_lower: key, path_display: key };
    const base = { id: i.id, name, path_lower: key, path_display: i.path };
    if (i.kind === "folder") return { ".tag": "folder", ...base };
    return { ".tag": "file", ...base, rev: i.rev, size: i.data.length, content_hash: i.hash, client_modified: i.modified, is_downloadable: true };
  }

  readonly fetch = (async (input: RequestInfo | URL, init: RequestInit = {}): Promise<Response> => {
    const url = String(input);
    const endpoint = url.replace(/^https:\/\/\w+\.dropboxapi\.com\/(2\/)?/, "");
    const headers = new Headers(init.headers);
    const apiArg = headers.get("Dropbox-API-Arg");
    const arg = (apiArg ? JSON.parse(apiArg) : typeof init.body === "string" ? JSON.parse(init.body) : {}) as Record<string, unknown>;
    const path = String(arg.path ?? "");
    this.calls.push(`${endpoint} ${path}`.trim());
    const fault = this.fault(endpoint, path);
    if (fault === "offline") throw new TypeError("Failed to fetch");
    if (fault === "401") return json(401, { error_summary: "expired_access_token/" });
    if (fault === "429") return json(429, { error_summary: "too_many_requests/" }, { "Retry-After": this.retryAfter });
    if (fault === "500") return new Response("oops", { status: 500 });
    if (fault === "full") return err409("path/insufficient_space");
    const res = await this.answer(endpoint, path, arg, headers, init.body);
    if (fault === "lost") throw new TypeError("Failed to fetch");
    return res;
  }) as typeof fetch;

  private async answer(endpoint: string, path: string, arg: Record<string, unknown>, headers: Headers, body: unknown): Promise<Response> {
    switch (endpoint) {
      case "oauth2/token":
        return json(200, { access_token: "fake-access", refresh_token: "fake-refresh", expires_in: 14400, account_id: FAKE_ACCOUNT.account_id });
      case "users/get_current_account":
        return json(200, FAKE_ACCOUNT);
      case "auth/token/revoke":
        return new Response("null", { status: 200 });
      case "files/list_folder": {
        const root = path.toLowerCase();
        if (root && !this.items.has(root)) return err409("path/not_found");
        const all = [...this.items.keys()].filter((k) =>
          arg.recursive ? k === root || k.startsWith(`${root}/`) : k.startsWith(`${root}/`) && !k.slice(root.length + 1).includes("/"));
        return this.page(all.map((k) => this.meta(k)), 0, root, this.log.length, !!arg.recursive);
      }
      case "files/list_folder/continue": {
        const c = JSON.parse(String(arg.cursor)) as { e: number; root: string; at: number; from: number; keys: string[] | null; rec: boolean };
        if (c.e !== this.epoch) return err409("reset");
        if (c.keys) return this.page(c.keys.map((k) => this.meta(k)), c.from, c.root, c.at, c.rec);
        const changes = this.log.slice(c.at).filter((l) => l.path === c.root || l.path.startsWith(`${c.root}/`));
        return this.page(changes.map((l) => l.meta()), 0, c.root, this.log.length, c.rec);
      }
      case "files/get_metadata": {
        const key = path.toLowerCase();
        return this.items.has(key) ? json(200, this.meta(key)) : err409("path/not_found");
      }
      case "files/download": {
        const f = path.startsWith("rev:") ? this.revs.get(path.slice(4)) : this.items.get(path.toLowerCase());
        if (!f) return err409("path/not_found");
        const m = headers.get("Range")?.match(/^bytes=(\d+)-(\d+)$/);
        if (!m) return new Response(f.data, { status: 200 });
        return new Response(f.data.slice(Number(m[1]), Number(m[2]) + 1), { status: 206 });
      }
      case "files/upload": {
        const key = path.toLowerCase();
        const mode = arg.mode as "add" | { update: string };
        const old = this.items.get(key);
        const ok = mode === "add" ? !old : old?.kind === "file" && old.rev === mode.update;
        if (!ok) return err409(`path/conflict/${old?.kind ?? "file"}`);
        return json(200, await this.store(path, new Uint8Array(body as Bytes), String(arg.client_modified)));
      }
      case "files/delete_v2": {
        const f = this.items.get(path.toLowerCase());
        if (!f) return err409("path_lookup/not_found");
        if (f.rev !== arg.parent_rev) return err409("path_write/conflict/file");
        const meta = this.meta(path.toLowerCase());
        this.delete(path);
        return json(200, { metadata: meta });
      }
      default:
        return json(400, { error_summary: `unknown ${endpoint}` });
    }
  }

  private page(entries: Meta[], from: number, root: string, at: number, rec: boolean): Response {
    const slice = entries.slice(from, from + this.pageSize);
    const more = from + slice.length < entries.length;
    const cursor = JSON.stringify({ e: this.epoch, root, at, from: from + slice.length, keys: more ? entries.map((e) => e.path_lower) : null, rec });
    return json(200, { entries: slice, cursor, has_more: more });
  }
}
