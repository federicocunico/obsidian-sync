// App settings and About: versions, update banner, unofficial notice, privacy, quit.
import { api } from "../api";
import { banner, brandMark, button, clear, h } from "../dom";
import type { View } from "../main";
import { ctx } from "../state";
import { S } from "../strings";

export function appSettingsView(root: HTMLElement): View {
  function render() {
    const st = ctx.status;
    const up = st.update_available;
    clear(root,
      h("div", { class: "page-head" }, h("div", { class: "grow" }, h("h1", {}, "Settings"))),
      h("section", { class: "card about" },
        h("div", { class: "row nowrap" }, brandMark(48),
          h("div", {}, h("h2", {}, S.app), h("p", { class: "muted small" }, `Version ${st.app_version} · sync engine rclone ${st.engine_version ?? "?"}`))),
        h("p", { class: "pill neutral" }, S.unofficial),
        h("p", { class: "small" }, "Obsidian Manager is an independent open-source companion app. Obsidian is a trademark of Dynalist Inc.; this project is not affiliated with, endorsed or sponsored by it."),
        h("p", { class: "small" }, S.privacy),
        h("div", { class: "row" },
          button("Privacy", () => void api.openExternal("privacy"), "link"),
          button("Install guide", () => void api.openExternal("readme_install"), "link"))),
      up ? banner("info", S.update.available(up.version), " ",
        button(up.download_url ? S.update.download : S.update.page, () => void api.openUpdate(), "small"),
        h("div", { class: "small" }, S.update.howto)) : h("p", { class: "muted small" }, "You have the latest version (checked daily)."),
      st.engine_error ? banner("error", st.engine_error) : null,
      h("section", { class: "card" },
        h("h2", {}, "Per-vault settings"),
        h("p", { class: "small" }, "The sync intervals (Obsidian open and closed), excluded files and the local folder are set for each vault: open a vault card’s ⋯ menu → Settings.")),
      h("div", { class: "row" },
        button("Hide window", () => void api.hideWindow()),
        button("Quit Obsidian Manager", () => {
          if (confirm("Quit Obsidian Manager? Vaults stop syncing until you start it again.")) void api.quitApp();
        }, "danger-link")));
  }
  render();
  return { update: render };
}
