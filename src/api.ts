// Typed wrappers for every IPC command and event (design D13).
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  Config, CoordStatus, OauthState, OpenResult, PreviewDto, Profile, ProfileKind, ProfilesDto, Progress,
  RemoteTarget, RunSummary, SaveResult, StatusDto, StepResult, ValidationReport, VaultCheck, Boot,
} from "./types";

export const api = {
  getStatus: () => invoke<StatusDto>("get_status"),
  getConfig: () => invoke<Config>("get_config"),
  checkVault: (path: string) => invoke<VaultCheck>("check_vault", { path }),
  setVault: (path: string, intervalMin: number) => invoke<VaultCheck>("set_vault", { path, intervalMin }),
  saveSettings: (input: { vault_path?: string; interval_min?: number; extra_excludes?: string[] }) =>
    invoke<SaveResult>("save_settings", { input }),
  listProfiles: () => invoke<ProfilesDto>("list_profiles"),
  addSaProfile: (label: string, keyPath: string, folderRef: string, sharedDriveId: string | null) =>
    invoke<Profile>("add_sa_profile", { label, keyPath, folderRef, sharedDriveId }),
  startOauth: (input: { kind: ProfileKind; label: string; client_id?: string; client_secret?: string; profile_id?: string }) =>
    invoke<Profile>("start_oauth", { input }),
  cancelOauth: () => invoke<void>("cancel_oauth"),
  deleteProfile: (id: string) => invoke<void>("delete_profile", { id }),
  renameProfile: (id: string, label: string) => invoke<void>("rename_profile", { id, label }),
  setProfileTarget: (id: string, input: string, asFolderRef: boolean) =>
    invoke<RemoteTarget>("set_profile_target", { id, input, asFolderRef }),
  bindProfile: (id: string) => invoke<SaveResult>("bind_profile", { id }),
  validateProfile: (id: string, createMissing: boolean) =>
    invoke<ValidationReport>("validate_profile", { id, createMissing }),
  previewResync: () => invoke<PreviewDto>("preview_resync"),
  runResync: () => invoke<RunSummary>("run_resync"),
  confirmDeletions: () => invoke<RunSummary>("confirm_deletions"),
  syncNow: () => invoke<RunSummary>("sync_now"),
  openObsidian: () => invoke<OpenResult>("open_obsidian"),
  listRuns: () => invoke<RunSummary[]>("list_runs"),
  readRunLog: (file: string) => invoke<string>("read_run_log", { file }),
  openLogDir: () => invoke<void>("open_log_dir"),
  pickFolder: () => invoke<string | null>("pick_folder"),
  pickKeyFile: () => invoke<string | null>("pick_key_file"),
  openExternal: (which: "obsidian_download" | "readme_accounts" | "readme_install") =>
    invoke<void>("open_external", { which }),
  prelaunchAction: (action: "retry" | "open_anyway") => invoke<void>("prelaunch_action", { action }),
  finishOnboarding: () => invoke<OpenResult>("finish_onboarding"),
  quitApp: () => invoke<void>("quit_app"),
  hideWindow: () => invoke<void>("hide_window"),
  routeReady: () => invoke<string | null>("route_ready"),
};

export const events = {
  status: (f: (s: CoordStatus) => void) => listen<CoordStatus>("status://changed", (e) => f(e.payload)),
  progress: (f: (p: Progress) => void) => listen<Progress>("sync://progress", (e) => f(e.payload)),
  validationStep: (f: (s: StepResult) => void) => listen<StepResult>("validation://step", (e) => f(e.payload)),
  oauth: (f: (s: OauthState) => void) => listen<OauthState>("oauth://state", (e) => f(e.payload)),
  boot: (f: (b: Boot) => void) => listen<Boot>("boot://changed", (e) => f(e.payload)),
  navigate: (f: (route: string) => void) => listen<string>("ui://navigate", (e) => f(e.payload)),
  runFinished: (f: (s: RunSummary) => void) => listen<RunSummary>("run://finished", (e) => f(e.payload)),
  guidance: (f: () => void) => listen<null>("obsidian://guidance", () => f()),
  update: (f: (p: { version: string; downloaded: number; total: number | null }) => void) =>
    listen<{ version: string; downloaded: number; total: number | null }>("update://progress", (e) => f(e.payload)),
};

export type { UnlistenFn };

/** Errors from commands arrive as strings. */
export function errText(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : JSON.stringify(e);
}
