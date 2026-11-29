# Obsidian GDrive Launcher

A small desktop launcher (Windows 10/11 x64, macOS Apple Silicon and Intel) that replaces your
Obsidian shortcut. It:

1. pulls the latest vault from Google Drive or Dropbox **before** Obsidian opens,
2. opens Obsidian on the vault,
3. keeps syncing every few minutes while Obsidian runs, and pushes the final changes when you
   quit Obsidian.

All syncing is done by a bundled, pinned [rclone](https://rclone.org) using `rclone bisync`.
Edits made on two machines are never overwritten silently: both versions are kept as
`note.conflict1.md` / `note.conflict2.md`. A mass deletion (more than half the files) stops
the sync and asks you what to do.

The launcher lives in the system tray (Windows notification area, macOS menu bar). Its menu has
the last sync status, **Sync now**, **Open Obsidian**, **Settings**, **Logs** and **Quit**.

- [Install](#install)
- [Using it](#using-it)
- [Accounts](#accounts)
- [Troubleshooting](#troubleshooting)
- [Development](#development)
- [Maintainers: releases and secrets](#maintainers-releases-and-secrets)

## Install

Download the installer for your system from the
[latest release](https://github.com/federicocunico/obsidian-sync/releases/latest):

| System | File |
|---|---|
| Windows 10/11 (x64) | `…_x64-setup.exe` (NSIS) or `…_x64_en-US.msi` |
| macOS Apple Silicon (M1 and later) | `…_aarch64.dmg` |
| macOS Intel | `…_x64.dmg` |

The installers are **not code-signed** (v1), so the OS warns on first launch.

### macOS

1. Open the `.dmg` and drag **Obsidian GDrive Launcher** to **Applications**.
2. If macOS says the app "is damaged" or "from an unidentified developer", run once in
   Terminal:

   ```bash
   xattr -cr "/Applications/Obsidian GDrive Launcher.app"
   ```

3. Open the app. It shows the setup wizard, then lives in the menu bar (no Dock icon).

Repeat the `xattr` step after installing a new version.

### Windows

1. Run the `.exe` (or `.msi`).
2. If SmartScreen shows "Windows protected your PC", click **More info** → **Run anyway**.
3. The launcher starts the setup wizard and then lives in the notification area (you may need
   to click the `^` arrow to see the icon).

## Using it

- **Use the launcher instead of the Obsidian shortcut.** Pin it to the taskbar / Dock or put it
  on the desktop. Starting it again while it runs just syncs and opens Obsidian (only one
  instance ever runs).
- **First run:** the wizard asks for the vault folder, an account and remote folder (validated
  step by step), the sync interval (default 5 minutes), then previews the initial two-way sync
  and runs it after you confirm.
- **One-time step in Obsidian:** the launcher opens the vault through
  `obsidian://open?path=…`, which only works for folders Obsidian already knows. If the
  launcher tells you the vault is not registered, open Obsidian once, choose **Open folder as
  vault** and pick the same folder. The launcher never edits Obsidian's own settings.
- **What is not synced:** `.obsidian/workspace.json`, `.obsidian/workspace-mobile.json`, the
  vault's `.trash/`, `.DS_Store` and `Thumbs.db`. You can add more patterns in Settings (this
  requires a guided resync).
- **Monitoring is per application, not per vault.** The launcher watches whether the Obsidian
  app runs. If you keep Obsidian open on another vault, periodic syncing continues, and the
  final sync happens when the Obsidian app quits.
- **Quit** from the tray: if Obsidian is open, one final sync runs first; a running sync gets up
  to 60 seconds to finish ("Finishing sync…").
- **Filenames:** names with `: * ? " < > |`, trailing dots/spaces, Windows reserved names
  (`CON`, `NUL`, …) or case-only differences are reported in the status window. They still sync
  (Windows sees look-alike characters), but you may want to rename them.

### Updates

The launcher checks GitHub for a newer release at start and once a day. When there is one, the
status window shows **Version X is available** with a **Download installer** button for your
system (and a notification). Quit the launcher from the tray, run the downloaded installer, and
start it again: settings, accounts and sync state are kept. Nothing is installed automatically.

## Accounts

You can store several accounts; exactly one is bound to the vault. Every account must pass a
5-step check (configuration, connection, folder access, quota, a real write test) before it can
be used. Failures show the cause, the raw error and suggested fixes, and are written to a
diagnostics log (**Logs** in the tray).

### Google Drive – user login (recommended)

1. In the wizard (or Settings → Accounts) choose **Google Drive – user login** and click
   **Log in with browser**.
2. Sign in with your Google account in the browser page that opens and allow access.
   Waiting times out after 5 minutes.
3. Enter the remote folder as a path under My Drive, for example `Obsidian/MyVault`. The
   launcher creates it.

Files use your own Drive / Google One storage.

The launcher asks only for the `drive.file` permission: it can see and change **only the files
it created itself**, never the rest of your Drive. Consequences:

- Keep the vault in its local folder the first time: the initial sync uploads it. A vault that
  was uploaded to Drive by another tool (e.g. Google Drive for desktop) is not visible to the
  launcher; download it locally first, then run the initial sync into a new remote folder.
- Every machine logs in with the same Google account and uses the same remote path.

Official releases include the project's own Google OAuth client, so there is nothing to
configure. If a build does not (the login form says so), create your own client as described
in [Maintainers → Google login](#google-login-oauth-client) and paste its ID and secret into the
login form.

### Google Drive – Service Account + Shared Drive (Google Workspace)

Service accounts created after 15 April 2025 have **no storage quota**: they cannot save files
into a personal "My Drive", even if the folder is shared with them (Google answers
`storageQuotaExceeded`). The launcher's write test catches this and says so. Use a Service
Account only with a **Shared Drive**:

1. In Google Cloud Console: create a project, enable the **Google Drive API**, create a
   **Service Account**, and under **Keys → Add key → JSON** download its key.
2. In Google Drive create a **Shared Drive** (Workspace accounts only) and a folder in it for
   the vault.
3. Share the Shared Drive (or the folder) with the Service Account's email
   (`…@….iam.gserviceaccount.com`) as **Content manager**. The launcher shows this email with a
   copy button.
4. In the launcher choose **Google Drive – Service Account**, pick the JSON key, paste the
   folder URL (`https://drive.google.com/drive/folders/<id>`) or ID and, optionally, the Shared
   Drive ID.

The key is copied into the launcher's config folder with user-only permissions, so you can
delete the downloaded file.

### Dropbox

Choose **Dropbox**, click **Log in with browser**, sign in to Dropbox in the browser page that
opens and allow access, then enter the folder path, e.g. `/Obsidian/MyVault` (the launcher
offers to create it). Your Dropbox password is never entered in the launcher.

### Where things are stored

| | macOS | Windows |
|---|---|---|
| Settings, rclone config, keys | `~/Library/Application Support/io.github.federicocunico.obsidian-gdrive-launcher/` | `%APPDATA%\io.github.federicocunico.obsidian-gdrive-launcher\` |
| Sync state and rclone workdir | same as above | `%APPDATA%\io.github.federicocunico.obsidian-gdrive-launcher\` |
| Logs | `~/Library/Logs/io.github.federicocunico.obsidian-gdrive-launcher/` | `%LOCALAPPDATA%\io.github.federicocunico.obsidian-gdrive-launcher\logs\` |

The launcher uses its own `rclone.conf` and never reads or changes your personal rclone setup.
Tokens and keys are never written to logs.

## Troubleshooting

- **Sync paused — action required:** open the tray status entry (or **Settings → Recovery**).
  Depending on the cause it offers *Preview/Run resync*, *Restore from remote*, *Confirm
  deletions* or *Log in again*.
- **Conflicts:** both versions are kept as `name.conflict1.md` and `name.conflict2.md` on both
  sides. Merge them in Obsidian and delete the extra copy.
- **Duplicate names on Google Drive:** Drive allows two files with the same name in one folder,
  which bisync cannot handle. Clean up with rclone's dedupe (the launcher never deduplicates
  on its own), for example `rclone dedupe --dedupe-mode interactive <remote>:<folder>`.
- **Port 53682 in use during login:** close other rclone logins and retry.

## Development

Prerequisites: [Rust](https://rustup.rs) (stable, ≥ 1.85), Node.js 22, and the
[Tauri v2 system prerequisites](https://v2.tauri.app/start/prerequisites/) for your OS.

```bash
npm ci
```

```bash
node scripts/fetch-rclone.mjs
```

Downloads the rclone version pinned in `rclone.version` for your machine, verifies it
against the official `SHA256SUMS` and installs it as `src-tauri/binaries/rclone-<triple>`
(git-ignored). Pass `--target <triple>` for another target.

```bash
npm run tauri dev
```

Tests and checks (the same as CI):

```bash
cd src-tauri && cargo fmt --check && cargo clippy --all-targets --features integration -- -D warnings && cargo test --features integration
```

```bash
npm run typecheck && npm run lint && npm test
```

`--features integration` runs real local-to-local `rclone bisync` scenarios (conflicts, safety
stop, resync, interrupted runs). Classifier tests use rclone output captured from the pinned
version in `src-tauri/tests/fixtures/rclone/`.

Layout: `src-tauri/src/` (Rust backend: `rclone/` runner and parsing, `sync/` coordinator and
classification, `accounts/` profiles, login and validation, `obsidian/` integration, `tray.rs`,
`update_check.rs`, `commands.rs`), `src/` (TypeScript UI), `scripts/`, `.github/workflows/`. The
design and specs are in `openspec/`.

## Maintainers: releases and secrets

Releases are built by `.github/workflows/release.yml` when a tag `v*` is pushed. It checks that
the tag matches the version in all three manifests, builds the Windows (`.msi`, `.exe`) and
macOS (two `.dmg`) installers, uploads them to a **draft** release, and publishes the release
only when every build succeeded. There is no update signing: the app only links to the new
installer on GitHub and the user runs it.

### Google login (OAuth client)

Browser login to Google Drive needs an OAuth client owned by the project. rclone's shared
Google client is being retired by rclone during 2026, so the launcher never uses it. One-time
setup (about 10 minutes, free):

1. Open [Google Cloud Console](https://console.cloud.google.com/), create a project (e.g.
   `obsidian-gdrive-launcher`).
2. **APIs & Services → Library**: enable **Google Drive API**.
3. **Google Auth Platform → Branding** (OAuth consent screen): app name, support email and
   developer contact. Audience: **External**.
4. **Google Auth Platform → Data access**: add the scope
   `https://www.googleapis.com/auth/drive.file` only. It is a *non-sensitive* scope, so the app
   needs no Google verification or security assessment.
5. **Google Auth Platform → Audience**: click **Publish app** so the status is **In
   production**. Do not leave it in *Testing*: in Testing, Google expires refresh tokens after 7
   days and only listed test users can log in.
6. **Google Auth Platform → Clients → Create client**: type **Desktop app**. Copy the client ID
   and client secret. Desktop clients use the loopback redirect (`http://127.0.0.1:53682/`)
   that rclone uses; nothing else to configure.
7. In GitHub open **Settings → Secrets and variables → Actions → Secrets** and add:
   - `OGL_GOOGLE_CLIENT_ID`: the client ID
   - `OGL_GOOGLE_CLIENT_SECRET`: the client secret

The next release embeds them. Google treats the secret of a desktop client as not
confidential (it ships inside every installed app); keeping it in GitHub secrets just keeps it
out of the repository. If the secrets are missing, the release still builds, the `verify` job
prints a warning, and Google login asks users for their own client.

### Dropbox login (optional own app)

Without configuration the launcher uses rclone's Dropbox app, which uses Dropbox's current
model (scoped access, short-lived tokens with offline refresh). To use your own app instead:
create a **Scoped access** app at [dropbox.com/developers/apps](https://www.dropbox.com/developers/apps)
with **Full Dropbox** access, enable the permissions rclone requests (`files.metadata.write`,
`files.content.write`, `files.content.read`, `sharing.write`, `account_info.read`), add the
redirect URI
`http://localhost:53682/`, apply for production when you need more than 500 users, then add the
secrets `OGL_DROPBOX_APP_KEY` and `OGL_DROPBOX_APP_SECRET`.

### Cutting a release

1. Bump the version in **all three** files to the same value: `package.json`,
   `src-tauri/Cargo.toml` and `src-tauri/tauri.conf.json`. Run `cargo check` in `src-tauri` so
   `Cargo.lock` follows, and commit.
2. Tag and push:

   ```bash
   git tag v0.1.0 && git push origin v0.1.0
   ```

3. Watch **Actions → Release**. When it finishes, the release contains the installers. Tags
   with a `-` (e.g. `v0.2.0-rc.1`) are published as pre-releases, which the in-app update
   banner ignores.

A mismatched tag fails the `verify` job before anything is built. Installed launchers show the
new version within a day (or at next start).

### Bumping rclone

1. Change `rclone.version` and run `node scripts/fetch-rclone.mjs --force`.
2. Re-record the fixtures in `src-tauri/tests/fixtures/rclone/` with the new version (see the
   README there) and run the full test suite: log messages are not a stable API.
