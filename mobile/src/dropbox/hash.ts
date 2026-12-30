// Dropbox content hash: SHA-256 of the joined SHA-256 of every 4 MiB block.
import { HASH_BLOCK } from "../config";

export type Bytes = Uint8Array<ArrayBuffer>;

export const hex = (b: Uint8Array): string => [...b].map((x) => x.toString(16).padStart(2, "0")).join("");

const sha256 = async (b: Bytes): Promise<Bytes> => new Uint8Array(await crypto.subtle.digest("SHA-256", b));

export function concat(parts: Uint8Array[]): Bytes {
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let at = 0;
  for (const p of parts) {
    out.set(p, at);
    at += p.length;
  }
  return out;
}

/** Joined block hashes of `data`, which must start at a block boundary of the file. */
export async function blockHashes(data: Bytes): Promise<Bytes> {
  const parts: Bytes[] = [];
  for (let i = 0; i < data.length; i += HASH_BLOCK) parts.push(await sha256(data.subarray(i, i + HASH_BLOCK)));
  return concat(parts);
}

/** The content hash of a file from the block hashes of its consecutive pieces. */
export const joinHashes = async (blocks: Uint8Array[]): Promise<string> => hex(await sha256(concat(blocks)));

export const contentHash = async (data: Bytes): Promise<string> => joinHashes([await blockHashes(data)]);
