// Names for new notes: usable on Windows, macOS, Dropbox and in Obsidian links. The Windows rules are
// those of src-tauri/src/sync/preflight.rs.

const FORBIDDEN = ["/", "\\", ":", "*", "?", '"', "<", ">", "|", "#", "^", "[", "]"];
const RESERVED = /^(con|prn|aux|nul|com[1-9]|lpt[1-9])(\..*)?$/i;
const LONG_PATH = 200;

/** Why `name` (without `.md`) cannot be used in `folder`, or `null`. */
export function nameProblem(name: string, folder = ""): string | null {
  const n = name.trim();
  if (!n) return "Enter a name.";
  const bad = [...n].find((c) => FORBIDDEN.includes(c));
  if (bad) return `The name cannot contain ${bad}`;
  if ([...n].some((c) => c.charCodeAt(0) < 32 || c.charCodeAt(0) === 127)) return "The name contains a character that cannot be used.";
  if (n.startsWith(".")) return "The name cannot start with a dot.";
  if (n.startsWith("~$")) return "The name cannot start with ~$";
  if (RESERVED.test(n)) return `Windows does not allow the name ${n}.`;
  if (`${folder}/${n}.md`.length > LONG_PATH) return "The name is too long.";
  return null;
}

export const notePath = (folder: string, name: string): string => `${folder ? `${folder}/` : ""}${name.trim().normalize("NFC")}.md`;

/** `Clients/Rossi.md` → `Rossi`. Other files keep their extension. */
export const title = (path: string): string => path.slice(path.lastIndexOf("/") + 1).replace(/\.md$/i, "");
export const folderOf = (path: string): string => path.slice(0, Math.max(0, path.lastIndexOf("/")));
export const extension = (path: string): string => (path.match(/\.([^./]+)$/)?.[1] ?? "").toLowerCase();
