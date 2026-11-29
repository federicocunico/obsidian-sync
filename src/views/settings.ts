// Settings window (tray-ui spec): vault, accounts and binding, interval, exclusions, versions.
import { api, errText } from "../api";
import { banner, button, clear, h } from "../dom";
import { parseExcludes, parseInterval } from "../format";
import type { Config, StatusDto } from "../types";
import { accountsView } from "./accounts";

export function settingsView(root: HTMLElement, st: StatusDto): () => void {
  let cfg: Config | null = null;
  let message: { tone: "ok" | "error" | "warn"; text: string } | null = null;
  const accountsHost = h("div", {});
  const dispose = accountsView(accountsHost, {
    wizard: false,
    onBound: (resync) => {
      if (resync) location.hash = "#/recovery";
    },
  });

  async function save(input: Parameters<typeof api.saveSettings>[0], baselineWarning: boolean) {
    if (baselineWarning && !confirm("This change pauses automatic sync until you review a preview and run a resync. Continue?")) return;
    try {
      const r = await api.saveSettings(input);
      cfg = await api.getConfig();
      if (r.resync_required) {
        location.hash = "#/recovery";
        return;
      }
      message = { tone: "ok", text: "Saved." };
    } catch (e) {
      message = { tone: "error", text: errText(e) };
    }
    render();
  }

  function render() {
    if (!cfg) return;
    const vault = h("input", { type: "text", value: cfg.vault?.path ?? "" });
    const interval = h("input", { type: "number", min: "1", max: "120", value: String(cfg.sync.interval_min) });
    const excludes = h("textarea", { rows: 4, placeholder: "One pattern per line, e.g. *.pdf" }, cfg.sync.extra_excludes.join("\n"));
    clear(root,
      h("h2", {}, "Settings"),
      message ? banner(message.tone, message.text) : null,
      h("section", { class: "card" },
        h("h3", {}, "Vault folder"),
        h("div", { class: "row" }, vault,
          button("Choose…", async () => { const p = await api.pickFolder(); if (p) vault.value = p; }),
          button("Save", () => void save({ vault_path: vault.value }, true), "primary"))),
      h("section", { class: "card" },
        h("h3", {}, "Sync interval"),
        h("div", { class: "row" }, interval, " minutes ",
          button("Save", () => {
            const r = parseInterval(interval.value);
            if (!r.ok) {
              message = { tone: "error", text: r.error };
              render();
              return;
            }
            void save({ interval_min: r.value }, false);
          }, "primary"))),
      h("section", { class: "card" },
        h("h3", {}, "Extra exclusions"),
        h("p", { class: "muted" }, "Always excluded: .obsidian/workspace.json, .obsidian/workspace-mobile.json, .trash/, .DS_Store, Thumbs.db."),
        excludes,
        h("div", { class: "row" }, button("Save", () => void save({ extra_excludes: parseExcludes(excludes.value) }, true), "primary"))),
      h("section", { class: "card" }, h("h3", {}, "Accounts"), accountsHost),
      h("p", { class: "muted" }, `App ${st.app_version} · rclone ${st.engine_version ?? "not available"}`),
      h("div", { class: "row" }, button("Quit launcher", () => void api.quitApp(), "danger")),
    );
  }

  void api.getConfig().then((c) => {
    cfg = c;
    render();
  });
  return dispose;
}
