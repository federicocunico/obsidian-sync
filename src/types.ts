// Mirrors of the Rust IPC types (src-tauri/src/commands.rs and friends).

export type Outcome =
  | "Success" | "SuccessWithConflicts" | "NeedsResync" | "SafetyStop" | "AuthError"
  | "QuotaExceeded" | "TransientError" | "ConfigError" | "Cancelled" | "EngineError";

export type PauseReason = "needs_resync" | "safety_stop" | "auth_error" | "config_error" | "baseline_changed";
export type Phase = "starting" | "listing" | "transferring" | "finalizing";
export type ProfileKind = "drive_service_account" | "drive_oauth" | "dropbox_oauth";

export interface MatchedCause { rule_id: string; outcome: Outcome; cause: string; fixes: string[]; excerpt: string }
export interface Conflict { path: string; copies: string[] }
export interface Hazard { path: string; kind: string; hint: string; original?: string; with?: string; chars?: string; name?: string }
export interface DirectionCounts { copies: number; deletes: number; names: string[] }
export interface Preview { uploads: DirectionCounts; downloads: DirectionCounts; unchanged: number; local_files: number; both_sides_non_empty: boolean }
export interface BlockedDeletions { side: string; count: number; total: number }

export interface RunSummary {
  id: string; kind: string; started_at: string; duration_ms: number; outcome: Outcome;
  cause: MatchedCause | null; warnings: MatchedCause[]; blocked: BlockedDeletions | null;
  uploads: number; downloads: number; bytes: number; conflicts: Conflict[]; hazards: Hazard[];
  preview: Preview | null; log_file: string;
}

export interface Progress {
  job: string; phase: Phase; bytes: number; total_bytes: number; transfers: number;
  total_transfers: number; current_file: string | null;
}

export interface CoordStatus {
  running: string | null; progress: Progress | null; paused: PauseReason | null; last: RunSummary | null;
  initialized: boolean; obsidian_running: boolean; consecutive_transient: number;
  final_retry_pending: boolean; quitting: boolean; engine_error: string | null; next_periodic_at: string | null;
}

export type WizardStep = "vault" | "account" | "interval" | "initial_resync";
export type BootDecision = { kind: "onboarding"; step: WizardStep; notice: string | null } | { kind: "launch" };
export type Boot =
  | { stage: "starting" } | { stage: "onboarding"; decision: BootDecision } | { stage: "syncing" }
  | { stage: "decision"; summary: RunSummary } | { stage: "launching" } | { stage: "resident" };

export interface StatusDto {
  coord: CoordStatus | null; boot: Boot; app_version: string; engine_version: string | null;
  engine_error: string | null; update_available: UpdateInfo | null; bound_label: string | null;
}

export interface UpdateInfo { version: string; page_url: string; download_url: string | null; asset_name: string | null }
export interface RemoteTarget { folder_id: string | null; path: string }
export interface Profile {
  id: string; label: string; kind: ProfileKind; client_email: string | null; shared_drive_id: string | null;
  custom_client: boolean; identity: string | null; target: RemoteTarget | null; validated_at: string | null;
}
export interface Config {
  schema_version: number;
  vault: { path: string; profile_id: string; remote_target: RemoteTarget } | null;
  sync: { interval_min: number; extra_excludes: string[] };
  profiles: Profile[];
}
export interface ProfilesDto { profiles: Profile[]; bound: string | null; pending_vault: string | null; google_login_ready: boolean }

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

export interface VaultCheck { path: string; has_obsidian_dir: boolean; warning: string | null }
export interface SaveResult { resync_required: boolean }
export interface PreviewDto { summary: RunSummary; preview: Preview }
export type Registration = "registered" | "not_registered" | "unknown";
export interface OpenResult { opened: boolean; installed: boolean; registration: Registration; vault_path: string; download_url: string }
export type OauthState =
  | { state: "starting" } | { state: "waiting_for_browser"; url: string } | { state: "connected" }
  | { state: "failed"; reason: string } | { state: "cancelled" } | { state: "timed_out" };
