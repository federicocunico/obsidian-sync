// Which files the phone leaves out, and the names of conflict copies.

const ROOT_FOLDERS = [".obsidian", ".trash"];
const NAMES = [".ds_store", "thumbs.db", "desktop.ini", "icon\r", "icon␍"];

/** Never downloaded or shown (mobile-sync spec, "Files left out"). `path` is vault-relative. */
export function isExcluded(path: string): boolean {
  const parts = path.toLowerCase().split("/");
  if (ROOT_FOLDERS.includes(parts[0])) return true;
  return parts.some((p) => NAMES.includes(p) || p.startsWith("._") || p.startsWith("~$") || p.startsWith(".ogl-probe-"));
}

export const isNote = (path: string): boolean => /\.md$/i.test(path);

const split = (path: string): [string, string] => {
  const i = path.lastIndexOf("/") + 1;
  return [path.slice(0, i), path.slice(i)];
};

/** `a/Plan.md`, 2 → `a/Plan.conflict2.md`, as rclone names them for the desktop app. */
export function conflictName(path: string, n: number): string {
  const [dir, name] = split(path);
  const dot = name.lastIndexOf(".");
  return dot > 0 ? `${dir}${name.slice(0, dot)}.conflict${n}${name.slice(dot)}` : `${dir}${name}.conflict${n}`;
}

/** The file a conflict copy belongs to, or `null`. Same rule as `original_of` in
 *  src-tauri/src/sync/conflicts.rs. */
export function originalOf(copy: string): string | null {
  const [dir, name] = split(copy);
  const m = name.match(/^(.*)\.conflict\d+(\.[^./]+)?$/);
  const base = m ? m[1] + (m[2] ?? "") : "";
  return base ? dir + base : null;
}
