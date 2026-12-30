// Addresses of the screens, kept in the hash so that the phone's own Back gesture works.

export type Route =
  | { name: "home" }
  | { name: "add" }
  | { name: "folder" }
  | { name: "settings" }
  | { name: "vault"; vault: string; folder: string }
  | { name: "search"; vault: string; query: string }
  | { name: "note"; vault: string; key: string; anchor: string }
  | { name: "edit"; vault: string; key: string }
  | { name: "file"; vault: string; key: string }
  | { name: "sync"; vault: string }
  | { name: "conflict"; vault: string; path: string };

const e = encodeURIComponent;

export const to = {
  home: () => "#/",
  add: () => "#/add",
  folder: () => "#/folder",
  settings: () => "#/settings",
  vault: (v: string, folder = "") => `#/v/${v}${folder ? `?f=${e(folder)}` : ""}`,
  search: (v: string, q = "") => `#/v/${v}/search${q ? `?q=${e(q)}` : ""}`,
  note: (v: string, key: string, anchor = "") => `#/v/${v}/note?k=${e(key)}${anchor ? `&h=${e(anchor)}` : ""}`,
  edit: (v: string, key: string) => `#/v/${v}/edit?k=${e(key)}`,
  file: (v: string, key: string) => `#/v/${v}/file?k=${e(key)}`,
  sync: (v: string) => `#/v/${v}/sync`,
  conflict: (v: string, path: string) => `#/v/${v}/conflict?p=${e(path)}`,
};

export function parseRoute(hash: string): Route {
  const [path, query = ""] = hash.replace(/^#\/?/, "").split("?");
  const q = new URLSearchParams(query);
  const parts = path.split("/");
  if (parts[0] === "add" || parts[0] === "folder" || parts[0] === "settings") return { name: parts[0] };
  if (parts[0] !== "v" || !parts[1]) return { name: "home" };
  const vault = parts[1];
  const key = q.get("k") ?? "";
  switch (parts[2]) {
    case "search": return { name: "search", vault, query: q.get("q") ?? "" };
    case "note": return { name: "note", vault, key, anchor: q.get("h") ?? "" };
    case "edit": return { name: "edit", vault, key };
    case "file": return { name: "file", vault, key };
    case "sync": return { name: "sync", vault };
    case "conflict": return { name: "conflict", vault, path: q.get("p") ?? "" };
    default: return { name: "vault", vault, folder: q.get("f") ?? "" };
  }
}

export const go = (hash: string): void => void (location.hash = hash);
/** Go to `hash` without leaving the current screen in the history. */
export function replace(hash: string): void {
  replacing = true;
  location.replace(hash);
}
let replacing = false;
export const wasReplaced = (): boolean => {
  const r = replacing;
  replacing = false;
  return r;
};

/** Screens visited in this session, to tell a step back from a step forward. */
const visited: string[] = [];

/** Record the current address. Returns whether the user went back to it. */
export function visit(hash: string, replaced: boolean): "back" | "forward" {
  if (visited.length > 1 && visited[visited.length - 2] === hash && !replaced) {
    visited.pop();
    return "back";
  }
  if (replaced) visited.pop();
  if (visited[visited.length - 1] !== hash) visited.push(hash);
  return "forward";
}

/** Back to the screen the user came from, or to `parent` when the app was opened here. */
export function back(parent: string): void {
  if (visited.length > 1) history.back();
  else replace(parent);
}

/** Show `hash` in place of the current screen; when the user came from it, go back to it. */
export function leaveTo(hash: string): void {
  if (visited[visited.length - 2] === hash) history.back();
  else replace(hash);
}
