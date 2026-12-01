// Vault library (approved mockup "2 · Vault library"; tray-ui spec: vault library view).
import { api, errText } from "../api";
import { banner, button, clear, h } from "../dom";
import { attentionText, progressFraction, progressText, providerLine, summaryLine, vaultBadge } from "../format";
import type { View } from "../main";
import { accountById, ctx, go, orderedVaults } from "../state";
import { S } from "../strings";
import type { Vault } from "../types";
import { obsidianGuidance } from "./status";

export function libraryView(root: HTMLElement): View {
  let error: string | null = null;
  let guidance: HTMLElement | null = null;

  const act = (f: () => Promise<unknown>) => {
    error = null;
    f().catch((e) => {
      error = errText(e);
      render();
    });
  };

  function card(v: Vault): HTMLElement {
    const c = ctx.status.coord;
    const vs = c?.vaults.find((x) => x.id === v.id);
    const badge = vaultBadge(c, vs);
    const acc = accountById(v.account_id);
    const running = c?.running_vault === v.id;
    const attention = badge.tone === "error" || (vs && !vs.initialized);
    const p = ctx.progress.get(v.id) ?? (running ? c?.progress ?? null : null);
    const frac = p ? progressFraction(p) : null;
    const detail = attention && vs ? attentionText(vs) : null;
    const last = v.id === ctx.config.last_used_vault;
    return h("article", { class: `vault-card ${attention ? "attention" : ""}`, "data-drop-vault": v.id },
      h("div", { class: "card-head" },
        h("div", {},
          h("h2", {}, v.name),
          h("p", { class: "muted small" }, providerLine(acc))),
        h("span", { class: `pill ${badge.tone}` }, badge.label)),
      running && p
        ? h("div", { class: "card-progress" },
          h("div", { class: "bar" }, h("div", { style: `width:${Math.round((frac ?? 0.05) * 100)}%` })),
          h("p", { class: "muted small ellipsis" }, progressText(p)))
        : detail
          ? h("p", { class: "attention-text small" }, detail)
          : h("p", { class: "muted small ellipsis" }, `${v.local_path}${last ? " · last used" : ""}`),
      h("div", { class: "row" },
        attention
          ? button("Review", () => go(`#/vault?vault=${v.id}`), "warn-solid")
          : button("Open in Obsidian", () => act(async () => {
            const r = await api.openVault(v.id);
            guidance = r ? obsidianGuidance(r) : null;
            render();
          }), "primary"),
        attention
          ? button("Open in Obsidian", () => act(() => api.openVault(v.id)))
          : button("Sync now", () => act(() => api.syncNow(v.id)), "", running || !vs?.initialized || !!vs?.paused),
        menu(v)));
  }

  function menu(v: Vault): HTMLElement {
    const items: [string, () => void][] = [
      ["Settings", () => go(`#/vault?vault=${v.id}`)],
      ["Show in folder", () => act(() => api.showVaultFolder(v.id))],
      ["Browse in the cloud", () => go(`#/browser?account=${v.account_id}&path=${encodeURIComponent(v.remote_path.split("/").slice(0, -1).join("/"))}`)],
    ];
    const list = h("div", { class: "menu-list", role: "menu" },
      items.map(([label, f]) => h("button", { type: "button", role: "menuitem", onclick: f }, label)));
    return h("details", { class: "menu" },
      h("summary", { "aria-label": `More actions for ${v.name}` }, "⋯"),
      list);
  }

  function render() {
    const vaults = orderedVaults();
    const noAccount = ctx.accounts.length === 0;
    const up = ctx.status.update_available;
    clear(root,
      up ? banner("info", S.update.available(up.version), " ",
        button(up.download_url ? S.update.download : S.update.page, () => void api.openUpdate(), "small"),
        h("div", { class: "small" }, S.update.howto)) : null,
      ctx.status.engine_error ? banner("error", ctx.status.engine_error) : null,
      h("div", { class: "page-head" },
        h("div", { class: "grow" },
          h("h1", {}, "Your vaults"),
          h("p", { class: "muted" }, summaryLine(ctx.status.coord, vaults, ctx.accounts.length))),
        vaults.length ? button("Sync all", () => act(() => api.syncAll())) : null,
        button("+ Add vault", () => go(noAccount ? "#/connect" : "#/browser"), "primary")),
      guidance,
      error ? banner("error", error) : null,
      h("div", { class: "card-grid" },
        vaults.map(card),
        h("a", { class: "add-card", href: noAccount ? "#/connect" : "#/browser" },
          h("span", { class: "plus", "aria-hidden": "true" }, "+"),
          h("strong", {}, "Add a vault"),
          h("span", { class: "muted small" }, noAccount ? "Connect an account first" : "Open one from your cloud or create a new one"))),
      vaults.length ? h("p", { class: "muted small" }, "Drag files onto a vault to copy them into it; they upload with the next sync.") : null);
  }

  render();
  return { update: render };
}
