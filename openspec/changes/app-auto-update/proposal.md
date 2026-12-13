# Proposal

## Why

Obsidian Manager already notices new releases, but updating is still manual: the banner opens
the installer in the browser, and the user must quit the app from the tray, find the download,
run it and start the app again. Many users stay on old versions with known sync fixes. The
sibling project photo-cat already solves this with an in-app, verified download and a one-click
install. The user now wants the same here.

This change **supersedes** the project rule "Updates: no automatic install; the app checks
GitHub Releases and shows a banner" (in `openspec/config.yaml` context and in the `updater-ci`
Purpose, "the launcher never installs updates on its own"). The app will now download the update
itself and install it on the user's confirmation. Nothing is installed without a click.

## What Changes

- **Background download of the update**, modelled on photo-cat's `app-updates`:
  - when a newer release is found, the app downloads the installer for this computer into its
    data folder;
  - progress is visible (percentage and MB) in the update banner;
  - the download resumes after a dropped connection and can be cancelled;
  - the file is verified against the SHA-256 published with the release before it is usable;
    a file that does not match is deleted and never run.
- **Automatic by default**: the download starts by itself (the installers are about 30 MB).
  A new setting, "Download updates automatically" (on by default), turns this off; the banner
  then offers a "Download" button, as photo-cat does.
- **"Check for updates" on demand** in Settings, with the result explained (up to date, newer
  version, or why the check failed). Automatic checks stay silent on errors.
- **Install on confirmation**: when the download is verified, the banner says "Version X is
  ready" with "Restart to update" and "Later", and one system notification is shown.
  "Restart to update" follows the normal Quit flow (running syncs finish, final sync when
  Obsidian is open), then:
  - **Windows**: starts the downloaded installer matching how the app was installed (NSIS
    `-setup.exe` for the default per-user install, `.msi` for an MSI install). The app exits
    and the installer starts it again when done.
  - **macOS (Apple Silicon)**: opens the downloaded, verified `.dmg` and quits, so the user drags
    the new version onto the old one. Deliberate difference from photo-cat, which only opens the
    release page on macOS.
- **The banner can be dismissed** for the session; a manual check shows it again.
- **Cleanup**: installers and partial downloads of the installed or older versions are deleted
  at startup.
- **Release workflow publishes checksums**: every installer in a GitHub Release gets a
  `<asset>.sha256` file. The release is still published without the macOS build when no macOS
  runner was available (AGENTS.md); it is never published with an installer that lacks its
  checksum.
- No updater signing key, no `latest.json` and no `tauri-plugin-updater`: like photo-cat, trust
  rests on HTTPS downloads limited to this repository's GitHub releases plus the published
  SHA-256. The release still needs no secrets.

## Capabilities

### New Capabilities

None. The update behavior belongs to the existing `updater-ci` capability.

### Modified Capabilities

`updater-ci` is introduced by the in-flight change `obsidian-gdrive-launcher`, and its release
pipeline requirement is modified by the in-flight change `obsidian-manager-multicloud`. Both
must be archived before this one.

- `updater-ci`:
  - "New version notification": the banner reflects the download and install state; dismissible;
    one notification when an update is ready.
  - "Release pipeline on version tag": checksums for every installer; publication without the
    macOS build when no runner was available.
  - New requirements: background download with verification, installing a downloaded update,
    update preferences and manual check, cleanup of downloaded installers.

## Impact

- **Backend** (`src-tauri/src`):
  - `update_check.rs` grows into the update module: checksum lookup, verified and resumable
    download, install-kind detection, launching the installer, cleanup.
  - New commands: `check_update`, `download_update`, `cancel_update_download`,
    `install_update`, `set_update_prefs`. `open_update` stays, for the release notes.
  - Events: `update://progress`, `update://ready`, `update://failed`.
  - Registration in `build.rs` and `permissions/app-commands.toml`.
  - `startup_flow.rs`: daily check, auto-download and quit-then-install.
  - Config: `updates.auto_download` in `config.json`.
  - No new crates: `reqwest`, `sha2` and `hex` are already dependencies.
- **Frontend** (`src/`): banner states (available, downloading, ready, failed) in Library and
  Settings, the setting and "Check for updates" in Settings, API, types, strings.
- **CI** (`.github/workflows/release.yml`): the publish job writes and uploads `.sha256` files and
  checks that every installer has one before publishing.
- **Docs**: README update section (by a later task: README is being edited by another change).
- **Platforms**: Windows x64 and macOS Apple Silicon only. No Intel macOS build or runner.
- **Network and privacy**: the same request to the GitHub releases API, plus the downloads from
  this repository's releases. No user data is sent.
