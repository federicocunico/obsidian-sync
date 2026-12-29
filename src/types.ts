// Mirrors of the Rust IPC types (src-tauri/src/commands.rs and friends).

export type Outcome =
  | "Success" | "SuccessWithConflicts" | "NeedsResync" | "SafetyStop" | "AuthError"
  | "QuotaExceeded" | "TransientError" | "ConfigError" | "Cancelled" | "EngineError";

export type PauseReason =
  | "needs_resync" | "safety_stop" | "auth_error" | "config_error" | "baseline_changed"
  | "deleting" | "deletion_incomplete" | "unknown";
export type Phase = "starting" | "listing" | "transferring" | "finalizing";
export type ProfileKind = "drive_service_account" | "drive_oauth" | "dropbox_oauth" | "onedrive_personal" | "mega";

export interface MatchedCause { rule_id: string; outcome: Outcome; cause: string; fixes: string[]; excerpt: string }
export interface Conflict { path: string; copies: string[] }
export interface Hazard {
  path: string; kind: string; hint: string; original?: string; with?: string; chars?: string; name?: string;
  size?: number; limit?: number; length?: number;
}
export interface DirectionCounts { copies: number; deletes: number; names: string[] }
export interface Preview { uploads: DirectionCounts; downloads: DirectionCounts; unchanged: number; local_files: number; both_sides_non_empty: boolean }
export interface BlockedDeletions { side: string; count: number; total: number }

export interface RunSummary {
  id: string; kind: string; started_at: string; duration_ms: number; outcome: Outcome;
  cause: MatchedCause | null; warnings: MatchedCause[]; blocked: BlockedDeletions | null;
  uploads: number; downloads: number; bytes: number; conflicts: Conflict[]; hazards: Hazard[];
  preview: Preview | null; log_file: string;
  /** Files this sync gave up on for the first time; every one left out is in `hazards` (`not_synced`). */
  newly_skipped?: string[];
}

export interface Progress {
  job: string; vault: string | null; phase: Phase; bytes: number; total_bytes: number; transfers: number;
  total_transfers: number; current_file: string | null;
}

export interface VaultStatus {
  id: string; paused: PauseReason | null; last: RunSummary | null; initialized: boolean;
  consecutive_transient: number; final_retry_pending: boolean; queued: boolean; next_periodic_at: string | null;
  last_success_at: string | null;
  /** Conflicts whose copies are still in the vault, across runs (conflict-tracking spec). */
  unresolved_conflicts: Conflict[];
}

export interface CoordStatus {
  running: string | null; running_vault: string | null; progress: Progress | null; obsidian_running: boolean;
  quitting: boolean; engine_error: string | null; vaults: VaultStatus[];
}

export type WizardStep = "account" | "choose_vault" | "initial_resync";
export type BootDecision =
  | { kind: "onboarding"; step: WizardStep; vault: string | null; notice: string | null }
  | { kind: "launch"; vault: string; needs_resync: string[] };
export type Boot =
  | { stage: "starting" } | { stage: "onboarding"; decision: BootDecision } | { stage: "syncing"; vault: string }
  | { stage: "decision"; vault: string; summary: RunSummary } | { stage: "launching" } | { stage: "resident" };

// Updates (app-auto-update change, src-tauri/src/update_check.rs).
export interface InstallerAsset { name: string; url: string; size: number; sha256: string }
export type InstallKind = "nsis" | "msi" | "dmg";
export interface UpdateInfo {
  version: string; current: string; page_url: string; installer: InstallerAsset | null; install_kind: InstallKind | null;
}
export type UpdatePhase =
  | { phase: "available" }
  | { phase: "downloading"; done: number; total: number }
  | { phase: "ready" }
  | { phase: "failed"; message: string; cancelled: boolean }
  | { phase: "installing" };
export interface UpdateStatus { info: UpdateInfo; phase: UpdatePhase; auto_download: boolean; release_build: boolean }
export type UpdateCheckResult =
  | { result: "up_to_date"; current: string }
  | { result: "available"; status: UpdateStatus }
  | { result: "failed"; message: string };
export interface UpdatePrefs { auto_download: boolean }
/** `update://progress` payload (at most 4 per second). */
export interface UpdateProgress { version: string; done: number; total: number }
/** `update://failed` payload. */
export interface UpdateFailed { version: string; message: string; cancelled: boolean }

export interface StatusDto {
  coord: CoordStatus | null; boot: Boot; app_version: string; engine_version: string | null;
  engine_error: string | null; update: UpdateStatus | null;
}

export interface RemoteTarget { folder_id: string | null; path: string }
export interface Profile {
  id: string; label: string; kind: ProfileKind; client_email: string | null; shared_drive_id: string | null;
  custom_client: boolean; identity: string | null; root: RemoteTarget; drive_id: string | null;
  app_client: boolean; validated_at: string | null;
}
/** An account with the names of the vaults that use it. */
export interface Account extends Profile { vaults: string[] }

export interface Vault {
  id: string; name: string; account_id: string; remote_path: string; local_path: string;
  interval_min: number; closed_interval_min: number; extra_excludes: string[];
  added_at: string | null; group_id: string | null;
}
export type Layout = "grid" | "list";
export type SortKey = "name" | "added" | "last_success" | "provider";
export interface Group { id: string; name: string; collapsed: boolean }
export interface LibraryView { layout: Layout; sort: { key: SortKey; desc: boolean }; groups: Group[] }
/** Appearance spec: "system" follows the OS. */
export type Theme = "system" | "light" | "dark";

export interface Config {
  schema_version: number; accounts: Profile[]; vaults: Vault[]; last_used_vault: string | null; library: LibraryView;
  appearance: { theme: Theme }; updates: UpdatePrefs;
}

export interface ProviderDto { kind: ProfileKind; name: string; tier: "main" | "advanced" | "experimental"; one_click: boolean; warning: string | null }
export interface RemoteEntry { name: string; path: string; is_dir: boolean; is_vault: boolean; size: number | null; modified: string | null }
export interface LocalCheck { path: string; will_create: boolean; warning: string | null }
export interface DropProgress { vault_id: string; file: string; copied: number; total: number }
/** Result of a drop: final paths of the dropped items, files copied (folder contents included). */
export interface DropOutcome { paths: string[]; files: number; renamed: number; skipped: number }

export type Step = "config" | "connect" | "target" | "quota" | "write_probe";
export type StepStatus = "running" | "passed" | "warning" | "not_reported" | "failed" | "not_run";
export interface StepResult {
  step: Step; status: StepStatus; duration_ms: number; cause: string | null; fixes: string[];
  excerpt: string | null; detail: string | null;
}
export interface ValidationReport {
  profile_id: string; steps: StepResult[]; passed: boolean;
  quota: { total: number | null; used: number | null; free: number | null } | null;
  can_create_folder: boolean; diag_file: string | null; validated_at: string | null;
}

export interface SaveResult { resync_required: boolean }
export interface PreviewDto { summary: RunSummary; preview: Preview }
export type Registration = "registered" | "not_registered" | "unknown";
export interface OpenResult { opened: boolean; installed: boolean; registration: Registration; vault_path: string; download_url: string }
export type OauthState =
  | { state: "starting" } | { state: "waiting_for_browser"; url: string } | { state: "connected" }
  | { state: "failed"; reason: string } | { state: "cancelled" } | { state: "timed_out" };

export type DeleteScope = "library" | "local" | "everywhere";
export type DeleteStep =
  | { state: "done" } | { state: "skipped" } | { state: "not_run" } | { state: "failed"; detail: string };
export interface DeleteReport { remote: DeleteStep; local: DeleteStep; library: DeleteStep }
