// Minimal DOM builder.
type Child = Node | string | null | undefined | false;
type Props = Record<string, unknown> & { class?: string };

export function h<K extends keyof HTMLElementTagNameMap>(tag: K, props: Props = {}, ...children: (Child | Child[])[]): HTMLElementTagNameMap[K] {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(props)) {
    if (v == null || v === false) continue;
    if (k === "class") el.className = String(v);
    else if (k.startsWith("on") && typeof v === "function") el.addEventListener(k.slice(2).toLowerCase(), v as EventListener);
    else if (k in el && typeof v !== "string") (el as unknown as Record<string, unknown>)[k] = v;
    else el.setAttribute(k, String(v));
  }
  for (const c of children.flat()) {
    if (c == null || c === false) continue;
    el.append(c instanceof Node ? c : document.createTextNode(c));
  }
  return el;
}

export function clear(el: Element, ...nodes: (Node | null | undefined | false)[]): void {
  el.replaceChildren(...nodes.filter((n): n is Node => !!n));
}

export function button(label: string, onClick: () => void, cls = "", disabled = false): HTMLButtonElement {
  return h("button", { class: cls, onclick: onClick, disabled, type: "button" }, label);
}

export function banner(tone: "ok" | "warn" | "error" | "info", ...children: (Node | string)[]): HTMLElement {
  return h("div", { class: `banner ${tone}`, role: tone === "error" ? "alert" : "status" }, ...children);
}

export async function copyText(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    return false;
  }
}

const ICONS: Record<string, string> = {
  layers: '<path d="M3 7.5 12 3l9 4.5-9 4.5z"/><path d="M3 12l9 4.5 9-4.5"/><path d="M3 16.5 12 21l9-4.5"/>',
  vault: '<path d="M3 7.5 12 3l9 4.5-9 4.5z"/><path d="M3 12l9 4.5 9-4.5"/>',
  folder: '<path d="M3 6.5a1.5 1.5 0 0 1 1.5-1.5h4l2 2.5h9A1.5 1.5 0 0 1 21 9v8.5a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 17.5z"/>',
  file: '<path d="M7 3h7l5 5v13H7z"/><path d="M14 3v5h5"/>',
  dropbox: '<path d="M7 3 2 6.5 7 10l5-3.5zM17 3l-5 3.5L17 10l5-3.5zM2 13.5 7 17l5-3.5L7 10zM17 10l-5 3.5 5 3.5 5-3.5zM7 18.5l5 3.5 5-3.5-5-3.5z"/>',
  cloud: '<path d="M7 18h11a4 4 0 0 0 .6-7.95A6 6 0 0 0 7.1 8.5 4.75 4.75 0 0 0 7 18z"/>',
};

/** Inline stroke icon (decorative). */
export function icon(name: keyof typeof ICONS | string, size = 20, cls = ""): HTMLElement {
  const span = h("span", { class: `icon ${cls}`, "aria-hidden": "true" });
  span.innerHTML = `<svg width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">${ICONS[name] ?? ""}</svg>`;
  return span;
}

/** Brand mark: layers on a teal tile. */
export function brandMark(size = 32): HTMLElement {
  const tile = h("span", { class: "brand-mark", style: `width:${size}px;height:${size}px;border-radius:${Math.round(size / 4)}px` });
  tile.append(icon("layers", Math.round(size * 0.56)));
  return tile;
}
