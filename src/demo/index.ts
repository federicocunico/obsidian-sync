// Demo mode (project-docs spec): the UI in a normal browser with fictional data and no backend.
// Loaded by main.ts only in the Vite dev server with `?demo`; never part of a release build.
// `?shot=<name>` puts a screen into the state a README screenshot needs; `?update=downloading|ready|available`
// shows the update banner in that state.
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import type { Config, LibraryView, Theme, UpdateCheckResult } from "../types";
import { DEMO_MARKER, demoData, demoUpdate, type DemoData } from "./fixtures";

/** Answers one IPC command from the demo data (exported for tests). */
export function demoHandler(data: DemoData): (cmd: string, args?: Record<string, unknown>) => unknown {
  const cfg = (): Config => data.config;
  return (cmd, args = {}) => {
    switch (cmd) {
      case "get_status": return data.status;
      case "get_config": return cfg();
      case "list_profiles": return data.accounts;
      case "list_providers": return data.providers;
      case "list_runs": return data.runs;
      case "read_run_log": return "2026/12/02 14:32:01 INFO  : Bisync successful\n";
      case "route_ready": return null;
      case "list_remote": return data.remote[`${String(args.accountId)}:${String(args.path ?? "Obsidian")}`] ?? [];
      case "propose_local_folder": return `C:\\Users\\alex\\Documents\\Obsidian\\${String(args.name)}`;
      case "set_library_view":
        data.config = { ...cfg(), library: args.view as LibraryView };
        return cfg();
      case "set_vault_group": {
        const group = (args.groupId as string | null) ?? null;
        data.config = { ...cfg(), vaults: cfg().vaults.map((v) => (v.id === args.vaultId ? { ...v, group_id: group } : v)) };
        return cfg();
      }
      case "set_theme":
        data.config = { ...cfg(), appearance: { theme: args.theme as Theme } };
        return cfg();
      case "set_update_prefs": {
        const on = Boolean(args.autoDownload);
        data.config = { ...cfg(), updates: { auto_download: on } };
        if (data.status.update) data.status.update = { ...data.status.update, auto_download: on };
        return null;
      }
      case "check_update": {
        const u = data.status.update;
        const r: UpdateCheckResult = u
          ? { result: "available", status: u }
          : { result: "up_to_date", current: data.status.app_version };
        return r;
      }
      case "cancel_update_download":
        if (data.status.update) data.status.update = { ...data.status.update, phase: { phase: "failed", message: "", cancelled: true } };
        return null;
      default:
        return null;
    }
  };
}

function waitFor<T extends Element>(selector: string, test: (el: T) => boolean = () => true, ms = 4000): Promise<T> {
  return new Promise((resolve, reject) => {
    const start = Date.now();
    const tick = () => {
      const el = [...document.querySelectorAll<T>(selector)].find(test);
      if (el) resolve(el);
      else if (Date.now() - start > ms) reject(new Error(`demo: ${selector} not found`));
      else setTimeout(tick, 50);
    };
    tick();
  });
}

async function prepareShot(shot: string, data: DemoData): Promise<void> {
  if (shot === "delete") {
    const del = await waitFor<HTMLButtonElement>("button", (b) => b.textContent === "Delete vault…");
    del.click();
    const everywhere = await waitFor<HTMLInputElement>('input[name="dd-scope"][value="everywhere"]');
    everywhere.click();
    const name = await waitFor<HTMLInputElement>("#dd-name");
    const vault = data.config.vaults.find((v) => location.hash.includes(`vault=${v.id}`));
    name.value = vault?.name ?? "";
    name.dispatchEvent(new Event("input", { bubbles: true }));
  }
}

export async function installDemo(): Promise<void> {
  const params = new URLSearchParams(location.search);
  const data = demoData();
  if (params.get("layout") === "list") data.config.library.layout = "list";
  const theme = params.get("theme");
  if (theme === "light" || theme === "dark") data.config.appearance.theme = theme;
  const update = params.get("update");
  if (update === "available" || update === "downloading" || update === "ready") data.status.update = demoUpdate(update);
  mockWindows("main");
  const handle = demoHandler(data);
  mockIPC((cmd, payload) => handle(cmd, (payload ?? {}) as Record<string, unknown>), { shouldMockEvents: true });
  document.documentElement.dataset.demo = DEMO_MARKER;
  const shot = params.get("shot");
  if (shot) void prepareShot(shot, data).catch((e) => console.error(e));
}
