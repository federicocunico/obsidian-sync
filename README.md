# Obsidian GDrive Launcher

A small desktop launcher (Windows 10/11 x64, macOS Apple Silicon and Intel) that replaces your
Obsidian shortcut. It:

1. checks for a signed update,
2. pulls the latest vault from Google Drive or Dropbox **before** Obsidian opens,
3. opens Obsidian on the vault,
4. keeps syncing every few minutes while Obsidian runs, and pushes the final changes when you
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

Later updates are installed by the launcher itself and do not need this step again.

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

## Accounts

You can store several accounts; exactly one is bound to the vault. Every account must pass a
5-step check (configuration, connection, folder access, quota, a real write test) before it can
be used. Failures show the cause, the raw error and suggested fixes, and are written to a
diagnostics log (**Logs** in the tray).

### Google Drive – user login (recommended for personal Gmail / Google One)

1. In the wizard (or Settings → Accounts) choose **Google Drive – user login** and click
   **Log in with browser**.
2. Approve access in the browser page that opens. Waiting times out after 5 minutes.
3. Enter the remote folder: a folder URL/ID, or a path under My Drive such as
   `Obsidian/MyVault` (the launcher offers to create a missing path).

Files are stored with your own Drive quota.

**Own OAuth client (advanced, recommended):** by default rclone's shared Google client is used.
It is rate-limited, and rclone announces that it will be retired during 2026. To use your own:
in [Google Cloud Console](https://console.cloud.google.com/) create a project, enable the
**Google Drive API**, configure the OAuth consent screen (External, add yourself as a test
user), then create **OAuth client ID → Desktop app**. Paste the client ID and secret under
**Advanced: use your own OAuth client** when adding the account. See also
[rclone: making your own client ID](https://rclone.org/drive/#making-your-own-client-id).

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

Choose **Dropbox**, click **Log in with browser**, approve access, and enter the folder path,
e.g. `/Obsidian/MyVault` (the launcher offers to create it).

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
`updater.rs`, `commands.rs`), `src/` (TypeScript UI), `scripts/`, `.github/workflows/`. The
design and specs are in `openspec/`.

## Maintainers: releases and secrets

Releases are built by `.github/workflows/release.yml` when a tag `v*` is pushed. It checks that
the tag matches the version in all three manifests and that the signing key is configured,
builds the Windows (`.msi`, `.exe`) and macOS (two `.dmg`) installers with signed updater
bundles, uploads them to a **draft** release with a merged `latest.json`, and publishes the
release only when every build succeeded.

### One-time setup: updater signing key

The app only installs updates signed with this key. Generate it **on your machine** (never
commit the private key):

```bash
npm ci && npx tauri signer generate -w ~/.tauri/obsidian-gdrive-launcher.key
```

Choose a password when asked. This creates `~/.tauri/obsidian-gdrive-launcher.key` (private)
and `~/.tauri/obsidian-gdrive-launcher.key.pub` (public). Keep a backup of the private key and
its password: if you lose them, installed apps can no longer be updated.

Then in GitHub open **Settings → Secrets and variables → Actions**:

1. **Secrets** tab → **New repository secret**:
   - `TAURI_SIGNING_PRIVATE_KEY`: the full content of `~/.tauri/obsidian-gdrive-launcher.key`
   - `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`: the password you chose
2. **Variables** tab → **New repository variable**:
   - `TAURI_UPDATER_PUBKEY`: the full content of `~/.tauri/obsidian-gdrive-launcher.key.pub`

   Alternatively commit the public key in `src-tauri/tauri.conf.json` under
   `plugins.updater.pubkey` (it is public); a committed key takes precedence over the variable.

`GITHUB_TOKEN` is provided automatically; no other secret is needed. Builds are not
code-signed or notarized (see [Install](#install)).

### Cutting a release

1. Bump the version in **all three** files to the same value: `package.json`,
   `src-tauri/Cargo.toml` and `src-tauri/tauri.conf.json`. Run `cargo check` in `src-tauri` so
   `Cargo.lock` follows, and commit.
2. Tag and push:

   ```bash
   git tag v0.1.0 && git push origin v0.1.0
   ```

3. Watch **Actions → Release**. When it finishes, the release contains the installers,
   `*.sig` updater signatures and `latest.json` with `windows-x86_64`, `darwin-aarch64` and
   `darwin-x86_64`. Tags with a `-` (e.g. `v0.2.0-rc.1`) are published as pre-releases, which
   the in-app updater ignores.

A mismatched tag or a missing secret fails the `verify` job before anything is built. To roll
back, publish a higher version; the updater never downgrades.

### Bumping rclone

1. Change `rclone.version` and run `node scripts/fetch-rclone.mjs --force`.
2. Re-record the fixtures in `src-tauri/tests/fixtures/rclone/` with the new version (see the
   README there) and run the full test suite: log messages are not a stable API.
