import type { Model, ModelEvent } from "../app/model";
import type { Vault } from "../store/db";
import { VaultStore, type Conflict, type Item } from "../store/vaultstore";
import { ago, count, h, icon, type IconName } from "./kit";

export interface Screen {
  el: HTMLElement;
  /** React to a change without building the screen again. */
  update?(e: ModelEvent): void;
  /** Called before the screen goes away: save, release. */
  leave?(): void | Promise<void>;
}

/** What to say about a vault's sync, the most important thing first. */
export interface Status {
  tone: "ok" | "busy" | "warn" | "error";
  text: string;
  icon: IconName;
}

export function statusOf(m: Model, v: Vault, items: Item[], conflicts: Conflict[]): Status {
  const s = m.state;
  const waiting = items.filter((i) => i.pending).length;
  const failed = items.filter((i) => i.error).length;
  const p = m.progress[v.id];
  if (s.needsLogin) return { tone: "error", text: "Log in again", icon: "alert" };
  if (v.gone) return { tone: "error", text: "No longer in Dropbox", icon: "alert" };
  if (s.errors[v.id]) return { tone: "error", text: s.errors[v.id], icon: "alert" };
  if (s.errors[""]) return { tone: "error", text: s.errors[""], icon: "alert" };
  if (s.offline) return { tone: "warn", text: waiting ? `Offline, ${count(waiting, "change")} waiting` : "Offline", icon: "offline" };
  if (s.phase === "downloading" && p && p.files < p.totalFiles) return { tone: "busy", text: `Downloading ${p.files} of ${p.totalFiles}`, icon: "sync" };
  if (s.phase !== "idle") return { tone: "busy", text: "Syncing", icon: "sync" };
  if (conflicts.length) return { tone: "warn", text: count(conflicts.length, "conflict"), icon: "alert" };
  if (failed) return { tone: "warn", text: `${count(failed, "file")} not synced`, icon: "alert" };
  if (waiting) return { tone: "warn", text: `${count(waiting, "change")} waiting`, icon: "sync" };
  return { tone: "ok", text: v.syncedAt ? `Synced ${ago(v.syncedAt)}` : "Not synced yet", icon: "check" };
}

export async function vaultStatus(m: Model, v: Vault): Promise<Status> {
  const items = await m.items(v.id);
  return statusOf(m, v, items, VaultStore.conflicts(items));
}

export const statusLine = (s: Status): HTMLElement => h("span", { class: `status ${s.tone}` }, icon(s.icon, 16), h("span", {}, s.text));

/** Run `fn` once after a burst of calls. */
export function soon(fn: () => void, ms = 80): () => void {
  let t = 0;
  return () => {
    clearTimeout(t);
    t = window.setTimeout(fn, ms);
  };
}
