// Fictional demo data for README screenshots (project-docs spec). Every name, email and path
// here is invented. Dates are relative to "now" so labels like "Synced 14:32" stay realistic.
import type {
  Account, Config, CoordStatus, ProviderDto, RemoteEntry, RunSummary, StatusDto, UpdateStatus, Vault, VaultStatus,
} from "../types";

/** Marker string: a production build must not contain it (checked after `npm run build`). */
export const DEMO_MARKER = "om-demo-fixtures-7f3a";

const ago = (min: number, now: Date) => new Date(now.getTime() - min * 60_000).toISOString();

function run(id: string, startedMin: number, now: Date, extra: Partial<RunSummary> = {}): RunSummary {
  return {
    id, kind: "periodic", started_at: ago(startedMin, now), duration_ms: 4_200, outcome: "Success", cause: null,
    warnings: [], blocked: null, uploads: 2, downloads: 1, bytes: 48_000, conflicts: [], hazards: [], preview: null,
    log_file: `${id}.log`, ...extra,
  };
}

const home = "C:\\Users\\alex\\Documents\\Obsidian";

function vault(id: string, name: string, account: string, group: string | null, addedDaysAgo: number, now: Date): Vault {
  return {
    id, name, account_id: account, remote_path: `Obsidian/${name}`, local_path: `${home}\\${name}`,
    interval_min: 5, closed_interval_min: 5, extra_excludes: [], added_at: ago(addedDaysAgo * 1440, now), group_id: group,
  };
}

export interface DemoData {
  config: Config;
  accounts: Account[];
  status: StatusDto;
  providers: ProviderDto[];
  runs: RunSummary[];
  remote: Record<string, RemoteEntry[]>;
}

export function demoData(now = new Date()): DemoData {
  const vaults = [
    vault("personal", "Personal", "dbx", "home", 400, now),
    vault("work", "Work notes", "od", "work", 210, now),
    vault("thesis", "Thesis", "dbx", "work", 120, now),
    vault("recipes", "Recipes", "dbx", "home", 60, now),
    vault("archive", "Archive 2024", "od", null, 30, now),
  ];
  const config: Config = {
    schema_version: 2, accounts: [], vaults, last_used_vault: "personal",
    library: {
      layout: "grid", sort: { key: "name", desc: false },
      groups: [{ id: "work", name: "Work & study", collapsed: false }, { id: "home", name: "Home", collapsed: false }],
    },
    appearance: { theme: "system" }, updates: { auto_download: true },
  };
  const profile = (id: string, kind: Account["kind"], label: string, identity: string, names: string[]): Account => ({
    id, kind, label, identity, client_email: null, shared_drive_id: null, custom_client: false,
    root: { folder_id: null, path: "Obsidian" }, drive_id: null, app_client: true, validated_at: ago(90 * 1440, now), vaults: names,
  });
  const accounts = [
    profile("dbx", "dropbox_oauth", "Dropbox", "alex@example.com", ["Personal", "Thesis", "Recipes"]),
    profile("od", "onedrive_personal", "OneDrive", "alex.work@example.com", ["Work notes", "Archive 2024"]),
  ];
  config.accounts = accounts.map((a) => {
    const p: Partial<Account> = { ...a };
    delete p.vaults;
    return p as Config["accounts"][number];
  });

  const runs = [
    run("r-personal", 12, now),
    run("r-work", 47, now),
    run("r-thesis", 25, now, {
      outcome: "SuccessWithConflicts",
      conflicts: [{ path: "Chapter 3.md", copies: ["Chapter 3.conflict1.md", "Chapter 3.conflict2.md"] }],
    }),
    run("r-recipes", 95, now, {
      outcome: "SafetyStop", uploads: 0, downloads: 0, bytes: 0, blocked: { side: "local", count: 61, total: 88 },
    }),
    run("r-archive", 26 * 60, now, { kind: "closed" }),
  ];
  const st = (id: string, last: RunSummary, extra: Partial<VaultStatus> = {}): VaultStatus => ({
    id, paused: null, last, initialized: true, consecutive_transient: 0, final_retry_pending: false, queued: false,
    next_periodic_at: ago(-3, now), last_success_at: last.outcome.startsWith("Success") ? last.started_at : ago(26 * 60, now),
    unresolved_conflicts: last.conflicts, ...extra,
  });
  const coord: CoordStatus = {
    running: "periodic", running_vault: "work", obsidian_running: true, quitting: false, engine_error: null,
    progress: {
      job: "periodic", vault: "work", phase: "transferring", bytes: 1_400_000, total_bytes: 3_100_000, transfers: 4,
      total_transfers: 9, current_file: "Meetings/2026-12-02 Planning.md",
    },
    vaults: [
      st("personal", runs[0]), st("work", runs[1]), st("thesis", runs[2]),
      st("recipes", runs[3], { paused: "safety_stop" }), st("archive", runs[4]),
    ],
  };
  const status: StatusDto = {
    coord, boot: { stage: "resident" }, app_version: "0.3.0", engine_version: "1.71.2", engine_error: null, update: null,
  };
  const providers: ProviderDto[] = [
    { kind: "dropbox_oauth", name: "Dropbox", tier: "main", one_click: true, warning: null },
    { kind: "onedrive_personal", name: "OneDrive", tier: "main", one_click: true, warning: null },
    { kind: "drive_oauth", name: "Google Drive", tier: "advanced", one_click: false, warning: null },
    { kind: "drive_service_account", name: "Google Drive (Service Account)", tier: "advanced", one_click: false, warning: null },
    { kind: "mega", name: "MEGA", tier: "experimental", one_click: false, warning: null },
  ];
  const entry = (name: string, isVault: boolean, minAgo: number): RemoteEntry => ({
    name, path: `Obsidian/${name}`, is_dir: true, is_vault: isVault, size: null, modified: ago(minAgo, now),
  });
  const remote: Record<string, RemoteEntry[]> = {
    "dbx:Obsidian": [
      entry("Personal", true, 12), entry("Recipes", true, 95), entry("Thesis", true, 25),
      entry("Book club", true, 9 * 1440), entry("Scans", false, 40 * 1440),
      { name: "Reading list.pdf", path: "Obsidian/Reading list.pdf", is_dir: false, is_vault: false, size: 2_480_000, modified: ago(3 * 1440, now) },
    ],
  };
  return { config, accounts, status, providers, runs, remote };
}

export type DemoUpdate = "available" | "downloading" | "ready";

/** Update banner states for screenshots (`?update=downloading|ready|available`). */
export function demoUpdate(kind: DemoUpdate): UpdateStatus {
  const size = 31_457_280;
  const phase: UpdateStatus["phase"] = kind === "downloading"
    ? { phase: "downloading", done: 12_582_912, total: size }
    : { phase: kind };
  return {
    info: {
      version: "0.4.0", current: "0.3.0", page_url: "https://github.com/example/obsidian-manager/releases/tag/v0.4.0",
      installer: {
        name: "Obsidian.Manager_0.4.0_x64-setup.exe", size, sha256: "0".repeat(64),
        url: "https://github.com/example/obsidian-manager/releases/download/v0.4.0/Obsidian.Manager_0.4.0_x64-setup.exe",
      },
      install_kind: "nsis",
    },
    phase, auto_download: kind !== "available", release_build: true,
  };
}
