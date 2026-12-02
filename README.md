# Obsidian Manager

**Unofficial — not affiliated with Obsidian.** Obsidian Manager is an independent, open-source
companion app for [Obsidian](https://obsidian.md). Obsidian is a trademark of Dynalist Inc.

Obsidian Manager keeps your Obsidian vaults in **your own cloud** — Dropbox, OneDrive, Google
Drive or MEGA — and opens them in Obsidian, synced. It runs on Windows 10/11 (x64) and macOS
on Apple Silicon (M1 and later). Intel Macs are not supported.

- **Connect an account** with one click and your browser (Dropbox, OneDrive), or with the
  advanced options (Google Drive, MEGA).
- **Browse the vault folder** of each account (default `/Obsidian`): open an existing vault,
  create a new one, or turn a folder into a vault.
- **Open in Obsidian:** the vault is downloaded to a local folder (default
  `Documents/Obsidian/<vault name>`), then Obsidian opens on it.
- **Keep it synced:** before Obsidian opens, every few minutes while it runs, once more when you
  quit it, and every few minutes while it is closed (5 by default). Each vault has its own two
  intervals (Obsidian open, Obsidian closed) and excluded files.
- **Drop files onto a vault** (any size up to the provider's limit) to copy them in; they upload
  with the next sync.

All syncing is done by a bundled, pinned [rclone](https://rclone.org) (`rclone bisync`). Edits
made on two machines are never overwritten silently: both versions are kept as
`note.conflict1.md` / `note.conflict2.md`. A mass deletion (more than half the files of a vault)
stops that vault's sync and asks you what to do; your other vaults keep syncing.

The app lives in the system tray (Windows notification area, macOS menu bar). Its menu shows the
overall status, one submenu per vault (status, **Open in Obsidian**, **Sync now**), **Sync
all**, **Open Obsidian Manager**, **Logs** and **Quit**.

- [Install](#install)
- [Upgrading from Obsidian GDrive Launcher 0.1](#upgrading-from-obsidian-gdrive-launcher-01)
- [Using it](#using-it)
- [Accounts](#accounts)
- [Privacy](#privacy)
- [Troubleshooting](#troubleshooting)
- [Development](#development)
- [Maintainers: releases](#maintainers-releases)

## Install

Download the installer for your system from the
[latest release](https://github.com/federicocunico/obsidian-sync/releases/latest):

- **Windows 10/11 (x64):** `…_x64-setup.exe` (NSIS) or `…_x64_en-US.msi`
- **macOS Apple Silicon (M1 and later):** `…_aarch64.dmg`

There is no build for Intel Macs.

The installers are **not code-signed**, so the system warns on first launch.

### macOS

1. Open the `.dmg` and drag **Obsidian Manager** to **Applications**.
2. If macOS says the app "is damaged" or "from an unidentified developer", run once in
   Terminal:

   ```bash
   xattr -cr "/Applications/Obsidian Manager.app"
   ```

3. Open the app. It shows the welcome screen, then lives in the menu bar (no Dock icon).

Repeat the `xattr` step after installing a new version.

### Windows

1. Run the `.exe` (or `.msi`).
2. If SmartScreen shows "Windows protected your PC", click **More info** → **Run anyway**.
3. The app shows the welcome screen and then lives in the notification area (you may need to
   click the `^` arrow to see the icon).

## Upgrading from Obsidian GDrive Launcher 0.1

Version 0.2 is the same project under a new name. On its first start, Obsidian Manager imports
the 0.1 settings: your account, your vault (as the first vault of the library), its sync
interval, exclusions and sync state. The next sync continues where 0.1 left off, **without a
resync**. The old files are only read, never changed. Once Obsidian Manager works, you can
uninstall Obsidian GDrive Launcher.

## Using it

- **Use Obsidian Manager instead of the Obsidian shortcut.** Pin it to the taskbar or Dock.
  Starting it syncs your last used vault and opens Obsidian on it; your other vaults are synced
  in the background. Starting it again while Obsidian runs shows the vault library.
- **First run:** connect an account, then the vault browser shows the account's vault folder.
  Pick a vault and click **Open**, or click **New vault**. Obsidian Manager proposes a local
  folder, shows what will be downloaded or uploaded, and runs the first sync after you confirm.
- **The vault folder:** each account has one (default `/Obsidian`, created if missing, can be
  changed with **Change vault folder…**). Obsidian Manager lists and changes only that folder and
  what is inside it, never the rest of your cloud.
- **Vaults:** a folder that contains `.obsidian/` is a vault. **Create vault here** turns a plain
  folder into a vault and keeps its files. **Remove from library** only stops syncing: the files
  stay on your computer and in the cloud.
- **New vaults in Obsidian:** Obsidian Manager opens a vault through
  `obsidian://open?path=…`, which works only for folders Obsidian already knows. When Obsidian
  is closed, the app adds the vault to Obsidian's vault list (`obsidian.json`, previous copy
  kept as `obsidian.json.bak`). When Obsidian is running it cannot do that: quit Obsidian and
  choose **Open in Obsidian** again, or in Obsidian choose **Open folder as vault** and pick the
  same folder.
- **What is not synced:** `.obsidian/workspace.json`, `.obsidian/workspace-mobile.json`, the
  vault's `.trash/`, `.DS_Store` and `Thumbs.db`. Add more patterns in the vault's settings
  (this asks for a quick resync of that vault).
- **Large files:** any size up to the provider's limit — Dropbox 2 TB, OneDrive 250 GB, Google
  Drive 5 TB, MEGA no limit. A file over the limit is skipped and listed in the vault's
  warnings; the rest of the vault syncs normally.
- **Final syncs follow what Obsidian had open.** Obsidian Manager checks every 2 seconds whether
  the Obsidian app runs, and reads which vaults it has open from `obsidian.json`. While it runs,
  every vault syncs on its own interval. Closing one vault's window gives that vault a final sync
  (when Obsidian records the close); quitting Obsidian gives a final sync, within a few seconds,
  to the vaults that were open in that session (to every vault when the open ones are unknown).
- **Quit** from the tray: if Obsidian is open, final syncs run first; a running sync gets up to
  60 seconds to finish ("Finishing sync…").
- **Filenames:** names with `: * ? " < > |`, trailing dots or spaces, Windows reserved names
  (`CON`, `NUL`, …) or case-only differences are reported in the vault's warnings. They still
  sync (Windows sees look-alike characters), but you may want to rename them.

### Updates

Obsidian Manager checks GitHub for a newer release at start and once a day. When there is one,
the app shows **Version X is available** with a **Download installer** button for your system
(and a notification). Quit the app from the tray, run the downloaded installer, and start it
again: settings, accounts and sync state are kept. Nothing is installed automatically.

## Accounts

You can connect several accounts, and open several vaults from each. Every account passes a
step-by-step check against its vault folder (configuration, connection, folder access, quota,
a real write test). Failures show the cause, the raw error and suggested fixes, and are written
to a diagnostics log (**Activity & logs**). An account that vaults still use cannot be
disconnected: the app names those vaults.

### Dropbox and OneDrive (recommended)

Click **Dropbox** or **OneDrive**, sign in in the browser page that opens and allow access.
Nothing else to set up: no key, ID or secret. Your password is never entered in Obsidian
Manager. Waiting for the browser times out after 5 minutes.

- **OneDrive** works with **personal** Microsoft accounts (Outlook, Hotmail, Live, Microsoft 365
  Personal or Family). Work or school accounts are not supported yet; the app says so.
- **Dropbox** uses the full Dropbox, limited by Obsidian Manager to the vault folder (default
  `/Obsidian`).

### Google Drive (advanced)

Google login uses **your own** Google OAuth client: nothing is shared between users and no
secret is built into the app. You create it once (about 10 minutes, free), then log in with the
browser like any other app.

**Create your OAuth client (once):**

1. Open [Google Cloud Console](https://console.cloud.google.com/) with your Google account and
   create a project (any name, e.g. `obsidian-manager`).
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

**Log in:** on the welcome screen (or **Accounts → Connect an account**) open **More providers
→ Google Drive → Set up**, paste the client ID and secret, and click **Log in with browser**.

The app asks only for `drive.file`: it can see and change **only the files it created itself**,
never the rest of your Drive. So a vault uploaded to Drive by another tool (e.g. Google Drive for
desktop) is not visible: keep it in a local folder and create a new vault from it, or use
Dropbox or OneDrive. Every machine logs in with the same Google account.

Why not a ready-made client: rclone's shared Google client is being retired during 2026, and a
client shared by all users would mean a secret built into the app.

### Google Drive – Service Account + Shared Drive (Google Workspace)

For teams. Service accounts created after 15 April 2025 have **no storage quota**: they cannot
save files into a personal "My Drive", even if the folder is shared with them. Use a Service
Account only with a **Shared Drive**:

1. In Google Cloud Console: create a project, enable the **Google Drive API**, create a
   **Service Account**, and under **Keys → Add key → JSON** download its key.
2. In Google Drive create a **Shared Drive** (Workspace accounts only) and a folder in it for
   your vaults.
3. Share the Shared Drive (or the folder) with the Service Account's email
   (`…@….iam.gserviceaccount.com`) as **Content manager**.
4. In Obsidian Manager open **Google Drive → Set up → Use a Service Account key**, pick the JSON
   key and paste the folder URL (`https://drive.google.com/drive/folders/<id>`) or ID. That
   folder becomes the account's vault folder.

The key is copied into the app's config folder with user-only permissions, so you can delete the
downloaded file.

### MEGA (experimental)

Enter your MEGA email and password. The password is stored only on your computer (obscured, in a
file readable only by you) and is never written to logs. **An account with two-step
verification cannot sync unattended:** background syncs fail with a message that says so. Turn
two-step verification off for that account, or use Dropbox or OneDrive.

### Where things are stored

- **Settings, rclone config, keys:** macOS
  `~/Library/Application Support/io.github.federicocunico.obsidian-manager/`, Windows
  `%APPDATA%\io.github.federicocunico.obsidian-manager\`
- **Sync state per vault and rclone workdirs:** same folder, under `vaults/`
- **Logs:** macOS `~/Library/Logs/io.github.federicocunico.obsidian-manager/`, Windows
  `%LOCALAPPDATA%\io.github.federicocunico.obsidian-manager\logs\`

Obsidian Manager uses its own `rclone.conf` and never reads or changes your personal rclone
setup. Tokens, keys and passwords are never written to logs.

## Privacy

Obsidian Manager collects no data. Logins stay on your computer, and files go straight from your
computer to your cloud provider. See [PRIVACY.md](PRIVACY.md).

## Troubleshooting

- **A vault card says "Needs attention":** click **Review**. Depending on the cause the vault
  page offers *Preview resync*, *Restore*, *Confirm deletions* or *Log in again*. Only that
  vault is paused.
- **Conflicts:** both versions are kept as `name.conflict1.md` and `name.conflict2.md` on both
  sides. Merge them in Obsidian and delete the extra copy.
- **Duplicate names on Google Drive:** Drive allows two files with the same name in one folder,
  which bisync cannot handle. Clean up with rclone's dedupe (the app never deduplicates on its
  own), for example `rclone dedupe --dedupe-mode interactive <remote>:<folder>`.
- **Port 53682 in use during login:** close other logins (or rclone) and retry.

## Development

Prerequisites: [Rust](https://rustup.rs) (stable, ≥ 1.85), Node.js 22, and the
[Tauri v2 system prerequisites](https://v2.tauri.app/start/prerequisites/) for your OS.

The `Makefile` wraps the steps below (`make help` lists them): `make dev`, `make build` (app
for this machine, no installer), `make installer` (`.dmg` on macOS, `.exe`/`.msi` on Windows,
copied to `installers/`, git-ignored; local builds take the version of the latest `v*` tag), `make check` (the CI checks), and for GitHub
`make ci-status`, `make ci-watch`, `make ci-logs`, `make release-status` and
`make release VERSION=X.Y.Z`. On Windows run `make` from Git Bash.

```bash
npm ci
```

```bash
node scripts/fetch-rclone.mjs
```

Downloads the rclone version pinned in `rclone.version` for your machine, verifies it against
the official `SHA256SUMS` and installs it as `src-tauri/binaries/rclone-<triple>` (git-ignored).
Pass `--target <triple>` for another target.

```bash
npm run tauri dev
```

Without `ONEDRIVE_CLIENT_ID` in the build environment, OneDrive is not offered.

Tests and checks (the same as CI):

```bash
cd src-tauri && cargo fmt --check && cargo clippy --all-targets --features integration -- -D warnings && cargo test --features integration
```

```bash
npm run typecheck && npm run lint && npm test
```

`--features integration` runs real local-to-local `rclone bisync` scenarios: conflicts, safety
stop, resync, interrupted runs, two vaults on one remote, the vault browser, dropped files and
the import from 0.1. Classifier tests use rclone output captured from the pinned version in
`src-tauri/tests/fixtures/rclone/`.

End-to-end runs without a cloud account: in debug builds, `OM_E2E_REMOTE_ROOT=<folder>` turns
every account into an rclone alias onto that local folder.

Layout: `src-tauri/src/` (Rust backend: `rclone/` runner and parsing, `sync/` coordinator and
classification, `accounts/` profiles, logins and validation, `library.rs` vault rules,
`obsidian/` integration, `tray.rs`, `update_check.rs`, `commands.rs`), `src/` (TypeScript UI),
`scripts/`, `.github/workflows/`. The design and specs are in `openspec/`.

## Maintainers: releases

Releases are built by `.github/workflows/release.yml` when a tag `v*` is pushed. It takes the
version from the tag, builds the Windows (`.msi`, `.exe`) and macOS
Apple Silicon (`.dmg`) installers, uploads them to a **draft** release, and publishes the release only when
every build succeeded. No repository secret is needed (only the automatic `GITHUB_TOKEN`): the
app contains no OAuth secret and no update-signing key.

### App registrations (Dropbox and Microsoft)

Dropbox and OneDrive login use the project's own app registrations. They contain **no secret**:
the app uses OAuth with PKCE and a loopback redirect, and only the public app/client ID is
compiled in. The Dropbox app key is built in (`src-tauri/src/accounts/public_apps.rs`); the
release workflow can override it, and enables OneDrive, through **repository variables**
(Settings → Secrets and variables → Actions → **Variables**): `DROPBOX_APP_KEY` and
`ONEDRIVE_CLIENT_ID`. OneDrive is implemented but not offered while `ONEDRIVE_CLIENT_ID` is
unset. One-time setup, free:

**Dropbox**

1. Open [dropbox.com/developers/apps/create](https://www.dropbox.com/developers/apps/create).
2. **Scoped access**, access type **Full Dropbox**, name `Obsidian Manager` (the name cannot
   contain "Dropbox" and cannot be changed after production approval).
3. **Settings**: under **OAuth 2 → Redirect URIs** add exactly `http://localhost:53682/`. If the
   page shows **Allow public clients (Implicit Grant & PKCE)**, set it to **Allow**.
4. **Permissions**: enable `files.metadata.read`, `files.metadata.write`, `files.content.read`,
   `files.content.write` and `account_info.read`, then **Submit**.
5. Copy the **App key** (not the secret) into `DROPBOX_APP_KEY` in `public_apps.rs` (or the
   repository variable of the same name). Check it with
   `OM_DROPBOX_PROBE_KEY=<app key> cargo test --test dropbox_probe` (no account needed).
6. The app starts in *development* status (up to 500 users). When the dashboard shows about 40
   linked users, click **Apply for production** (it asks for the privacy policy URL: this
   repository's `PRIVACY.md`): after 50 users Dropbox gives two weeks before it blocks new
   logins until approval.

To try a registration before a release, build locally with the ID in the environment, e.g.
`DROPBOX_APP_KEY=… ONEDRIVE_CLIENT_ID=… npm run tauri dev`.

**Microsoft (OneDrive, personal accounts)**

Since June 2024 Microsoft registers apps only inside a directory (an Entra ID tenant); a
personal Microsoft account alone is not enough. If you have none, create a free Azure account
at [azure.microsoft.com/free](https://azure.microsoft.com/free) with your personal account: it
creates a "Default Directory". Microsoft may ask for a card to verify identity; registering an
app is free and does not need a paid subscription.

1. Open [App registrations](https://entra.microsoft.com/#view/Microsoft_AAD_RegisteredApps/ApplicationsListBlade)
   in the Microsoft Entra admin center (or the same page in the
   [Azure portal](https://portal.azure.com/#view/Microsoft_AAD_RegisteredApps/ApplicationsListBlade))
   → **New registration**.
2. Name `Obsidian Manager`; supported account types **Personal Microsoft accounts only**;
   redirect URI platform **Public client/native (mobile & desktop)** with
   `http://localhost:53682/` (exactly what the app sends).
3. Create **no** client secret. Leave **Authentication → Allow public client flows** at its
   default; if a login fails with `AADSTS7000218`, set it to **Yes**.
4. **API permissions → Add a permission → Microsoft Graph → Delegated**: `Files.ReadWrite`,
   `User.Read`, `offline_access`. No admin consent is needed: each user consents at login.
5. **Branding & properties**: privacy statement URL → this repository's `PRIVACY.md`.
6. Copy the **Application (client) ID** from **Overview** into the repository variable
   `ONEDRIVE_CLIENT_ID`.

Keep both developer accounts protected with two-step verification: whoever controls them can
change the apps' redirect URIs.

### Cutting a release

Push a tag; nothing else is needed:

```bash
git tag v0.3.0 && git push origin v0.3.0
```

The workflow writes the tag's version into `package.json`, `src-tauri/Cargo.toml` and
`src-tauri/tauri.conf.json` before building (`scripts/stamp-version.mjs`), so the files in the
repository do not have to be bumped first. Tags must be `vX.Y.Z`, or `vX.Y.Z-N` for a
pre-release (published as a pre-release, which the in-app update banner ignores); other tags
fail before anything is built. Watch **Actions → Release**: the release is published when the
Windows build has succeeded and the macOS build has either succeeded or never got a runner.
GitHub's Apple Silicon runners are often unavailable: the release then goes out without the
macOS installer, with a note in its text (re-run the macOS job and upload its `.dmg`, or cut the
next release, to add it). A macOS build that ran and failed blocks the release. In CI the macOS
tests are in the separate, best-effort **CI macOS** workflow (cancelled, not failed, when no
runner is available within 10 minutes); **CI** (Windows) is the required check. Repository
rules: `AGENTS.md`. Installed apps show
the new version within a day, or at next start.

Bumping the files in the repository as well is optional; it keeps the version shown by
`npm run tauri dev` current.

### Bumping rclone

1. Change `rclone.version` and run `node scripts/fetch-rclone.mjs --force`.
2. Re-record the fixtures in `src-tauri/tests/fixtures/rclone/` with the new version (see the
   README there) and run the full test suite: log messages are not a stable API.
