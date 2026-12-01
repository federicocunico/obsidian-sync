// Drag and drop of files onto an opened vault (vault-browser spec: drop files into a vault).
// Any element with `data-drop-vault="<vault id>"` is a drop target; the native drop event gives
// file paths, and Rust copies them into the vault's local folder with progress.
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { api, errText, events } from "./api";
import { h } from "./dom";
import { bytes } from "./format";
import { vaultName } from "./state";

let toast: HTMLElement | null = null;
let hideTimer: number | undefined;

function showToast(text: string, fraction: number | null, tone: "info" | "ok" | "error" = "info"): void {
  if (!toast) {
    toast = h("div", { class: "toast", role: "status", "aria-live": "polite" });
    document.body.append(toast);
  }
  window.clearTimeout(hideTimer);
  toast.className = `toast ${tone}`;
  toast.replaceChildren(
    h("div", {}, text),
    fraction == null ? "" : h("div", { class: "bar" }, h("div", { style: `width:${Math.round(fraction * 100)}%` })),
  );
  if (tone !== "info") hideTimer = window.setTimeout(() => {
    toast?.remove();
    toast = null;
  }, 6000);
}

function targetAt(x: number, y: number): HTMLElement | null {
  const ratio = window.devicePixelRatio || 1;
  const el = document.elementFromPoint(x / ratio, y / ratio);
  return (el?.closest("[data-drop-vault]") as HTMLElement | null) ?? null;
}

let hovered: HTMLElement | null = null;
function setHover(el: HTMLElement | null, count: number): void {
  if (hovered === el) return;
  hovered?.classList.remove("drop-over");
  hovered?.querySelector(".drop-hint")?.remove();
  hovered = el;
  if (el) {
    el.classList.add("drop-over");
    const name = vaultName(el.dataset.dropVault!);
    el.append(h("div", { class: "drop-hint" }, `Drop to copy ${count} ${count === 1 ? "file" : "files"} into “${name}” — they upload with the next sync`));
  }
}

export async function installDropHandler(): Promise<void> {
  let count = 0;
  await events.dropProgress((p) => {
    const name = p.file.split(/[\\/]/).pop();
    showToast(`Copying ${name} into “${vaultName(p.vault_id)}” · ${bytes(p.copied)} of ${bytes(p.total)}`, p.total ? p.copied / p.total : null);
  });
  await getCurrentWebview().onDragDropEvent(async (e) => {
    const p = e.payload;
    if (p.type === "enter") count = p.paths.length;
    if (p.type === "over" || p.type === "enter") setHover(targetAt(p.position.x, p.position.y), count);
    if (p.type === "leave") setHover(null, 0);
    if (p.type !== "drop") return;
    const target = targetAt(p.position.x, p.position.y);
    setHover(null, 0);
    if (!target || !p.paths.length) {
      if (p.paths.length) showToast("Drop files onto an opened vault to add them.", null, "error");
      return;
    }
    const vault = target.dataset.dropVault!;
    try {
      const out = await api.dropFiles(vault, p.paths, target.dataset.dropSub ?? null);
      const renamed = out.filter((o, i) => o.split(/[\\/]/).pop() !== p.paths[i].split(/[\\/]/).pop()).length;
      showToast(
        `${out.length} ${out.length === 1 ? "file" : "files"} copied into “${vaultName(vault)}”${renamed ? ` (${renamed} renamed to keep both)` : ""}. Uploading with the next sync.`,
        null, "ok");
    } catch (err) {
      showToast(errText(err), null, "error");
    }
  });
}
