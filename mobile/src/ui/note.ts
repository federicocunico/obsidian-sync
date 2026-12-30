// Screens of one note or file: reading, writing, attachments.
import type { Model, ModelEvent } from "../app/model";
import { folderOf, title } from "../notes/names";
import { decode, encode, type TextDoc } from "../notes/text";
import { mediaOf, mimeOf } from "../notes/types";
import { keyOf, type Vault } from "../store/db";
import { sameBytes, VaultStore, type Item, type Seen } from "../store/vaultstore";
import { banner, button, clear, confirmSheet, h, header, icon, iconButton, menu, messageOf, size, spinner, toast } from "./kit";
import { go, leaveTo, replace, to } from "./nav";
import { connect, openPage, renderNote, scrollToAnchor, wordCount, type Page } from "./reader";
import { soon, type Screen } from "./screen";
import { newNote } from "./vault";

const SAVE_AFTER = 400;

async function share(m: Model, v: Vault, i: Item): Promise<void> {
  const bytes = await m.store(v.id).readFile(i.key);
  if (!bytes) return toast("This file is not on the phone yet.");
  const name = i.path.slice(i.path.lastIndexOf("/") + 1);
  const type = i.kind === "note" ? "text/markdown" : mimeOf(i.path);
  const file = new File([bytes], name, { type });
  // Some types cannot be shared as they are: as plain text or bytes they can.
  for (const f of [file, new File([bytes], name, { type: i.kind === "note" ? "text/plain" : "application/octet-stream" })]) {
    if (!navigator.canShare?.({ files: [f] })) continue;
    return navigator.share({ files: [f] }).catch((e: Error) => {
      if (e.name !== "AbortError") throw e;
    });
  }
  const url = URL.createObjectURL(new Blob([bytes], { type: "application/octet-stream" }));
  h("a", { href: url, download: name }).click();
  setTimeout(() => URL.revokeObjectURL(url), 60_000);
}

async function remove(m: Model, v: Vault, i: Item): Promise<void> {
  if (!(await confirmSheet(`Delete ${title(i.path)}`, ["The note is deleted here and in Dropbox. Dropbox keeps deleted files for a while, so you can restore it from its website."], "Delete note", true))) return;
  await m.remove(v.id, i.key);
  toast(`${title(i.path)} deleted`);
  replace(to.vault(v.id, folderOf(i.key)));
}

export function noteScreen(m: Model, v: Vault, key: string, anchor: string): Screen {
  const prose = h("article", { class: "prose" });
  const heading = h("h1", { class: "note-title" });
  const notices = h("div", {});
  let page: Page | null = null;
  let item: Item | undefined;
  let shown: Uint8Array | null = null;
  let first = true;

  const release = () => page?.cleanup.splice(0).forEach((f) => f());
  const draw = async (force = false) => {
    const items = await m.items(v.id);
    item = items.find((i) => i.key === key);
    const conflict = VaultStore.conflicts(items).find((c) => keyOf(c.path) === key || c.copies.some((x) => x.key === key));
    heading.textContent = item ? title(item.path) : "";
    clear(notices,
      item?.pending && h("p", { class: "status warn note-status" }, icon("sync", 16), h("span", {}, item.error ?? "Not uploaded yet")),
      conflict && h("a", { class: "banner warn", href: to.conflict(v.id, conflict.path) }, h("p", {}, "This note has more than one version."), h("span", { class: "link" }, "Compare")));
    edit.hidden = !item;
    if (!item) return clear(prose, h("div", { class: "empty" }, h("p", {}, "This note is no longer in the vault."), h("a", { class: "button", href: to.vault(v.id) }, `Back to ${v.name}`)));
    const bytes = await m.store(v.id).read(key);
    if (!bytes) return clear(prose, item.error ? banner("error", item.error) : spinner("Downloading this note"));
    if (!force && shown && sameBytes(shown, bytes)) return;
    const doc = decode(bytes);
    if (!doc) {
      edit.hidden = true;
      return clear(prose, banner("warn", "This file is not UTF-8 text, so it is shown as it is and cannot be edited here."), h("pre", {}, new TextDecoder("windows-1252").decode(bytes)));
    }
    shown = bytes;
    const next = await openPage(m, v.id, (target) => void newNote(m, v.id, target.includes("/") ? folderOf(target) : folderOf(item?.path ?? ""), title(target)).catch((e) => toast(messageOf(e))));
    // Drawn aside and swapped in, so that the page does not jump.
    const fresh = h("article", { class: "prose" });
    await renderNote(fresh, doc.text, key, next);
    const y = window.scrollY;
    release();
    page = next;
    prose.dataset.note = key;
    clear(prose, ...(fresh.childNodes as unknown as Node[]));
    if (!doc.text.trim()) clear(prose, h("p", { class: "empty" }, "This note is empty."));
    if (first && anchor) scrollToAnchor(prose, anchor);
    else if (!first) window.scrollTo(0, y);
    first = false;
  };
  const edit = h("a", { class: "fab", href: to.edit(v.id, key), "aria-label": "Edit" }, icon("edit"), "Edit");
  connect(prose, () => page);
  const ready = draw().catch((e) => clear(prose, banner("error", messageOf(e))));
  void m.opened(v.id, key);
  const redraw = soon(() => void draw().catch((e) => toast(messageOf(e))), 40);
  const more = async () => {
    if (!item) return;
    const i = item;
    const text = decode((await m.store(v.id).read(key)) ?? new Uint8Array())?.text ?? "";
    void menu(`${title(i.path)}, ${wordCount(text)}`, [
      { label: "Edit", icon: "edit", run: () => go(to.edit(v.id, key)) },
      { label: "Share", icon: "share", run: () => void share(m, v, i).catch((e) => toast(messageOf(e))) },
      { label: "Show in its folder", icon: "folder", run: () => go(to.vault(v.id, folderOf(key))) },
      { label: "Delete note", icon: "alert", danger: true, run: () => void remove(m, v, i).catch((e) => toast(messageOf(e))) },
    ]);
  };
  return {
    el: h("main", { class: "note" }, header({ title: "", back: to.vault(v.id, folderOf(key)), actions: [iconButton("more", "More", () => void more())] }), heading, notices, prose, edit),
    ready,
    update: (e: ModelEvent) => {
      if (e.type !== "changed") return;
      if (e.keys.includes(key)) redraw();
      // An attachment shown in the note arrived.
      else if (prose.querySelector("[data-waiting]") && e.keys.some((k) => prose.querySelector(`[data-waiting="${CSS.escape(k)}"]`))) void draw(true);
    },
    leave: release,
  } as Screen & { ready: Promise<unknown> };
}

export function editScreen(m: Model, v: Vault, startKey: string): Screen {
  let key = startKey;
  let path = "";
  let doc: TextDoc | null = null;
  /** The bytes and revision the text in the editor is based on. */
  let seen: Seen | null = null;
  let editor: import("./editor").Editor | null = null;
  let timer = 0;
  let saving: Promise<void> = Promise.resolve();
  let dirty = false;
  const state = h("span", { class: "edit-state", role: "status" });
  const area = h("div", { class: "editor" }, spinner("Opening the editor"));
  const bar = h("div", { class: "toolbar", role: "toolbar", "aria-label": "Formatting" });

  const save = (): Promise<void> => {
    clearTimeout(timer);
    saving = saving.then(async () => {
      if (!dirty || !editor || !doc || !seen) return;
      dirty = false;
      const text = editor.text();
      const bytes = encode(doc, text);
      try {
        await m.save(v.id, path, key, bytes, seen);
        seen = { bytes, rev: seen.rev };
        doc = decode(bytes)!;
        if (!dirty) state.textContent = "Saved";
      } catch (e) {
        dirty = true;
        state.textContent = "Not saved";
        toast(`The note could not be saved: ${messageOf(e)}`);
      }
    });
    return saving;
  };
  const typed = () => {
    dirty = true;
    state.textContent = "";
    clearTimeout(timer);
    timer = window.setTimeout(() => void save(), SAVE_AFTER);
  };
  const open = async () => {
    const item = (await m.items(v.id)).find((i) => i.key === key);
    seen = await m.store(v.id).open(key);
    doc = seen && decode(seen.bytes);
    if (!item || !seen || !doc) return clear(area, banner("error", "This note cannot be edited."));
    path = item.path;
    const { createEditor, TOOLBAR } = await import("./editor");
    editor = createEditor(doc.text, typed);
    clear(area, editor.el);
    clear(bar, ...TOOLBAR.map((t) => {
      const b = iconButton(t.icon, t.label, () => editor?.run(t.command));
      // Keep the keyboard open.
      b.addEventListener("pointerdown", (e) => e.preventDefault());
      return b;
    }));
    heading.textContent = title(path);
    editor.focus();
  };
  void open().catch((e) => clear(area, banner("error", messageOf(e))));

  // The toolbar stays above the keyboard: iOS moves the visible part of the page, not the layout.
  const vv = window.visualViewport;
  const place = () => vv && bar.style.setProperty("--keyboard", `${Math.max(0, window.innerHeight - vv.height - vv.offsetTop)}px`);
  vv?.addEventListener("resize", place);
  vv?.addEventListener("scroll", place);
  const hidden = () => document.visibilityState === "hidden" && void save();
  document.addEventListener("visibilitychange", hidden);
  window.addEventListener("pagehide", hidden);

  const done = () => void save().then(() => leaveTo(to.note(v.id, key)));
  const heading = h("h1", { class: "top-title" });
  const el = h("main", { class: "edit" },
    h("header", { class: "top" }, heading, state, h("div", { class: "top-actions" }, button("Done", done, "primary"))),
    area, bar);

  /** The note changed under the editor. */
  const refresh = async () => {
    await saving;
    if (dirty || !editor || !seen) return; // The next save decides: Dropbox reports a conflict if there is one.
    const now = await m.store(v.id).open(key);
    if (!now) return;
    const next = decode(now.bytes);
    if (!next || dirty) return;
    if (!sameBytes(now.bytes, seen.bytes)) {
      editor.set(next.text);
      toast("Updated with the changes made on another device.");
    }
    seen = now;
    doc = next;
  };
  return {
    el,
    update(e) {
      if (e.type === "changed" && e.keys.includes(key)) void refresh();
      if (e.type === "conflict" && e.vault === v.id && e.key === key) {
        // What the user is writing is now the copy.
        key = e.copyKey;
        path = e.copy;
        heading.textContent = title(path);
        history.replaceState(history.state, "", to.edit(v.id, key));
        toast(`This note was also changed on another device. You are now writing in "${title(e.copy)}".`);
      }
    },
    async leave() {
      vv?.removeEventListener("resize", place);
      vv?.removeEventListener("scroll", place);
      document.removeEventListener("visibilitychange", hidden);
      window.removeEventListener("pagehide", hidden);
      await save();
      editor?.destroy();
    },
  };
}

export function fileScreen(m: Model, v: Vault, key: string): Screen {
  const body = h("div", { class: "viewer" });
  const cleanup: (() => void)[] = [];
  const head = header({ title: "", back: to.vault(v.id, folderOf(key)), actions: [iconButton("share", "Share", () => void act())] });
  let item: Item | undefined;
  let drawn = false;
  const act = async () => {
    if (item) await share(m, v, item).catch((e) => toast(messageOf(e)));
  };
  const draw = async () => {
    item = (await m.items(v.id)).find((i) => i.key === key);
    if (drawn && item?.ready) return;
    if (!item) return clear(body, h("p", { class: "empty" }, "This file is no longer in the vault."));
    head.querySelector("h1")!.textContent = title(item.path);
    if (!item.ready) return clear(body, item.error ? banner("error", item.error) : spinner("Downloading this file"));
    drawn = true;
    const kind = mediaOf(item.path);
    if (kind === "other") {
      return clear(body, h("div", { class: "empty" }, icon("file", 40), h("p", {}, `The app cannot show this type of file (${size(item.size)}). Open it in another app.`), button("Share or save", () => void act(), "primary")));
    }
    const src = await m.fileUrl(v.id, item, mimeOf(item.path));
    if (!src) return clear(body, spinner("Downloading this file"));
    cleanup.push(src.release);
    if (kind === "pdf") {
      const { showPdf } = await import("./pdf");
      return void cleanup.push(showPdf(body, src.url));
    }
    if (kind === "image") return clear(body, h("img", { src: src.url, alt: title(item.path) }));
    const media = h(kind, { src: src.url, controls: true, preload: "metadata" });
    media.setAttribute("playsinline", "");
    media.addEventListener("error", () => clear(body, h("div", { class: "empty" }, h("p", {}, "This phone cannot play this file."), button("Share or save", () => void act(), "primary"))));
    clear(body, media);
  };
  void draw().catch((e) => clear(body, banner("error", messageOf(e))));
  return { el: h("main", { class: "file" }, head, body), update: soon(() => void draw()), leave: () => cleanup.forEach((f) => f()) };
}
