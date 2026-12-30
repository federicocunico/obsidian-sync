// The only module that talks to Dropbox's file API (design D3, D5). Every write is conditional, and
// no path outside the vault folder is ever sent.
import { DropboxError, fromSummary, isKind } from "./errors";
import type { Bytes } from "./hash";

const API = "https://api.dropboxapi.com/2/";
const CONTENT = "https://content.dropboxapi.com/2/";
const RPC_TIMEOUT = 60_000;
const CONTENT_TIMEOUT = 5 * 60_000;
const MAX_WAITS = 6;

export interface FileMeta {
  ".tag": "file";
  id: string;
  name: string;
  path_lower: string;
  path_display: string;
  rev: string;
  size: number;
  content_hash?: string;
  client_modified: string;
  is_downloadable?: boolean;
}
export interface FolderMeta {
  ".tag": "folder";
  id: string;
  name: string;
  path_lower: string;
  path_display: string;
}
export interface DeletedMeta {
  ".tag": "deleted";
  name: string;
  path_lower: string;
  path_display: string;
}
export type Meta = FileMeta | FolderMeta | DeletedMeta;

export interface ListPage {
  entries: Meta[];
  cursor: string;
  has_more: boolean;
}

export interface Account {
  account_id: string;
  email: string;
  name: { display_name: string };
}

/** Gives access tokens; `renew` asks for a new one after Dropbox refused the last. */
export interface TokenSource {
  token(renew?: boolean): Promise<string>;
}

/** Headers carry ASCII only: other characters as JSON escapes. */
export const headerJson = (v: unknown): string =>
  JSON.stringify(v).replace(/[\u007f-\uffff]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);

/** Dropbox dates have no milliseconds. */
export const dropboxDate = (ms: number): string => new Date(ms).toISOString().replace(/\.\d{3}Z$/, "Z");

export class DropboxClient {
  constructor(
    private readonly tokens: TokenSource,
    private readonly vaultFolder: () => string,
    private readonly doFetch: typeof fetch = (...a) => fetch(...a),
    private readonly sleep: (ms: number) => Promise<void> = (ms) => new Promise((r) => setTimeout(r, ms)),
  ) {}

  private guard(path: string): string {
    const root = this.vaultFolder().toLowerCase();
    const p = path.toLowerCase();
    const inside = p === root || p.startsWith(`${root}/`);
    if (!inside || p.split("/").some((s) => s === "." || s === "..")) {
      throw new DropboxError("outside", "The path is outside the vault folder");
    }
    return path;
  }

  /** One request, with a renewed token after a 401 and the waits Dropbox asks for. */
  private async send(url: string, init: () => RequestInit, timeout: number): Promise<Response> {
    let renewed = false;
    for (let waits = 0; ; ) {
      const token = await this.tokens.token();
      const req = init();
      let res: Response;
      try {
        res = await this.doFetch(url, {
          ...req,
          method: "POST",
          headers: { ...(req.headers as Record<string, string>), Authorization: `Bearer ${token}` },
          signal: AbortSignal.timeout(timeout),
        });
      } catch {
        throw new DropboxError("network", "Dropbox cannot be reached");
      }
      if (res.ok) return res;
      if (res.status === 401) {
        if (renewed) throw new DropboxError("auth", "Dropbox no longer accepts this login");
        renewed = true;
        await this.tokens.token(true);
        continue;
      }
      const body = await res.text().catch(() => "");
      let summary = "";
      try {
        summary = String((JSON.parse(body) as { error_summary?: string }).error_summary ?? "");
      } catch {
        // Not JSON: a proxy's or Dropbox's plain-text error.
      }
      if (res.status === 429 || summary.includes("too_many_write_operations")) {
        if (++waits > MAX_WAITS) throw new DropboxError("network", "Dropbox is receiving too many requests");
        const after = Number(res.headers.get("Retry-After"));
        await this.sleep((after > 0 ? after : 2 ** waits) * 1000);
        continue;
      }
      if (res.status === 409) throw fromSummary(summary);
      if (res.status >= 500) throw new DropboxError("network", "Dropbox is not working right now");
      if (res.status === 403) throw new DropboxError("other", "Dropbox does not allow this for your account");
      throw new DropboxError("other", `Dropbox refused the request (${res.status})`);
    }
  }

  private async rpc<T>(name: string, arg: unknown): Promise<T> {
    const res = await this.send(
      API + name,
      (): RequestInit => (arg === null ? {} : { headers: { "Content-Type": "application/json" }, body: JSON.stringify(arg) }),
      RPC_TIMEOUT,
    );
    const text = await res.text();
    return (text ? JSON.parse(text) : null) as T;
  }

  account(): Promise<Account> {
    return this.rpc("users/get_current_account", null);
  }

  /** End this login at Dropbox. */
  revoke(): Promise<void> {
    return this.rpc("auth/token/revoke", null);
  }

  /** Every entry of a folder, not recursive, anywhere in the account: only for the folder picker. */
  async browse(path: string): Promise<Meta[]> {
    const out: Meta[] = [];
    let page = await this.rpc<ListPage>("files/list_folder", { path: path === "/" ? "" : path, limit: 1000 });
    for (;;) {
      out.push(...page.entries);
      if (!page.has_more) return out;
      page = await this.rpc<ListPage>("files/list_folder/continue", { cursor: page.cursor });
    }
  }

  listAll(path: string): Promise<ListPage> {
    return this.rpc("files/list_folder", { path: this.guard(path), recursive: true, limit: 1000 });
  }

  listMore(cursor: string): Promise<ListPage> {
    return this.rpc("files/list_folder/continue", { cursor });
  }

  /** `null` when nothing is at that path. */
  async metadata(path: string): Promise<FileMeta | FolderMeta | null> {
    try {
      return await this.rpc("files/get_metadata", { path: this.guard(path) });
    } catch (e) {
      if (isKind(e, "not_found")) return null;
      throw e;
    }
  }

  /** The bytes of one revision, or of a part of it (`from`, `length`). */
  async download(file: { path: string; rev: string }, range?: { from: number; length: number }): Promise<Bytes> {
    this.guard(file.path);
    const res = await this.send(
      `${CONTENT}files/download`,
      () => ({
        headers: {
          "Dropbox-API-Arg": headerJson({ path: `rev:${file.rev}` }),
          ...(range ? { Range: `bytes=${range.from}-${range.from + range.length - 1}` } : {}),
        },
      }),
      CONTENT_TIMEOUT,
    );
    let data: Bytes;
    try {
      data = new Uint8Array(await res.arrayBuffer());
    } catch {
      throw new DropboxError("network", "The download was interrupted");
    }
    // A server that ignores Range answers 200 with the whole file.
    return range && res.status === 200 ? data.slice(range.from, range.from + range.length) : data;
  }

  /** Upload only if the file is still `rev`, or, without `rev`, only if the path is free. */
  async upload(path: string, data: Bytes, rev: string | null, modified: number): Promise<FileMeta> {
    this.guard(path);
    const arg = {
      path,
      mode: rev === null ? "add" : { ".tag": "update", update: rev },
      autorename: false,
      strict_conflict: true,
      mute: true,
      client_modified: dropboxDate(modified),
    };
    const res = await this.send(
      `${CONTENT}files/upload`,
      () => ({ headers: { "Content-Type": "application/octet-stream", "Dropbox-API-Arg": headerJson(arg) }, body: data }),
      CONTENT_TIMEOUT,
    );
    try {
      return (await res.json()) as FileMeta;
    } catch {
      throw new DropboxError("network", "Dropbox's answer did not arrive");
    }
  }

  /** Delete a file only if it is still `rev`. */
  async remove(path: string, rev: string): Promise<void> {
    await this.rpc("files/delete_v2", { path: this.guard(path), parent_rev: rev });
  }
}
