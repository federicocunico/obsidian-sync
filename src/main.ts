// Single hidden `main` window with hash routes. Sidebar screens (vaults, accounts, logs,
// settings) follow the approved "Vault library" mockup; flows (welcome, browser, vault, status)
// are full-width.
import "./styles.css";
import { api, events } from "./api";
import { brandMark, clear, h } from "./dom";
import { parseRoute, type Route } from "./format";
import { ctx, refreshAll, refreshStatus } from "./state";
import { S } from "./strings";
import type { OpenResult } from "./types";
import { accountsView } from "./views/accounts";
import { appSettingsView } from "./views/appsettings";
import { browserView } from "./views/browser";
import { libraryView } from "./views/library";
import { logsView } from "./views/logs";
import { statusView } from "./views/status";
import { vaultView } from "./views/vault";
import { refreshUpdateBanners } from "./views/updatebanner";
import { welcomeView } from "./views/welcome";
import { installDropHandler } from "./drop";

/** A mounted view: `update` re-renders on backend events, `dispose` cleans up. */
export interface View {
  update?: () => void;
  dispose?: () => void;
}

const app = document.getElementById("app")!;
let view: View | null = null;
let current: Route | null = null;
let guidance: OpenResult | null = null;

const SIDEBAR: Route[] = ["library", "accounts", "logs", "settings"];

function sidebar(route: Route): HTMLElement {
  const link = (r: Route, label: string) =>
    h("a", { href: `#/${r}`, class: route === r ? "active" : "", "aria-current": route === r ? "page" : undefined }, label);
  return h("nav", { class: "sidebar", "aria-label": "Main" },
    h("div", { class: "brand" }, brandMark(32), h("span", {}, S.app)),
    link("library", S.nav.vaults),
    link("accounts", S.nav.accounts),
    link("logs", S.nav.logs),
    link("settings", S.nav.settings),
    h("div", { class: "spacer" }),
    h("p", { class: "fineprint" }, `v${ctx.status.app_version} · ${S.unofficial}`));
}

async function render(): Promise<void> {
  const { route, params } = parseRoute(location.hash);
  view?.dispose?.();
  view = null;
  current = route;
  await refreshAll().catch(() => undefined);
  // No account yet: every screen except logs leads to the welcome flow.
  const root = h("main", { class: `view ${route}` });
  switch (route) {
    case "library":
      view = libraryView(root);
      break;
    case "welcome":
    case "connect":
      view = welcomeView(root, params, route === "welcome");
      break;
    case "browser":
      view = browserView(root, params);
      break;
    case "vault":
      view = vaultView(root, params);
      break;
    case "accounts":
      view = accountsView(root, params);
      break;
    case "logs":
      view = logsView(root, params.get("file"));
      break;
    case "settings":
      view = appSettingsView(root);
      break;
    case "status":
      view = statusView(root, params, () => guidance);
      break;
    default:
      view = libraryView(root);
  }
  if (SIDEBAR.includes(route)) clear(app, h("div", { class: "shell" }, sidebar(route), root));
  else clear(app, root);
}

function update(): void {
  view?.update?.();
}

window.addEventListener("hashchange", () => void render());

void (async () => {
  // Demo mode (project-docs spec): dev server only; Vite drops this branch from release builds.
  if (import.meta.env.DEV && new URLSearchParams(location.search).has("demo")) await (await import("./demo")).installDemo();
  await refreshStatus();
  const pending = await api.routeReady();
  if (pending && pending !== location.hash) location.hash = pending;
  else await render();
  await events.status(async (s) => {
    ctx.status.coord = s;
    update();
  });
  await events.boot(async (b) => {
    const before = ctx.status.boot.stage;
    ctx.status.boot = b;
    if (b.stage === "onboarding" && before !== "onboarding" && current !== "welcome") location.hash = "#/welcome";
    update();
  });
  await events.progress((p) => {
    if (p.vault) ctx.progress.set(p.vault, p);
    if (ctx.status.coord) ctx.status.coord.progress = p;
    update();
  });
  await events.runFinished(async (vault) => {
    if (vault) ctx.progress.delete(vault);
    await refreshAll().catch(() => undefined);
    update();
  });
  await events.navigate((r) => {
    if (location.hash !== r) location.hash = r;
    else void render();
  });
  await events.guidance((r) => {
    guidance = r;
    if (current === "status") update();
    else location.hash = "#/status";
  });
  // Updates: progress patches the stored status and redraws only the banner; the rest refresh.
  const refreshUpdate = async () => {
    await refreshStatus().catch(() => undefined);
    update();
  };
  await events.updateAvailable(refreshUpdate);
  await events.updateProgress((p) => {
    const u = ctx.status.update;
    if (!u || u.info.version !== p.version) return;
    const started = u.phase.phase !== "downloading";
    u.phase = { phase: "downloading", done: p.done, total: p.total };
    if (started) update();
    else refreshUpdateBanners(update);
  });
  await events.updateReady(async () => {
    ctx.updateUi.error = null;
    await refreshUpdate();
  });
  await events.updateFailed(refreshUpdate);
  await events.updateInstalling(refreshUpdate);
  await events.profilesChanged(async () => {
    await refreshAll().catch(() => undefined);
    update();
  });
  await installDropHandler();
})();
