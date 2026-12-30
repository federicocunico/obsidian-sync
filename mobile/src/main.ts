// Starts the phone app: database, login return, screens, sync triggers, offline support.
import "../../src/tokens.css";
import "./styles.css";
import { Model } from "./app/model";
import { Db } from "./store/db";
import { App } from "./ui/app";
import { banner, clear, h, messageOf } from "./ui/kit";

/** Keep the screen on during long downloads, where the browser allows it. */
function keepAwake(m: Model): void {
  let lock: WakeLockSentinel | null = null;
  let asking = false;
  m.on(async (e) => {
    if (e.type !== "state") return;
    const downloading = m.state.phase === "downloading" && Object.values(m.progress).some((p) => p.totalBytes - p.bytes > 5_000_000);
    if (downloading && !lock && !asking && document.visibilityState === "visible") {
      asking = true;
      lock = await navigator.wakeLock?.request("screen").catch(() => null) ?? null;
      lock?.addEventListener("release", () => (lock = null));
      asking = false;
    } else if (!downloading && lock) void lock.release();
  });
}

function syncWhileVisible(m: Model): void {
  const visible = () => {
    if (!m.login) return;
    if (document.visibilityState === "visible") m.runner.start();
    else m.runner.stop();
  };
  document.addEventListener("visibilitychange", visible);
  window.addEventListener("pageshow", (e) => e.persisted && visible());
  window.addEventListener("online", () => m.login && void m.runner.syncNow());
  let busy = false;
  // Dates of the last sync are read again when a sync ends.
  m.on((e) => {
    if (e.type !== "state") return;
    const now = m.state.phase !== "idle";
    if (busy && !now) void m.refreshVaults();
    busy = now;
  });
  visible();
}

async function offline(app: App): Promise<void> {
  if (!import.meta.env.PROD || !("serviceWorker" in navigator)) return;
  const hadController = !!navigator.serviceWorker.controller;
  let reloading = false;
  navigator.serviceWorker.addEventListener("controllerchange", () => {
    // The first installation takes control of a page that is already right.
    if (!hadController && !reloading) return;
    location.reload();
  });
  const reg = await navigator.serviceWorker.register("/sw.js");
  const offer = () => {
    const w = reg.waiting;
    if (w && navigator.serviceWorker.controller) app.offerUpdate({ accept: () => ((reloading = true), w.postMessage("activate")) });
  };
  offer();
  reg.addEventListener("updatefound", () => {
    const w = reg.installing;
    w?.addEventListener("statechange", () => w.state === "installed" && offer());
  });
  document.addEventListener("visibilitychange", () => document.visibilityState === "visible" && void reg.update().catch(() => {}));
}

async function start(): Promise<void> {
  const root = document.getElementById("app")!;
  let model: Model;
  try {
    if (import.meta.env.DEV && new URLSearchParams(location.search).has("demo")) model = await (await import("./demo/demo")).demoModel();
    else model = await Model.start({ db: await Db.open() });
  } catch (e) {
    clear(root, h("main", {}, banner("error", messageOf(e))));
    return;
  }
  const error = await model.returned(location.search);
  if (/[?&](code|error)=/.test(location.search)) history.replaceState(null, "", `/${location.hash}`);
  const app = new App(model, root, error);
  syncWhileVisible(model);
  keepAwake(model);
  await offline(app).catch(() => {});
}

void start();
