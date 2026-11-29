// All user-facing strings live here (design: UI language). Adding a language is data-only.
import type { Outcome, PauseReason, Phase, ProfileKind, Step } from "./types";

export const S = {
  app: "Obsidian GDrive Launcher",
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
    baseline_changed: "settings changed, resync required",
  } satisfies Record<PauseReason, string>,
  phases: { starting: "Starting", listing: "Listing files", transferring: "Transferring", finalizing: "Finalizing" } satisfies Record<Phase, string>,
  boot: {
    starting: "Starting…",
    syncing: "Syncing",
    launching: "Opening Obsidian",
    decision: "Sync did not complete",
    onboarding: "Setup",
  },
  tray: {
    syncing: "Syncing…",
    paused: "Sync paused — action required",
    never: "Not synced yet",
    last: "Last sync:",
    lastFailed: (t: string) => `Last sync failed: ${t}`,
  },
  interval: { range: "Enter a whole number of minutes from 1 to 120" },
  kinds: {
    drive_service_account: "Google Drive – Service Account",
    drive_oauth: "Google Drive – user login",
    dropbox_oauth: "Dropbox",
  } satisfies Record<ProfileKind, string>,
  steps: {
    config: "Configuration check",
    connect: "Connectivity and authentication",
    target: "Target folder access",
    quota: "Storage quota",
    write_probe: "Write probe",
  } satisfies Record<Step, string>,
  nav: { status: "Status", settings: "Settings", logs: "Logs" },
  update: {
    available: (v: string) => `Version ${v} is available.`,
    download: "Download installer",
    page: "Open release page",
    howto: "Run the downloaded installer after quitting the launcher (tray → Quit). Your settings are kept.",
  },
  obsidian: {
    notInstalled: "Obsidian is required to open your vault. Syncing keeps working without it.",
    download: "Download Obsidian",
    notRegistered: "Obsidian has not opened this folder yet. In Obsidian choose “Open folder as vault” once for this path:",
    copy: "Copy path",
    copied: "Copied",
  },
};
