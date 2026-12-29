// Typed wrappers for every IPC command and event.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  Account, Boot, Config, DeleteReport, DeleteScope, CoordStatus, DropOutcome, DropProgress, LocalCheck, OauthState, OpenResult, PreviewDto, Profile,
  ProfileKind, Progress, ProviderDto, RemoteEntry, RemoteTarget, RunSummary, SaveResult, StatusDto, StepResult,
  LibraryView, Theme, UpdateCheckResult, UpdateFailed, UpdateProgress, UpdateStatus, ValidationReport, Vault,
} from "./types";

export interface VaultSettingsInput { name?: string; local_path?: string; interval_min?: number; closed_interval_min?: number; extra_excludes?: string[] }
export interface AddVaultInput { account_id: string; remote_path: string; name: string; local_path: string; create: boolean }

export const api = {
  getStatus: () => invoke<StatusDto>("get_status"),
  getConfig: () => invoke<Config>("get_config"),
  // vault library
  proposeLocalFolder: (name: string) => invoke<string>("propose_local_folder", { name }),
  checkLocalFolder: (path: string, vaultId: string | null) => invoke<LocalCheck>("check_local_folder", { path, vaultId }),
  addVault: (input: AddVaultInput) => invoke<Vault>("add_vault", { input }),
  removeVault: (vaultId: string) => invoke<void>("remove_vault", { vaultId }),
  deleteVault: (vaultId: string, scope: DeleteScope, confirmName: string) =>
    invoke<DeleteReport>("delete_vault", { vaultId, scope, confirmName }),
  cancelDelete: (vaultId: string) => invoke<void>("cancel_delete", { vaultId }),
  resumeVault: (vaultId: string) => invoke<void>("resume_vault", { vaultId }),
  refreshConflicts: (vaultId: string) => invoke<void>("refresh_conflicts", { vaultId }),
  setLibraryView: (view: LibraryView) => invoke<Config>("set_library_view", { view }),
  setVaultGroup: (vaultId: string, groupId: string | null) => invoke<Config>("set_vault_group", { vaultId, groupId }),
  setTheme: (theme: Theme) => invoke<Config>("set_theme", { theme }),
  saveVaultSettings: (vaultId: string, input: VaultSettingsInput) => invoke<SaveResult>("save_vault_settings", { vaultId, input }),
  // accounts
  listProviders: () => invoke<ProviderDto[]>("list_providers"),
  listProfiles: () => invoke<Account[]>("list_profiles"),
  addSaProfile: (label: string, keyPath: string, folderRef: string, sharedDriveId: string | null) =>
    invoke<Profile>("add_sa_profile", { label, keyPath, folderRef, sharedDriveId }),
  addMegaProfile: (label: string, email: string, password: string, profileId: string | null) =>
    invoke<Profile>("add_mega_profile", { label, email, password, profileId }),
  startOauth: (input: { kind: ProfileKind; label: string; client_id?: string; client_secret?: string; profile_id?: string }) =>
    invoke<Profile>("start_oauth", { input }),
  cancelOauth: () => invoke<void>("cancel_oauth"),
  deleteProfile: (id: string) => invoke<void>("delete_profile", { id }),
  renameProfile: (id: string, label: string) => invoke<void>("rename_profile", { id, label }),
  setAccountRoot: (id: string, input: string, asFolderRef: boolean) =>
    invoke<RemoteTarget>("set_account_root", { id, input, asFolderRef }),
  validateProfile: (id: string, createMissing: boolean) =>
    invoke<ValidationReport>("validate_profile", { id, createMissing }),
  // browser
  listRemote: (accountId: string, path: string | null) => invoke<RemoteEntry[]>("list_remote", { accountId, path }),
  dropFiles: (vaultId: string, files: string[], subfolder: string | null) =>
    invoke<DropOutcome>("drop_files", { vaultId, files, subfolder }),
  // sync
  previewResync: (vaultId: string) => invoke<PreviewDto>("preview_resync", { vaultId }),
  runResync: (vaultId: string) => invoke<RunSummary>("run_resync", { vaultId }),
  confirmDeletions: (vaultId: string) => invoke<RunSummary>("confirm_deletions", { vaultId }),
  syncNow: (vaultId: string) => invoke<RunSummary>("sync_now", { vaultId }),
  retrySync: (vaultId: string) => invoke<RunSummary>("retry_sync", { vaultId }),
  syncAll: () => invoke<void>("sync_all"),
  openVault: (vaultId: string) => invoke<OpenResult | null>("open_vault", { vaultId }),
  showVaultFolder: (vaultId: string) => invoke<void>("show_vault_folder", { vaultId }),
  // logs and app
  listRuns: () => invoke<RunSummary[]>("list_runs"),
  readRunLog: (file: string) => invoke<string>("read_run_log", { file }),
  openLogDir: () => invoke<void>("open_log_dir"),
  pickFolder: () => invoke<string | null>("pick_folder"),
  pickKeyFile: () => invoke<string | null>("pick_key_file"),
  // updates: progress and outcome of a download arrive as `update://…` events
  /** Opens the release page (release notes). */
  openUpdate: () => invoke<void>("open_update"),
  checkUpdate: () => invoke<UpdateCheckResult>("check_update"),
  downloadUpdate: (version: string) => invoke<void>("download_update", { version }),
  cancelUpdateDownload: () => invoke<void>("cancel_update_download"),
  /** Finishes syncs, starts the installer and exits; rejects when the file is no longer valid. */
  installUpdate: (version: string) => invoke<void>("install_update", { version }),
  setUpdatePrefs: (autoDownload: boolean) => invoke<void>("set_update_prefs", { autoDownload }),
  openExternal: (which: "obsidian_download" | "readme_accounts" | "readme_install" | "privacy") =>
    invoke<void>("open_external", { which }),
  prelaunchAction: (action: "retry" | "open_anyway", vaultId: string) => invoke<void>("prelaunch_action", { action, vaultId }),
  finishOnboarding: (vaultId: string) => invoke<OpenResult>("finish_onboarding", { vaultId }),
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
  runFinished: (f: (vault: string | null, s: RunSummary) => void) =>
    listen<[string | null, RunSummary]>("run://finished", (e) => f(e.payload[0], e.payload[1])),
  guidance: (f: (r: OpenResult) => void) => listen<OpenResult>("obsidian://guidance", (e) => f(e.payload)),
  updateAvailable: (f: (u: UpdateStatus) => void) => listen<UpdateStatus>("update://available", (e) => f(e.payload)),
  updateProgress: (f: (p: UpdateProgress) => void) => listen<UpdateProgress>("update://progress", (e) => f(e.payload)),
  updateReady: (f: (u: { version: string }) => void) => listen<{ version: string }>("update://ready", (e) => f(e.payload)),
  updateFailed: (f: (u: UpdateFailed) => void) => listen<UpdateFailed>("update://failed", (e) => f(e.payload)),
  updateInstalling: (f: (u: { version: string }) => void) =>
    listen<{ version: string }>("update://installing", (e) => f(e.payload)),
  dropProgress: (f: (p: DropProgress) => void) => listen<DropProgress>("drop://progress", (e) => f(e.payload)),
  profilesChanged: (f: () => void) => listen<null>("profiles://changed", () => f()),
};

export type { UnlistenFn };

/** Errors from commands arrive as strings. */
export function errText(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : JSON.stringify(e);
}
