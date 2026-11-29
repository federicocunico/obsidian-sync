// Single hidden `main` window with hash routes (design D13).
import "./styles.css";
import { api, events } from "./api";
import { clear, h } from "./dom";
import { parseRoute, type Route } from "./format";
import { S } from "./strings";
import type { OpenResult, StatusDto } from "./types";
import { logsView } from "./views/logs";
import { recoveryView } from "./views/recovery";
import { settingsView } from "./views/settings";
import { statusView } from "./views/status";
import { wizardView } from "./views/wizard";

const app = document.getElementById("app")!;
const content = h("main", {});
let status: StatusDto | null = null;
let guidance: OpenResult | null = null;
let dispose: (() => void) | null = null;
let current: Route | null = null;

function nav(): HTMLElement {
  const link = (r: Route, label: string) => h("a", { href: `#/${r}`, class: current === r ? "active" : "" }, label);
  return h("nav", {}, h("span", { class: "brand" }, S.app), link("status", S.nav.status), link("settings", S.nav.settings), link("logs", S.nav.logs));
}

async function refreshStatus() {
  status = await api.getStatus();
}

async function render(force = false) {
  const route = parseRoute(location.hash);
  if (!status) await refreshStatus();
  const st = status!;
  // Only views that are purely status-driven re-render on every event.
  const live = route === "status";
  if (!force && route === current && !live) return;
  dispose?.();
  dispose = null;
  current = route;
  const view = h("div", { class: `view ${route}` });
  switch (route) {
    case "status":
      statusView(view, st, guidance);
      break;
    case "wizard":
      dispose = wizardView(view, st);
      break;
    case "settings":
    case "accounts":
      dispose = settingsView(view, st);
      break;
    case "logs": {
      const q = new URLSearchParams(location.hash.split("?")[1] ?? "");
      logsView(view, q.get("file"));
      break;
    }
    case "recovery":
      recoveryView(view, st, async () => {
        await refreshStatus();
        return status!;
      });
      break;
  }
  clear(content, view);
  const old = app.querySelector("nav");
  const n = nav();
  if (old) old.replaceWith(n);
  else app.prepend(n);
}

window.addEventListener("hashchange", () => void render(true));

void (async () => {
  clear(app, content);
  await refreshStatus();
  const pending = await api.routeReady();
  await refreshStatus();
  if (pending && pending !== location.hash) location.hash = pending;
  await render(true);
  await events.status(async () => {
    await refreshStatus();
    if (current === "status") void render();
  });
  await events.boot(async (b) => {
    const before = status?.boot.stage;
    await refreshStatus();
    if (current === "status") void render();
    // The wizard opens at the step chosen by the boot decision, which may arrive after load.
    else if (current === "wizard" && b.stage === "onboarding" && before !== "onboarding") void render(true);
  });
  await events.progress((p) => {
    if (status?.coord) status.coord.progress = p;
    if (current === "status") void render();
  });
  await events.navigate((r) => {
    if (location.hash !== r) location.hash = r;
    else void render(true);
  });
  await events.guidance(async () => {
    guidance = await api.openObsidian().catch(() => null);
    void render(true);
  });
  await events.updateAvailable(async () => {
    await refreshStatus();
    if (current === "status") void render();
  });
})();
