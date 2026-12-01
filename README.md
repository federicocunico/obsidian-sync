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
- [Maintainers: releases](#maintainers-releases)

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

Google login uses **your own** Google OAuth client: nothing is shared between users and no
secret is built into the app. You create it once (about 10 minutes, free), then log in with the
browser like any other app.

**Create your OAuth client (once):**

1. Open [Google Cloud Console](https://console.cloud.google.com/) with your Google account and
   create a project (any name, e.g. `obsidian-launcher`).
2. **APIs & Services → Library**: enable **Google Drive API**.
3. **Google Auth Platform → Branding** (OAuth consent screen): app name, your email as support
   and developer contact. Audience: **External**.
4. **Google Auth Platform → Data access**: add only the scope
   `https://www.googleapis.com/auth/drive.file`. It is a non-sensitive scope, so Google requires
   no verification.
5. **Google Auth Platform → Audience**: click **Publish app** so the status is **In
   production**. Do not leave it in *Testing*: in Testing, Google expires the login after 7
   days.
6. **Google Auth Platform → Clients → Create client**, type **Desktop app**. Copy the **client
   ID** and **client secret**.

**Log in:**

1. In the wizard (or Settings → Accounts) choose **Google Drive – user login**, paste the client
   ID and secret, and click **Log in with browser**.
2. Sign in with your Google account in the page that opens and allow access. Waiting times out
   after 5 minutes.
3. Enter the remote folder as a path under My Drive, for example `Obsidian/MyVault`. The
   launcher creates it.

Files use your own Drive / Google One storage. The client ID and secret are stored only on your
computer, in the launcher's config folder with user-only permissions; use the same client on
all your machines.

The launcher asks only for `drive.file`: it can see and change **only the files it created
itself**, never the rest of your Drive. So:

- Keep the vault in its local folder the first time: the initial sync uploads it. A vault that
  was uploaded to Drive by another tool (e.g. Google Drive for desktop) is not visible to the
  launcher; download it locally first, then run the initial sync into a new remote folder.
- Every machine logs in with the same Google account and uses the same remote path.

Why not a ready-made client: rclone's shared Google client is being retired by rclone during
2026, and a client shared by all users would mean a secret built into the app. With your own
client nothing depends on a third party.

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

Choose **Dropbox**, click **Log in with browser**, sign in to Dropbox in the page that opens and
allow access, then enter the folder path, e.g. `/Obsidian/MyVault` (the launcher offers to
create it). Your Dropbox password is never entered in the launcher.

By default the login uses rclone's Dropbox app, which follows Dropbox's current model (scoped
access, short-lived tokens with offline refresh). To use **your own** Dropbox app instead:
create a **Scoped access** app with **Full Dropbox** access at
[dropbox.com/developers/apps](https://www.dropbox.com/developers/apps), enable the permissions
`files.metadata.write`, `files.content.write`, `files.content.read`, `sharing.write` and
`account_info.read`, add the redirect URI `http://localhost:53682/`, and paste its app key and
secret under **Advanced: use your own Dropbox app** when logging in.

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

## Maintainers: releases

Releases are built by `.github/workflows/release.yml` when a tag `v*` is pushed. It checks that
the tag matches the version in all three manifests, builds the Windows (`.msi`, `.exe`) and
macOS (two `.dmg`) installers, uploads them to a **draft** release, and publishes the release
only when every build succeeded. No repository secret is needed (only the automatic
`GITHUB_TOKEN`): the app contains no OAuth secret and no update-signing key.

### App registrations (Dropbox and Microsoft)

Dropbox and OneDrive login need the project's own app registrations. They contain **no secret**:
the app uses OAuth with PKCE and a loopback redirect, and only the public app/client ID is
compiled into the app (`src-tauri/src/accounts/public_apps.rs`). One-time setup, free:

**Dropbox**

1. Open [dropbox.com/developers/apps](https://www.dropbox.com/developers/apps) → **Create app**.
2. **Scoped access**, access type **Full Dropbox**, name `Obsidian Manager` (the name cannot
   contain "Dropbox" and cannot be changed after production approval).
3. **Settings**: add the redirect URI `http://localhost:53682/`. Leave "Allow public clients
   (Implicit Grant & PKCE)" enabled. Set the privacy policy URL to this repository's
   `PRIVACY.md`.
4. **Permissions**: enable `files.metadata.read`, `files.metadata.write`, `files.content.read`,
   `files.content.write` and `account_info.read`, then **Submit**.
5. Copy the **App key** (not the secret) into `DROPBOX_APP_KEY` in `public_apps.rs`.
6. The app starts in *development* status (up to 500 users). When the dashboard shows about 40
   linked users, click **Apply for production**: after 50 users Dropbox gives two weeks before it
   blocks new logins until approval.

**Microsoft (OneDrive, personal accounts)**

1. Open [entra.microsoft.com](https://entra.microsoft.com) → **App registrations** → **New
   registration**. If you have no directory yet, create a free one when prompted.
2. Name `Obsidian Manager`; supported account types **Personal Microsoft accounts only**;
   redirect URI platform **Public client/native (mobile & desktop)** with `http://localhost`.
3. **Authentication**: set **Allow public client flows** to **Yes**. Create no client secret.
4. **API permissions**: Microsoft Graph delegated `Files.ReadWrite`, `User.Read`,
   `offline_access`.
5. **Branding & properties**: privacy statement URL → this repository's `PRIVACY.md`.
6. Copy the **Application (client) ID** into `ONEDRIVE_CLIENT_ID` in `public_apps.rs`.

Keep both developer accounts protected with two-step verification: whoever controls them can
change the apps' redirect URIs.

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
