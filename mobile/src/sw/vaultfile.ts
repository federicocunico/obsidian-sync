// Answers `/_vault/<vault>/<content hash>/<name>?size=<n>` from the pieces in the database, whole or
// in part (design D8). iOS plays audio and video only from a server that answers ranges.
import { mimeOf } from "../notes/types";

export interface VaultFile {
  vault: string;
  hash: string;
  size: number;
  type: string;
}

/** Longest part sent at once for an open-ended range: the browser asks for the next one. */
export const PART = 2 * 1024 * 1024;

export function parseVaultUrl(url: string): VaultFile | null {
  const u = new URL(url);
  const m = u.pathname.match(/^\/_vault\/([\w-]+)\/([\w-]+)\/([^/]+)$/);
  const size = Number(u.searchParams.get("size"));
  if (!m || !Number.isSafeInteger(size) || size < 0) return null;
  let name = m[3];
  try {
    name = decodeURIComponent(name);
  } catch {
    // Only the extension matters.
  }
  return { vault: m[1], hash: m[2], size, type: mimeOf(name) };
}

/** Only elements and `fetch` may read a vault file: opened as a page, an HTML or SVG file of the vault
 *  would run its scripts with the app's rights. */
export const mayRead = (r: Pick<Request, "mode" | "destination" | "method">): boolean =>
  r.method === "GET" && r.mode !== "navigate" && ["", "image", "audio", "video", "track"].includes(r.destination);

export function parseRange(header: string | null, size: number): { from: number; to: number } | "whole" | "invalid" {
  if (!header) return "whole";
  const m = header.match(/^bytes=(\d*)-(\d*)$/);
  if (!m || (!m[1] && !m[2])) return "whole";
  let from: number;
  let to: number;
  if (!m[1]) {
    from = Math.max(0, size - Number(m[2]));
    to = size - 1;
  } else {
    from = Number(m[1]);
    to = m[2] ? Math.min(Number(m[2]), size - 1) : Math.min(from + PART, size) - 1;
  }
  return from > to || from >= size ? "invalid" : { from, to };
}

export type ReadPiece = (f: VaultFile, index: number) => Promise<Uint8Array<ArrayBuffer> | null>;

async function read(f: VaultFile, from: number, to: number, piece: ReadPiece, chunk: number): Promise<Blob | null> {
  const parts: Uint8Array<ArrayBuffer>[] = [];
  for (let i = Math.floor(from / chunk); i * chunk <= to; i++) {
    const data = await piece(f, i);
    if (!data) return null;
    parts.push(data.subarray(Math.max(0, from - i * chunk), Math.min(data.length, to + 1 - i * chunk)));
  }
  return new Blob(parts, { type: f.type });
}

export async function vaultResponse(f: VaultFile, range: string | null, piece: ReadPiece, chunk: number): Promise<Response> {
  const headers: Record<string, string> = {
    "Content-Type": f.type,
    "Accept-Ranges": "bytes",
    "Cache-Control": "no-store",
    "X-Content-Type-Options": "nosniff",
    // Should the file ever be shown as a page: no scripts, no access to the app.
    "Content-Security-Policy": "default-src 'none'; style-src 'unsafe-inline'; img-src data:; sandbox",
  };
  const r = parseRange(range, f.size);
  if (r === "invalid") return new Response(null, { status: 416, headers: { ...headers, "Content-Range": `bytes */${f.size}` } });
  const { from, to } = r === "whole" ? { from: 0, to: f.size - 1 } : r;
  const body = f.size === 0 ? new Blob([], { type: f.type }) : await read(f, from, to, piece, chunk);
  if (!body) return new Response("Not on this phone", { status: 404, headers: { "Content-Type": "text/plain" } });
  headers["Content-Length"] = String(body.size);
  if (r === "whole") return new Response(body, { status: 200, headers });
  return new Response(body, { status: 206, headers: { ...headers, "Content-Range": `bytes ${from}-${to}/${f.size}` } });
}
