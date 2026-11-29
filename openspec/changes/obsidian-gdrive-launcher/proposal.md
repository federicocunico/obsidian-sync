# Proposal

## Why

Keeping an Obsidian vault in sync across Windows and macOS machines today means trusting a generic cloud client (Google Drive for Desktop, Dropbox app) that knows nothing about Obsidian. Those clients sync volatile workspace files, create silent conflict copies, and run whether or not Obsidian is open. Obsidian Sync is a paid alternative. We want a small launcher that replaces the Obsidian shortcut. It pulls the latest vault before Obsidian opens, keeps it synced while Obsidian runs, and pushes the final changes when Obsidian closes. A proven engine (`rclone bisync`) does the sync, and every failure is reported instead of being silently overwritten.

The account model also has to reflect a hard constraint found during planning. Google service accounts created after 15 Apr 2025 have **no storage quota**, so they cannot upload into a personal "My Drive" folder (`403 storageQuotaExceeded`). The user's paid Google One quota applies only to files the user owns. Service-account-only auth would therefore fail for personal Gmail accounts. The launcher must support user-login (OAuth) accounts. It must also prove, before first use, that the selected account can actually write, and explain precisely why not when it cannot.

## What Changes

- New Tauri v2 desktop application (Windows 10/11 x64, macOS Apple Silicon and Intel) that acts as the single entry point for Obsidian.
- **Multi-account remotes**: the user can configure several account profiles, each backed by an rclone remote, and bind exactly one to the vault:
  - Google Drive — OAuth user login in the browser (own quota; project-owned OAuth client, non-sensitive `drive.file` scope) **or** Service Account JSON (Shared Drive or legacy SA with quota).
  - Dropbox — OAuth user login in the browser.
- **Account validation with step-by-step diagnostics**: config check → connectivity → target folder access → quota (`rclone about`) → write probe (upload, verify, delete). The first failing step stops validation, gets a precise mapped cause and a suggested fix, and is written to a diagnostics log the user can view in-app.
- **Onboarding wizard**: pick vault folder, add/select account, choose remote folder, set sync interval (default 5 min), run validation, preview and run the initial `rclone bisync --resync`.
- **Sync engine**: bundled `rclone` sidecar running `bisync` with safe defaults (conflicts keep both copies, max-delete guard, lock expiry, recover/resilient). A default filters file excludes volatile Obsidian files. A Rust-side mutex guarantees a single rclone run at a time. Cross-OS filename hazards (Windows forbidden characters, reserved names, case collisions) are reported.
- **Launch flow**: pre-launch sync with progress → open Obsidian on the vault through `obsidian://open?path=…`.
- **System tray**: last-sync status, Sync now, Open Obsidian, Settings, Logs, Quit. Periodic sync runs while Obsidian is open, and a final push runs when the Obsidian process exits.
- **Error recovery**: system notifications on conflicts, quota/auth failures, and bisync critical errors. A recovery screen offers the log, a dry-run preview, and a guided `--resync`.
- **New-version notification**: the launcher checks GitHub Releases at start and daily and shows a banner linking to the installer for the user's platform; the user downloads and runs it. No in-app automatic install (no updater signing key to manage).
- **CI/CD**: a GitHub Actions workflow triggered by a `v*` tag. It fetches a pinned and checksum-verified rclone per target, embeds the project's OAuth clients from repository secrets, builds `.msi`/`.exe` and `.dmg` (arm64 and x64), and publishes the Release. A separate PR workflow runs lint and tests on macOS and Windows.

## Capabilities

### New Capabilities
- `remote-accounts`: account profiles for supported providers (Google Drive SA/OAuth, Dropbox OAuth), credential handling, rclone remote configuration, and the step-by-step validation/diagnostics pipeline (including quota and write-probe checks).
- `onboarding`: first-run wizard and its persistence (vault path, active account binding, remote folder, interval), plus the guided initial resync.
- `sync-engine`: rclone sidecar execution of `bisync`, filters, single-run locking and request coalescing, output parsing, outcome classification, conflict/critical-error/quota handling, guided resync, and cross-OS filename checks.
- `obsidian-launcher`: startup orchestration (update → pre-sync → launch), Obsidian vault registration check, URI launch, and Obsidian process monitoring that triggers periodic and final syncs.
- `tray-ui`: tray icon and menu, status/progress, settings, log viewer, recovery screen, notifications, single-instance behaviour, and quit semantics.
- `updater-ci`: new-version notification from GitHub Releases, plus the release and PR CI pipelines, including rclone sidecar provisioning.

### Modified Capabilities
- None (greenfield project; `openspec/specs/` is empty).

## Impact

- **New code**: entire repository (Tauri v2 Rust backend under `src-tauri/`, a minimal TypeScript/HTML/CSS frontend under `src/`, CI under `.github/workflows/`, `scripts/` for rclone provisioning, `README.md`).
- **Dependencies**: Tauri v2 plus plugins (notification, dialog, opener, single-instance, log), `reqwest` for the GitHub release check; Rust crates for serialization, process listing (`sysinfo`), directory walking, and URL encoding; bundled `rclone` binary (pinned version, ≥ 1.66 for `--resilient`/`--recover`/`--conflict-resolve`).
- **External systems**: Google Drive API and Dropbox API (through rclone only), GitHub Releases (update feed and artifacts), the local Obsidian installation (URI scheme, `obsidian.json` vault registry, read-only).
- **Security**: service-account JSON and OAuth refresh tokens are stored on disk in the app config dir with user-only permissions. Tokens are never logged.
- **Distribution**: unsigned builds in v1. The README documents the macOS `xattr -cr` workaround and the Windows SmartScreen bypass.
- **Out of scope (v1)**: mobile (iOS/Android); Linux; Windows ARM64; custom Drive/Dropbox API clients or diff/merge logic; multiple vaults (one active vault, though multiple stored accounts); paid code signing/notarization; launch-at-login; config encryption via OS keychain (deferred, see design).
