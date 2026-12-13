// Update banner and manual check logic (app-auto-update, design D9), free of DOM and IPC so it
// is unit-tested; views/updatebanner.ts renders it.
import { S } from "./strings";
import type { UpdateCheckResult, UpdatePrefs, UpdateStatus } from "./types";

/** Session-only banner state (kept in `ctx.updateUi`, never persisted). */
export interface UpdateUi {
  /** ✕ or "Later": hidden until the app restarts or a manual check. */
  dismissed: boolean;
  /** Error of the last banner action (download or install refused). */
  error: string | null;
}

export type UpdateAction = "download" | "retry" | "resume" | "cancel" | "install" | "later" | "notes";

export interface UpdateBannerModel {
  tone: "info" | "ok" | "warn";
  text: string;
  /** Determinate download progress. */
  progress: { done: number; total: number; label: string } | null;
  /** How the installer behaves on this computer (MSI permission prompt, macOS disk image). */
  note: string | null;
  error: string | null;
  actions: UpdateAction[];
  dismissible: boolean;
}

const MB = 1024 * 1024;

/** "40% · 12 of 30 MB" (one decimal under 10 MB). */
export function downloadProgressText(done: number, total: number): string {
  const pct = total > 0 ? Math.min(100, Math.max(0, Math.floor((done / total) * 100))) : 0;
  const mb = (n: number) => (total < 10 * MB ? (n / MB).toFixed(1) : String(Math.round(n / MB)));
  return S.update.progress(pct, mb(Math.min(done, total || done)), mb(total));
}

/** What the update banner shows, or null when there is nothing to show or it was dismissed. */
export function updateBannerModel(st: UpdateStatus | null, ui: UpdateUi): UpdateBannerModel | null {
  if (!st || ui.dismissed) return null;
  const v = st.info.version;
  // Dev builds and releases without a verified installer for this computer: release notes only.
  const canAct = st.release_build && st.info.installer != null;
  const note = st.info.install_kind === "msi" ? S.update.noteMsi : st.info.install_kind === "dmg" ? S.update.noteDmg : null;
  const base = { progress: null, note: null, error: ui.error, dismissible: true };
  const withNotes = (acts: UpdateAction[]): UpdateAction[] => [...(canAct ? acts : []), "notes"];
  const p = st.phase;
  switch (p.phase) {
    case "available":
      return {
        ...base, tone: "info", text: S.update.available(v),
        actions: withNotes(!st.auto_download || ui.error ? ["download"] : []),
      };
    case "downloading":
      return {
        ...base, tone: "info", text: S.update.downloading(v),
        progress: { done: Math.min(p.done, p.total || p.done), total: p.total, label: downloadProgressText(p.done, p.total) },
        actions: withNotes(["cancel"]),
      };
    case "ready":
      return { ...base, tone: "ok", text: S.update.ready(v), note, actions: withNotes(["install", "later"]) };
    case "failed":
      return p.cancelled
        ? { ...base, tone: "info", text: S.update.paused, actions: withNotes(["download"]) }
        : { ...base, tone: "warn", text: S.update.failed(v, p.message), actions: withNotes(["retry"]) };
    case "installing":
      return { ...base, tone: "info", text: S.update.installing, note, actions: ["notes"], dismissible: false };
  }
}

export interface UpdateDeps {
  downloadUpdate: (version: string) => Promise<void>;
  cancelUpdateDownload: () => Promise<void>;
  installUpdate: (version: string) => Promise<void>;
  openUpdate: () => Promise<void>;
}

function message(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : JSON.stringify(e);
}

/** Runs a banner button; a refused command is kept in `ui.error` and shown in the banner. */
export async function runUpdateAction(action: UpdateAction, st: UpdateStatus, ui: UpdateUi, deps: UpdateDeps): Promise<void> {
  const v = st.info.version;
  try {
    switch (action) {
      case "download":
      case "retry":
      case "resume":
        ui.error = null;
        await deps.downloadUpdate(v);
        break;
      case "cancel":
        await deps.cancelUpdateDownload();
        break;
      case "install":
        ui.error = null;
        await deps.installUpdate(v);
        break;
      case "later":
        ui.dismissed = true;
        break;
      case "notes":
        await deps.openUpdate();
        break;
    }
  } catch (e) {
    ui.error = message(e);
  }
}

/** "Check for updates": always clears the dismissal; a refused call becomes a failed result. */
export async function manualUpdateCheck(ui: UpdateUi, check: () => Promise<UpdateCheckResult>): Promise<UpdateCheckResult> {
  ui.dismissed = false;
  try {
    return await check();
  } catch (e) {
    return { result: "failed", message: message(e) };
  }
}

/** "Download updates automatically": the config with the new value once saved, or the error. */
export async function saveAutoDownload<C extends { updates: UpdatePrefs }>(
  config: C, on: boolean, save: (autoDownload: boolean) => Promise<void>,
): Promise<{ config: C; error: string | null }> {
  try {
    await save(on);
    return { config: { ...config, updates: { ...config.updates, auto_download: on } }, error: null };
  } catch (e) {
    return { config, error: message(e) };
  }
}

/** Result line under "Check for updates". */
export function checkResultText(r: UpdateCheckResult): { tone: "ok" | "info" | "error"; text: string } {
  switch (r.result) {
    case "up_to_date": return { tone: "ok", text: S.update.upToDate(r.current) };
    case "available": return { tone: "info", text: S.update.available(r.status.info.version) };
    case "failed": return { tone: "error", text: S.update.checkFailed(r.message) };
  }
}
