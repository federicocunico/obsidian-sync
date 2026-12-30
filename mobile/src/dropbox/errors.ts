// Dropbox failures as the app needs to tell them apart. Messages are shown to the user and never
// contain tokens, headers or note text.

export type ErrorKind =
  | "auth" // log in again
  | "network" // offline, timeout, 5xx: try again later
  | "conflict" // the file is not the expected revision, or the path is taken
  | "not_found"
  | "reset" // the list cursor is no longer valid
  | "no_space" // the user's Dropbox is full
  | "outside" // a path outside the vault folder: a bug, never sent
  | "other";

export class DropboxError extends Error {
  constructor(readonly kind: ErrorKind, message: string, readonly summary = "") {
    super(message);
    this.name = "DropboxError";
  }
}

export function isKind(e: unknown, ...kinds: ErrorKind[]): e is DropboxError {
  return e instanceof DropboxError && kinds.includes(e.kind);
}

/** Map a 409 `error_summary` such as `path/conflict/file/..`. */
export function fromSummary(summary: string): DropboxError {
  const s = summary.toLowerCase();
  if (s.startsWith("reset")) return new DropboxError("reset", "The list of changes must be read again", summary);
  if (s.includes("conflict")) return new DropboxError("conflict", "The file changed in Dropbox", summary);
  if (s.includes("not_found")) return new DropboxError("not_found", "Not found in Dropbox", summary);
  if (s.includes("insufficient_space")) return new DropboxError("no_space", "Your Dropbox is full", summary);
  if (s.includes("disallowed_name")) return new DropboxError("other", "Dropbox does not accept this file name", summary);
  if (s.includes("malformed_path")) return new DropboxError("other", "Dropbox does not accept this path", summary);
  if (s.includes("no_write_permission")) return new DropboxError("other", "You cannot change files in this Dropbox folder", summary);
  if (s.includes("restricted_content")) return new DropboxError("other", "Dropbox restricts this file", summary);
  if (s.includes("unsupported_file")) return new DropboxError("other", "Dropbox cannot download this kind of file", summary);
  if (s.includes("locked")) return new DropboxError("other", "The file is locked in Dropbox", summary);
  return new DropboxError("other", `Dropbox refused the request (${summary.replace(/[/.]+$/, "") || "unknown reason"})`, summary);
}
