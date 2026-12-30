// Small UI kit of the phone app: icons, toasts, sheets, text helpers.
import { h } from "../../../src/dom";

export { h, clear, button } from "../../../src/dom";

const ICONS = {
  back: '<path d="M15 5l-7 7 7 7"/>',
  more: '<circle cx="5" cy="12" r="1.4" fill="currentColor"/><circle cx="12" cy="12" r="1.4" fill="currentColor"/><circle cx="19" cy="12" r="1.4" fill="currentColor"/>',
  layers: '<path d="M3 7.5 12 3l9 4.5-9 4.5z"/><path d="M3 12l9 4.5 9-4.5"/><path d="M3 16.5 12 21l9-4.5"/>',
  folder: '<path d="M3 6.5A1.5 1.5 0 0 1 4.5 5h4l2 2.5h9A1.5 1.5 0 0 1 21 9v8.5a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 17.5z"/>',
  note: '<path d="M7 3h7l5 5v13H7a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2z"/><path d="M14 3v5h5M9 13h6M9 17h4"/>',
  image: '<rect x="3" y="5" width="18" height="14" rx="2"/><circle cx="8.5" cy="10" r="1.5"/><path d="M21 16l-5-5-8 8"/>',
  play: '<path d="M7 4.5v15l12-7.5z"/>',
  file: '<path d="M7 3h7l5 5v13H7a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2z"/><path d="M14 3v5h5"/>',
  search: '<circle cx="11" cy="11" r="6.5"/><path d="M16 16l5 5"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
  edit: '<path d="M4 20l1-4L16.5 4.5a2.1 2.1 0 0 1 3 3L8 19z"/><path d="M14.5 6.5l3 3"/>',
  sync: '<path d="M20 11a8 8 0 0 0-14.3-4L3.5 9.5M3.5 4.5v5h5"/><path d="M4 13a8 8 0 0 0 14.3 4l2.2-2.5M20.5 19.5v-5h-5"/>',
  offline: '<path d="M4 4l16 16"/><path d="M7 18h10M19.8 16.6A4 4 0 0 0 18.6 10 6 6 0 0 0 9.6 6.6M7.2 8.4a4.8 4.8 0 0 0-.2 9.6"/>',
  settings: '<path d="M4 7h10M18 7h2M4 17h2M10 17h10"/><circle cx="16" cy="7" r="2"/><circle cx="8" cy="17" r="2"/>',
  alert: '<path d="M12 4l9 16H3z"/><path d="M12 10v4M12 17v.5"/>',
  up: '<path d="M12 19V6M6 11l6-6 6 6"/>',
  share: '<path d="M12 15V4M8 7.5L12 3.5l4 4"/><path d="M7 11H5v9h14v-9h-2"/>',
  check: '<path d="M5 12.5l4.5 4.5L19 7.5"/>',
  undo: '<path d="M8 5L4 9l4 4"/><path d="M4 9h10a5.5 5.5 0 0 1 0 11h-3"/>',
  redo: '<path d="M16 5l4 4-4 4"/><path d="M20 9H10a5.5 5.5 0 0 0 0 11h3"/>',
  heading: '<path d="M6 5v14M18 5v14M6 12h12"/>',
  bold: '<path d="M7 5h6a3.5 3.5 0 0 1 0 7H7zM7 12h7a3.5 3.5 0 0 1 0 7H7z"/>',
  italic: '<path d="M10 5h8M6 19h8M14.5 5l-5 14"/>',
  list: '<path d="M9 6h11M9 12h11M9 18h11"/><circle cx="4.5" cy="6" r="1" fill="currentColor"/><circle cx="4.5" cy="12" r="1" fill="currentColor"/><circle cx="4.5" cy="18" r="1" fill="currentColor"/>',
  task: '<rect x="4" y="4" width="16" height="16" rx="3"/><path d="M8 12.5l3 3 5-6"/>',
  link: '<path d="M10 14a4 4 0 0 0 5.7 0l3-3A4 4 0 0 0 13 5.300l-1 1"/><path d="M14 10a4 4 0 0 0-5.700 0l-3 3A4 4 0 0 0 11 18.700l1-1"/>',
  indent: '<path d="M4 5h16M11 12h9M11 19h9M4 9.500l3.500 2.500L4 14.500"/>',
  outdent: '<path d="M4 5h16M11 12h9M11 19h9M7.500 9.500L4 12l3.500 2.500"/>',
  keyboard: '<rect x="3" y="5" width="18" height="10" rx="2"/><path d="M8 12h8M9 18.500l3 2.500 3-2.500"/>',
} as const;
export type IconName = keyof typeof ICONS;

export function icon(name: IconName, size = 22): HTMLElement {
  const s = h("span", { class: "icon", "aria-hidden": "true" });
  s.innerHTML = `<svg width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">${ICONS[name]}</svg>`;
  return s;
}

export const iconButton = (name: IconName, label: string, onclick: () => void, cls = ""): HTMLButtonElement =>
  h("button", { type: "button", class: `icon-button ${cls}`, "aria-label": label, title: label, onclick }, icon(name));

export const brand = (size = 56): HTMLElement =>
  h("span", { class: "brand", style: `width:${size}px;height:${size}px;border-radius:${Math.round(size * 0.24)}px` }, icon("layers", Math.round(size * 0.58)));

export const spinner = (label: string): HTMLElement => h("div", { class: "loading", role: "status" }, h("span", { class: "spinner" }), label);

/** A page's header: back button, title, actions. */
export function header(o: { title: string; back?: string; actions?: (HTMLElement | null | false)[] }): HTMLElement {
  return h("header", { class: "top" },
    o.back !== undefined && h("a", { class: "icon-button", href: o.back, "aria-label": "Back", "data-back": "1" }, icon("back")),
    h("h1", { class: "top-title" }, o.title),
    h("div", { class: "top-actions" }, ...(o.actions ?? [])));
}

export function banner(tone: "info" | "warn" | "error", text: string, ...actions: (HTMLElement | null | false)[]): HTMLElement {
  return h("div", { class: `banner ${tone}`, role: tone === "error" ? "alert" : "status" }, h("p", {}, text), ...actions);
}

let toastTimer = 0;
export function toast(text: string): void {
  let el = document.getElementById("toast");
  if (!el) document.body.append((el = h("div", { id: "toast", role: "status", "aria-live": "polite" })));
  el.textContent = text;
  el.classList.add("on");
  clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => el.classList.remove("on"), 3000 + text.length * 40);
}

/** A panel from the bottom of the screen. Resolves with the chosen value, or `null`. */
export function sheet<T>(title: string, build: (close: (v: T | null) => void) => (Node | null | false)[]): Promise<T | null> {
  return new Promise((resolve) => {
    const d = h("dialog", { class: "sheet", "aria-label": title });
    let done = false;
    const close = (v: T | null) => {
      if (done) return;
      done = true;
      d.close();
      d.remove();
      resolve(v);
    };
    d.addEventListener("cancel", (e) => (e.preventDefault(), close(null)));
    d.addEventListener("click", (e) => e.target === d && close(null));
    window.addEventListener("hashchange", () => close(null), { once: true });
    d.append(h("div", { class: "sheet-body" }, h("h2", {}, title), ...build(close).filter((n): n is Node => !!n)));
    document.body.append(d);
    d.showModal();
  });
}

export function confirmSheet(title: string, text: (string | Node)[], action: string, danger = false): Promise<boolean> {
  return sheet<boolean>(title, (close) => [
    ...text.map((t) => (typeof t === "string" ? h("p", {}, t) : t)),
    h("div", { class: "sheet-actions" },
      h("button", { type: "button", class: danger ? "danger" : "primary", onclick: () => close(true) }, action),
      h("button", { type: "button", onclick: () => close(null) }, "Cancel")),
  ]).then((v) => v === true);
}

/** A menu of actions; each runs after the sheet closed. */
export async function menu(title: string, actions: ({ label: string; icon: IconName; danger?: boolean; run: () => void } | null | false)[]): Promise<void> {
  const run = await sheet<() => void>(title, (close) => [
    h("div", { class: "menu" }, ...actions.filter((a) => !!a).map((a) =>
      h("button", { type: "button", class: a.danger ? "menu-item danger-text" : "menu-item", onclick: () => close(a.run) }, icon(a.icon), a.label))),
  ]);
  run?.();
}

export function size(bytes: number): string {
  if (bytes < 1000) return `${bytes} bytes`;
  const units = ["kB", "MB", "GB", "TB"];
  let n = bytes / 1000;
  let i = 0;
  for (; n >= 999.5 && i < units.length - 1; i++) n /= 1000;
  return `${n < 9.95 ? n.toFixed(1) : Math.round(n)} ${units[i]}`;
}

export const count = (n: number, one: string, many = `${one}s`): string => `${n.toLocaleString("en")} ${n === 1 ? one : many}`;

export function ago(ms: number, now = Date.now()): string {
  const s = Math.max(0, Math.round((now - ms) / 1000));
  if (s < 60) return "just now";
  if (s < 3600) return `${Math.floor(s / 60)} min ago`;
  const d = new Date(ms);
  const time = d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  if (d.toDateString() === new Date(now).toDateString()) return `today at ${time}`;
  return d.toLocaleDateString([], { day: "numeric", month: "short", ...(d.getFullYear() === new Date(now).getFullYear() ? {} : { year: "numeric" }) });
}

export const messageOf = (e: unknown): string => (e instanceof Error ? e.message : "Something went wrong");

export const isIos = (): boolean => /iPhone|iPad|iPod/.test(navigator.userAgent) || (navigator.platform === "MacIntel" && navigator.maxTouchPoints > 1);
export const isInstalled = (): boolean => matchMedia("(display-mode: standalone)").matches || (navigator as { standalone?: boolean }).standalone === true;
