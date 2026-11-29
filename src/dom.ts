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
