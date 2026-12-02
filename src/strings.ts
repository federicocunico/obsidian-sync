// All user-facing strings live here (design: UI language). Adding a language is data-only.
import type { Outcome, PauseReason, Phase, ProfileKind, Step } from "./types";

export const S = {
  app: "Obsidian Manager",
  unofficial: "Unofficial — not affiliated with Obsidian",
  outcomes: {
    Success: "Success",
    SuccessWithConflicts: "Success with conflicts",
    NeedsResync: "Resync required",
    SafetyStop: "Safety stop: too many deletions",
    AuthError: "Authentication failed",
    QuotaExceeded: "Storage quota exceeded",
    TransientError: "Temporary failure",
    ConfigError: "Configuration problem",
    Cancelled: "Cancelled",
    EngineError: "Sync engine error",
  } satisfies Record<Outcome, string>,
  pause: {
    needs_resync: "a resync is required",
    safety_stop: "safety stop",
    auth_error: "login required",
    config_error: "configuration problem",
    baseline_changed: "settings changed, a quick resync is required",
    deleting: "being deleted",
    deletion_incomplete: "the deletion did not finish",
    unknown: "paused",
  } satisfies Record<PauseReason, string>,
  phases: { starting: "Starting", listing: "Listing files", transferring: "Transferring", finalizing: "Finalizing" } satisfies Record<Phase, string>,
  boot: {
    starting: "Starting…",
    syncing: "Syncing",
    launching: "Opening Obsidian",
    decision: "sync did not complete",
    onboarding: "Setup",
  },
  vault: {
    syncing: "Syncing…",
    attention: "Needs attention",
    setup: "First sync pending",
    queued: "Waiting to sync",
    notSynced: "Not synced yet",
    syncedAt: (t: string) => `Synced ${t}`,
    warnings: "warnings",
    conflicts: "conflicts",
    retry: "Will retry",
    paused: "Sync paused",
    needsFirstSync: "The first sync of this vault has not completed yet.",
    noAccount: "Account missing",
    /** `side` is where the files went missing ("local" = this computer). */
    safetyStop: (n: number, total: number, side: string) =>
      side === "local"
        ? `Safety stop: ${n} of ${total} files are missing on this computer, so they were not deleted in the cloud. Nothing was deleted.`
        : `Safety stop: ${n} of ${total} files are missing in the cloud, so they were not deleted on this computer. Nothing was deleted.`,
  },
  interval: { range: "Enter a whole number of minutes from 1 to 120" },
  provider: {
    drive_service_account: "Google Drive",
    drive_oauth: "Google Drive",
    dropbox_oauth: "Dropbox",
    onedrive_personal: "OneDrive",
    mega: "MEGA",
  } satisfies Record<ProfileKind, string>,
  kinds: {
    drive_service_account: "Google Drive – Service Account",
    drive_oauth: "Google Drive – user login",
    dropbox_oauth: "Dropbox",
    onedrive_personal: "OneDrive (personal)",
    mega: "MEGA",
  } satisfies Record<ProfileKind, string>,
  steps: {
    config: "Configuration check",
    connect: "Connectivity and authentication",
    target: "Vault folder access",
    quota: "Storage quota",
    write_probe: "Write probe",
  } satisfies Record<Step, string>,
  nav: { vaults: "Vaults", accounts: "Accounts", logs: "Activity & logs", settings: "Settings" },
  update: {
    available: (v: string) => `Version ${v} is available.`,
    download: "Download installer",
    page: "Open release page",
    howto: "Run the downloaded installer after quitting Obsidian Manager (tray → Quit). Your settings are kept.",
  },
  obsidian: {
    notInstalled: "Obsidian is required to open your vault. Syncing keeps working without it.",
    download: "Download Obsidian",
    notRegistered: "Obsidian does not know this vault yet, and it can only be added while Obsidian is closed. Quit Obsidian and choose Open in Obsidian again, or in Obsidian choose “Open folder as vault” for this path:",
    copy: "Copy path",
    copied: "Copied",
  },
  privacy:
    "Your login stays on this computer. Files go straight from here to your cloud — nothing passes through us. The app only works inside the folder it uses for vaults (default /Obsidian).",
};
