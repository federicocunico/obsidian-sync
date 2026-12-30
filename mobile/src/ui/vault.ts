// Screens of one vault: folders and recent notes, search, sync details, conflicts.
import { diffLines } from "diff";
import type { Model } from "../app/model";
import { folderOf, nameProblem, notePath, title } from "../notes/names";
import { search, type Hit } from "../notes/search";
import { decode } from "../notes/text";
import { mediaOf } from "../notes/types";
import { keyOf, type Vault } from "../store/db";
import { byName, VaultStore, type Conflict, type Item } from "../store/vaultstore";
import { ago, banner, button, clear, confirmSheet, count, h, header, icon, messageOf, sheet, size, toast, type IconName } from "./kit";
import { loginAgain } from "./home";
import { go, replace, to } from "./nav";
import { soon, statusLine, statusOf, type Screen } from "./screen";

const iconOf = (i: Item): IconName => {
  if (i.kind === "folder") return "folder";
  if (i.kind === "note") return "note";
  const m = mediaOf(i.path);
  return m === "image" ? "image" : m === "audio" || m === "video" ? "play" : "file";
};

const linkOf = (v: string, i: Item): string => (i.kind === "folder" ? to.vault(v, i.key) : i.kind === "note" ? to.note(v, i.key) : to.file(v, i.key));

function itemRow(v: string, i: Item, sub?: string): HTMLElement {
  const note = i.pending ? "Not uploaded yet" : i.error ? "Not synced" : !i.ready ? "Downloading" : (sub ?? "");
  return h("a", { class: "row", href: linkOf(v, i) }, icon(iconOf(i)),
    h("span", { class: "grow" }, h("span", { class: "row-title" }, title(i.path)), note && h("span", { class: i.pending || i.error ? "row-sub warn-text" : "row-sub" }, note)));
}

/** Direct children of a folder, folders first. Folders are also deduced from the files in them. */
export function children(items: Item[], folder: string): Item[] {
  const out = new Map<string, Item>();
  const prefix = folder ? `${folder}/` : "";
  for (const i of items) {
    if (!i.key.startsWith(prefix) || i.key === folder) continue;
    const slash = i.key.indexOf("/", prefix.length);
    if (slash < 0) out.set(i.key, i);
    else {
      const key = i.key.slice(0, slash);
      if (!out.has(key)) out.set(key, { key, path: i.path.slice(0, slash), kind: "folder", size: 0, modified: 0, ready: true, pending: false, hash: "" });
    }
  }
  return [...out.values()].sort((a, b) => Number(b.kind === "folder") - Number(a.kind === "folder") || byName(title(a.path), title(b.path)));
}

/** Ask for a name and create the note. */
export async function newNote(m: Model, v: string, folder: string, suggested = ""): Promise<void> {
  const items = await m.items(v);
  const path = await sheet<string>("New note", (close) => {
    const input = h("input", { type: "text", value: suggested, "aria-label": "Name", placeholder: "Name", enterkeyhint: "done" });
    const error = h("p", { class: "error-text", role: "alert" });
    const create = () => {
      const problem = nameProblem(input.value, folder);
      const p = notePath(folder, input.value);
      const taken = !problem && items.find((i) => i.key === keyOf(p));
      error.textContent = problem ?? (taken ? `${title(taken.path)} already exists in this folder.` : "");
      if (!error.textContent) close(p);
    };
    input.addEventListener("keydown", (e) => e.key === "Enter" && create());
    setTimeout(() => (input.focus(), input.select()), 50);
    return [
      h("p", { class: "muted" }, folder ? `In ${folder}` : "In the vault's main folder"),
      input, error,
      h("div", { class: "sheet-actions" }, button("Create", create, "primary"), button("Cancel", () => close(null))),
    ];
  });
  if (!path) return;
  if (await m.create(v, path, keyOf(path))) go(to.edit(v, keyOf(path)));
  else toast("A file with this name already exists.");
}

function bottomBar(m: Model, v: Vault, active: "files" | "search" | "sync", folder = ""): HTMLElement {
  const tab = (name: typeof active, label: string, i: IconName, href: string) =>
    h("a", { class: `tab${active === name ? " on" : ""}`, href, ...(active === name ? { "aria-current": "page" } : {}) }, icon(i), label);
  return h("nav", { class: "bottom-bar", "aria-label": "Vault" },
    tab("files", "Notes", "folder", to.vault(v.id)),
    tab("search", "Search", "search", to.search(v.id)),
    h("button", { type: "button", class: "tab", onclick: () => void newNote(m, v.id, folder).catch((e) => toast(messageOf(e))) }, icon("plus"), "New note"),
    tab("sync", "Sync", "sync", to.sync(v.id)));
}

export function vaultScreen(m: Model, v: Vault, folder: string): Screen {
  const status = h("a", { class: "status-link", href: to.sync(v.id) });
  const top = h("div", {});
  const body = h("div", {});
  let shown = "";
  const draw = async () => {
    const items = await m.items(v.id);
    const conflicts = VaultStore.conflicts(items);
    const current = m.vaults.find((x) => x.id === v.id) ?? v;
    clear(status, statusLine(statusOf(m, current, items, conflicts)));
    clear(top, m.state.needsLogin && loginAgain(m),
      !folder && conflicts.length > 0 && h("a", { class: "banner warn", href: conflicts.length === 1 ? to.conflict(v.id, conflicts[0].path) : to.sync(v.id) },
        h("p", {}, conflicts.length === 1 ? `There are two versions of ${title(conflicts[0].path)}.` : `${conflicts.length} notes have more than one version.`), h("span", { class: "link" }, "Compare")));
    const list = children(items, folder);
    const recent = folder ? [] : (await m.recent(v.id)).filter((r) => r.ready);
    const next = JSON.stringify([list, recent.map((r) => r.key)]);
    if (next === shown) return;
    shown = next;
    clear(body,
      recent.length > 3 && items.filter((i) => i.kind === "note").length > 6 && h("section", {}, h("h2", { class: "section" }, "Recent"),
        h("div", { class: "recent" }, ...recent.map((r) => h("a", { class: "recent-card", href: linkOf(v.id, r) }, h("span", { class: "recent-title" }, title(r.path)), h("span", { class: "row-sub" }, folderOf(r.path) || v.name))))),
      h("div", { class: "rows" }, ...list.map((i) => itemRow(v.id, i))),
      !list.length && h("p", { class: "empty" }, current.syncedAt || folder ? "Nothing here yet." : "Reading the list of files from Dropbox."));
  };
  void draw();
  void m.items(v.id).then((l) => {
    const f = l.find((i) => i.key === folder);
    if (f) head.querySelector("h1")!.textContent = title(f.path);
  });
  const parent = folder.includes("/") ? to.vault(v.id, folder.slice(0, folder.lastIndexOf("/"))) : to.vault(v.id);
  const head = header({ title: folder ? folder.slice(folder.lastIndexOf("/") + 1) : v.name, back: folder ? parent : to.home() });
  return { el: h("main", { class: "with-bar" }, head, status, top, body, bottomBar(m, v, "files", folder)), update: soon(() => void draw()) };
}

function marked(hit: Hit): (Node | string)[] {
  const out: (Node | string)[] = [];
  let at = 0;
  for (const [a, b] of hit.marks) {
    out.push(hit.passage.slice(at, a), h("mark", {}, hit.passage.slice(a, b)));
    at = b;
  }
  out.push(hit.passage.slice(at));
  return out;
}

export function searchScreen(m: Model, v: Vault, query: string): Screen {
  const results = h("div", { class: "rows" });
  const input = h("input", { type: "search", value: query, placeholder: `Search in ${v.name}`, "aria-label": "Search", autocapitalize: "off", autocorrect: "off", enterkeyhint: "search" });
  const draw = async () => {
    const q = input.value;
    history.replaceState(history.state, "", to.search(v.id, q));
    if (!q.trim()) return clear(results, h("p", { class: "empty" }, "Search in names and text. It works without a connection."));
    const hits = search(await m.searchNotes(v.id), q);
    if (input.value !== q) return;
    clear(results, ...hits.map((x) => h("a", { class: "row", href: to.note(v.id, x.key) }, icon("note"),
      h("span", { class: "grow" }, h("span", { class: "row-title" }, title(x.path)), folderOf(x.path) && h("span", { class: "row-sub" }, folderOf(x.path)), x.passage && h("span", { class: "passage" }, ...marked(x))))),
      !hits.length && h("p", { class: "empty" }, `Nothing found for "${q.trim()}".`));
  };
  const typed = soon(() => void draw(), 120);
  input.addEventListener("input", typed);
  void draw();
  if (!query) setTimeout(() => input.focus(), 50);
  return { el: h("main", { class: "with-bar" }, header({ title: "Search", back: to.vault(v.id) }), h("div", { class: "search-box" }, icon("search", 20), input), results, bottomBar(m, v, "search")), update: (e) => e.type === "changed" && typed() };
}

export function syncScreen(m: Model, v: Vault): Screen {
  const body = h("div", {});
  const remove = async () => {
    const waiting = await m.waiting(v.id);
    const ok = await confirmSheet(`Remove ${v.name} from this phone`, [
      ...(waiting.length ? [banner("warn", `${count(waiting.length, "change")} not uploaded yet will be lost:`), h("ul", { class: "names" }, ...waiting.slice(0, 20).map((w) => h("li", {}, w)))] : []),
      "The vault stays in Dropbox and on your other devices.",
    ], "Remove from this phone", true);
    if (!ok) return;
    await m.removeVault(v.id);
    replace(to.home());
  };
  const draw = async () => {
    const items = await m.items(v.id);
    const conflicts = VaultStore.conflicts(items);
    const cur = m.vaults.find((x) => x.id === v.id) ?? v;
    const waiting = items.filter((i) => i.pending);
    const failed = items.filter((i) => i.error && !i.pending);
    const p = m.progress[v.id];
    const downloading = p && p.files < p.totalFiles;
    const files = items.filter((i) => i.kind !== "folder");
    const busy = m.state.phase !== "idle";
    clear(body,
      m.state.needsLogin && loginAgain(m),
      h("div", { class: "sync-head" }, statusLine(statusOf(m, cur, items, conflicts)),
        downloading && h("progress", { max: String(p.totalBytes || 1), value: String(p.bytes) }),
        downloading && h("p", { class: "muted" }, `${size(p.bytes)} of ${size(p.totalBytes)}. Keep the app open: the download stops when you leave it, and continues when you return.`),
        cur.gone && h("p", {}, `The folder ${cur.path} is no longer in Dropbox. This phone still has its copy.`),
        !downloading && h("p", { class: "muted" }, `${count(files.length, "file")}, ${size(files.reduce((n, i) => n + i.size, 0))}${cur.syncedAt ? `. Last sync ${ago(cur.syncedAt)}` : ""}.`),
        button(busy ? "Syncing" : "Sync now", () => void m.runner.syncNow(), "primary", busy)),
      conflicts.length > 0 && h("section", {}, h("h2", { class: "section" }, "Conflicts"),
        h("p", { class: "hint" }, "These notes changed in two places at once. Nothing was lost: compare the versions and choose."),
        h("div", { class: "rows" }, ...conflicts.map((c) => h("a", { class: "row", href: to.conflict(v.id, c.path) }, icon("alert"), h("span", { class: "grow" }, h("span", { class: "row-title" }, title(c.path)), folderOf(c.path) && h("span", { class: "row-sub" }, folderOf(c.path))))))),
      waiting.length > 0 && h("section", {}, h("h2", { class: "section" }, "Waiting to be uploaded"),
        h("div", { class: "rows" }, ...waiting.map((i) => h("a", { class: "row", href: linkOf(v.id, i) }, icon(iconOf(i)), h("span", { class: "grow" }, h("span", { class: "row-title" }, title(i.path)), i.error && h("span", { class: "row-sub warn-text" }, i.error)))))),
      failed.length > 0 && h("section", {}, h("h2", { class: "section" }, "Not synced"),
        h("p", { class: "hint" }, "The rest of the vault is not affected. \"Sync now\" tries these files again."),
        h("div", { class: "rows" }, ...failed.map((i) => h("div", { class: "row" }, icon(iconOf(i)), h("span", { class: "grow" }, h("span", { class: "row-title" }, i.path), h("span", { class: "row-sub warn-text" }, i.error!)))))),
      h("div", { class: "stack pad" }, button("Remove from this phone", () => void remove().catch((e) => toast(messageOf(e))), "danger-quiet")));
  };
  void draw();
  return { el: h("main", { class: "with-bar" }, header({ title: "Sync", back: to.vault(v.id) }), body, bottomBar(m, v, "sync")), update: soon(() => void draw()) };
}

// -------------------------------------------------------------------- conflicts

export function conflictScreen(m: Model, v: Vault, path: string): Screen {
  const body = h("div", {});
  let shown = "";
  const draw = async () => {
    const items = await m.items(v.id);
    const c = VaultStore.conflicts(items).find((x) => keyOf(x.path) === keyOf(path));
    if (!c) return clear(body, h("div", { class: "empty" }, h("p", {}, "This conflict is resolved."), h("a", { class: "button primary", href: to.note(v.id, keyOf(path)) }, `Open ${title(path)}`)));
    const [a, b] = c.note ? [c.note, c.copies[0]] : [c.copies[0], c.copies[1] ?? null];
    const next = JSON.stringify([a, b, c.copies.length]);
    if (next === shown) return;
    shown = next;
    await compare(c, a, b);
  };
  const keep = async (c: Conflict, kept: Item, dropped: Item[], what: string) => {
    if (!(await confirmSheet(what, [dropped.length ? "The other version is deleted. Dropbox keeps deleted files for a while." : "The copy gets the note's name."], what))) return;
    try {
      await m.resolve(v.id, c, kept, dropped);
      toast(`Kept as ${title(c.path)}`);
    } catch (e) {
      toast(messageOf(e));
    }
  };
  const compare = async (c: Conflict, a: Item, b: Item | null) => {
    const label = (i: Item) => title(i.path);
    const describe = (i: Item, side: string) => h("div", { class: `version ${side}` }, h("strong", {}, title(i.path)), h("span", { class: "muted" }, `Changed ${ago(i.modified)}`));
    const actions = h("div", { class: "stack pad" },
      button(`Keep ${label(a)}`, () => void keep(c, a, b ? [b] : [], `Keep ${label(a)}`), "primary"),
      b && button(`Keep ${label(b)}`, () => void keep(c, b, [a], `Keep ${label(b)}`), "primary"),
      h("a", { class: "button", href: to.note(v.id, a.key) }, `Open ${title(a.path)}`),
      b && h("a", { class: "button", href: to.note(v.id, b.key) }, `Open ${title(b.path)}`),
      h("p", { class: "muted small" }, "To keep both, leave them as they are, or copy what you need from one to the other."));
    const more = c.copies.length > (c.note ? 1 : 2) && h("p", { class: "hint" }, `${c.copies.length} copies in all. The next one is shown after this choice.`);
    let diff: HTMLElement | null = null;
    if (b && a.kind === "note" && b.kind === "note") {
      const store = m.store(v.id);
      const [x, y] = [decode((await store.read(a.key)) ?? new Uint8Array()), decode((await store.read(b.key)) ?? new Uint8Array())];
      if (x && y) {
        const parts = diffLines(x.text, y.text);
        diff = parts.some((p) => p.added || p.removed)
          ? h("div", { class: "diff" }, ...parts.map((p) => {
              const lines = p.value.replace(/\n$/, "").split("\n");
              if (!p.added && !p.removed && lines.length > 6) return h("div", { class: "same" }, `${lines.slice(0, 2).join("\n")}\n`, h("span", { class: "skipped" }, `${count(lines.length - 4, "equal line")}`), `\n${lines.slice(-2).join("\n")}`);
              return h("div", { class: p.removed ? "only-a" : p.added ? "only-b" : "same" }, h("span", { class: "sr" }, p.removed ? `Only in ${title(a.path)}: ` : p.added ? `Only in ${title(b.path)}: ` : ""), p.value.replace(/\n$/, "") || " ");
            }))
          : h("p", { class: "hint" }, "The two versions have the same text.");
      }
    }
    clear(body, h("div", { class: "versions" }, describe(a, "a"), b && describe(b, "b")), more, diff, actions);
  };
  void draw();
  return { el: h("main", {}, header({ title: title(path), back: to.sync(v.id) }), h("p", { class: "hint" }, "This note changed in two places at once. Both versions were kept."), body), update: soon(() => void draw()) };
}
