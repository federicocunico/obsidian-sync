// App settings and About: versions, update banner and preferences, unofficial notice, privacy, quit.
import { api, errText } from "../api";
import { banner, brandMark, button, clear, h } from "../dom";
import type { View } from "../main";
import { applyTheme, ctx, refreshStatus } from "../state";
import { S } from "../strings";
import type { Theme, UpdateCheckResult } from "../types";
import { checkResultText, manualUpdateCheck, saveAutoDownload } from "../update";
import { updateBanner } from "./updatebanner";

const THEMES: [Theme, string][] = [["system", "System"], ["light", "Light"], ["dark", "Dark"]];

export function appSettingsView(root: HTMLElement): View {
  let themeError: string | null = null;
  let checking = false;
  let checkResult: UpdateCheckResult | null = null;
  let prefsError: string | null = null;

  async function checkNow() {
    checking = true;
    checkResult = null;
    render();
    const r = await manualUpdateCheck(ctx.updateUi, api.checkUpdate);
    if (r.result === "available") ctx.status.update = r.status;
    else if (r.result === "up_to_date") ctx.status.update = null;
    checking = false;
    checkResult = r;
    render();
    root.querySelector<HTMLElement>("#update-check")?.focus();
  }

  async function setAuto(on: boolean) {
    prefsError = null;
    const r = await saveAutoDownload(ctx.config, on, api.setUpdatePrefs);
    ctx.config = r.config;
    prefsError = r.error ? S.update.prefsFailed(r.error) : null;
    // The banner's "Download" depends on the backend's copy of the preference.
    await refreshStatus().catch(() => undefined);
    render();
  }

  function updatesCard(): HTMLElement {
    const result = checkResult ? checkResultText(checkResult) : null;
    return h("section", { class: "card" },
      h("h2", {}, S.update.card),
      h("label", { class: "row nowrap" },
        h("input", {
          type: "checkbox", id: "update-auto", checked: ctx.config.updates?.auto_download ?? true,
          onchange: (e: Event) => void setAuto((e.target as HTMLInputElement).checked),
        }),
        h("span", {}, S.update.auto)),
      h("p", { class: "muted small" }, S.update.autoHint),
      prefsError ? h("p", { class: "field-error small", role: "alert" }, prefsError) : null,
      h("div", { class: "row" },
        h("button", { type: "button", id: "update-check", disabled: checking, onclick: () => void checkNow() },
          checking ? S.update.checking : S.update.check),
        h("p", { class: result?.tone === "error" ? "field-error small" : result ? "small" : "muted small", role: "status" },
          result ? result.text : S.update.daily)));
  }

  /** Applied at once, then saved; restored with an error line if saving fails. */
  async function chooseTheme(t: Theme) {
    const before = ctx.config.appearance.theme;
    if (t === before) return;
    themeError = null;
    ctx.config = { ...ctx.config, appearance: { theme: t } };
    applyTheme(t);
    render();
    (root.querySelector(`[data-theme-option="${t}"]`) as HTMLElement | null)?.focus();
    try {
      ctx.config = await api.setTheme(t);
    } catch (e) {
      ctx.config = { ...ctx.config, appearance: { theme: before } };
      applyTheme(before);
      themeError = `Could not save the theme: ${errText(e)}`;
      render();
    }
  }

  function appearanceCard(): HTMLElement {
    const current = ctx.config.appearance?.theme ?? "system";
    const idx = THEMES.findIndex(([t]) => t === current);
    const radios = THEMES.map(([t, label], i) => h("button", {
      type: "button", role: "radio", "aria-checked": String(t === current), tabindex: i === idx ? "0" : "-1",
      "data-theme-option": t, onclick: () => void chooseTheme(t),
      onkeydown: (e: KeyboardEvent) => {
        const step = e.key === "ArrowRight" || e.key === "ArrowDown" ? 1 : e.key === "ArrowLeft" || e.key === "ArrowUp" ? -1 : 0;
        if (!step) return;
        e.preventDefault();
        void chooseTheme(THEMES[(i + step + THEMES.length) % THEMES.length][0]);
      },
    }, label));
    return h("section", { class: "card" },
      h("h2", { id: "appearance-title" }, "Appearance"),
      h("div", { class: "seg seg-inline", role: "radiogroup", "aria-labelledby": "appearance-title" }, radios),
      h("p", { class: "muted small" }, "System follows your computer’s light or dark setting."),
      themeError ? h("p", { class: "field-error small", role: "alert" }, themeError) : null);
  }

  function render() {
    const st = ctx.status;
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
      updateBanner(render),
      st.engine_error ? banner("error", st.engine_error) : null,
      updatesCard(),
      appearanceCard(),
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
