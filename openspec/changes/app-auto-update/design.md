# Design

## Context

See proposal.md for the motivation. Current state:

- **`src-tauri/src/update_check.rs`** already covers the check:
  - asks `releases/latest` of `federicocunico/obsidian-sync` (10 s timeout);
  - compares versions (`X.Y.Z` and `X.Y.Z-N`; drafts and pre-releases ignored);
  - picks the installer asset per OS/arch (`-setup.exe`, then `.msi`, `_aarch64.dmg`);
  - only allows `https://github.com/federicocunico/obsidian-sync/releases/` links.
- **`startup_flow::spawn_update_checks`** runs the check at boot and every 24 h. It shows one
  notification per version, stores `AppCore.update_available` and emits `update://available`.
- **UI**: the banner in `src/views/library.ts` and `src/views/appsettings.ts` calls `open_update`,
  which opens the installer URL in the browser. `S.update.howto` tells the user to quit from the
  tray and run the installer.
- **Quit**: `startup_flow::quit` follows the tray-ui "Quit semantics". It waits ≤ 60 s for a
  running rclone bisync (graceful stop 35 s before the budget ends, then kill), runs a final sync
  when Obsidian is open, cancels OAuth, then calls `app.exit(0)`.
- **Release** (`.github/workflows/release.yml`):
  - `tauri-action` builds a draft release on `windows-latest` and `macos-latest` (arm64), with
    `includeUpdaterJson: false`;
  - the `publish` job publishes the draft when Windows succeeded and macOS succeeded or never
    got a runner, and adds a note when macOS is missing;
  - no `.sha256` files are published today.
- **Installers**:
  - Windows NSIS defaults to a per-user install in `%LOCALAPPDATA%\Obsidian Manager`, with
    `uninstall.exe` next to the app exe;
  - the WiX `.msi` installs per machine under Program Files;
  - macOS ships a `.dmg` with an ad-hoc signed, non-notarized app;
  - GitHub renames asset spaces to dots: `Obsidian.Manager_0.3.0_x64-setup.exe`.
- **Dependencies**: `reqwest` 0.13 (rustls, async), `sha2`, `hex`, `tokio`, and
  `tauri-plugin-opener` are already in `Cargo.toml`.
- **photo-cat's `app-updates`** (`app/src-tauri/src/updates.rs`, archived change
  `2026-11-23-app-updates`) is the model:
  - check `releases/latest`;
  - SHA-256 from the `<asset>.sha256` release file, with the API `digest` as fallback; no
    checksum means no download;
  - resumable `.part` download with cancel flag and progress events (≤ 4/s);
  - `update://progress|ready|failed` events and a "ready" badge;
  - re-verify before launching the installer detached, then `app.exit(0)`;
  - cleanup of old installers at startup; URL allow-list checked after redirects;
  - macOS and Linux only open the release page;
  - its release workflow writes `<exe>.sha256` with LF endings, readable by `sha256sum -c`.

## Goals / Non-Goals

**Goals:**

- Same trust model and flow as photo-cat, so both apps behave alike and share reviewed logic.
- A tray app that is resident for days ends up with a verified update ready, and installs it
  with one click, without interrupting a running sync.
- No new secrets or keys in CI; the release workflow keeps the AGENTS.md macOS best-effort rules.

**Non-Goals:**

- `tauri-plugin-updater`, `latest.json` and minisign signatures (see D1).
- Silent installation without a click, delta updates, beta channels: only `releases/latest`.
- In-place replacement of the macOS `.app` bundle: the user drags it from the opened `.dmg`.
- A tray menu entry for the update: the tray-ui menu stays unchanged. The banner and the
  notification are enough.
- Code signing or notarization of the installers.
- Intel macOS: no build, no runner, no download. An Intel Mac only gets the release page.

## Decisions

### D1. Keyless, checksum-verified download (copied from photo-cat), not tauri-plugin-updater

- **Chosen**: download the regular installer from the release and verify its SHA-256 against
  the release's `.sha256` file (fallback: the API `digest`, `sha256:<hex>`). Allowed sources:
  - the download URL must match `https://github.com/federicocunico/obsidian-sync/releases/download/`;
  - redirects are followed only to `github.com`, `objects.githubusercontent.com` and
    `release-assets.githubusercontent.com`, checked by a custom `reqwest` redirect policy;
  - HTTPS only.
- **Alternative**: `tauri-plugin-updater` with `createUpdaterArtifacts`, `includeUpdaterJson`
  and a minisign key pair. It gives signed, in-place updates on both platforms, but:
  - it needs a private key and password as GitHub secrets, against the "No secrets required"
    scenario;
  - a lost key strands every installed copy;
  - it departs from photo-cat, which deliberately left it as a later option.
- **Trade-off**: the SHA-256 comes from the same release, so it protects against corruption and
  swapped files, not against a compromised GitHub account. photo-cat accepts the same trade-off.
  Moving to signed updates later only changes the verification step and the release workflow.

### D2. Module layout and state

- `update_check.rs` becomes the update module. Pure, unit-tested functions:
  - `parse_sha256`;
  - asset selection by installed kind (D5);
  - `version_of_file` and `cleanup`;
  - `allowed_download_url` and the redirect host check.
- Existing `evaluate`/`is_newer`/`parse_version` stay; `UpdateInfo` gains:
  - `installer: Option<InstallerAsset { name, url, size, sha256 }>`;
  - `current`;
  - `state`.
- `AppCore` keeps an `Updates` struct (replacing `update_available`):
  - `last: Mutex<Option<UpdateInfo>>`;
  - `downloading: AtomicBool`;
  - `cancel: Arc<AtomicBool>`;
  - `phase: Mutex<UpdatePhase>`, one of `Idle | Available | Downloading { done, total } | Ready |
    Failed { message } | Installing`.
- `get_status` returns `update: Option<UpdateStatus>` (info + phase) instead of
  `update_available`, so a reopened window renders the right state without waiting for events.
- `std::sync::Mutex` as elsewhere in `AppCore`. Locks are never held across `.await`.

### D3. Download

- Destination: `<data_dir>/updates/<asset name>`, written as `<asset name>.part` until verified.
- Algorithm, with the async `reqwest` client already in use:
  - resume with `Range: bytes=<len(.part)>-` (a `200` answer restarts from zero);
  - stream with `Response::chunk()`, writing to the `.part` file;
  - hash the whole file at the end with `sha2`;
  - check the size equals the asset's `size`;
  - rename to the final name.
- Retries: 3 attempts with backoff (2, 5, 10 s) on network errors. A checksum mismatch is not
  retried: the file is deleted and `update://failed` is emitted.
- Progress: `update://progress { version, done, total }`, at most 4 per second.
- Outcome: `update://ready { version }` or `update://failed { version, message, cancelled }`.
- Concurrency:
  - one download at a time (`downloading.swap(true)`);
  - `cancel_update_download` sets the cancel flag and keeps the `.part`.
- Auto-download:
  - the daily check task starts `download_update` itself when `config.updates.auto_download`
    is true, an installer exists, and the build is not a debug build
    (`cfg!(debug_assertions)`: D8);
  - the download runs on the Tauri async runtime and never touches the sync coordinator.
- Startup:
  - if `updates/<asset>` of the newer version exists and its SHA-256 equals the published one,
    the phase is `Ready` immediately, without downloading again (as photo-cat);
  - files of the installed or older versions are deleted (D7).

### D4. Install

`install_update(version)`:

1. Checks the phase is `Ready` for `version`, re-hashes the file and compares it with the stored
   SHA-256. On a mismatch it deletes the file, sets `Available` and returns an error. The app
   keeps running.
2. Sets `Installing` and runs the shared quit sequence, factored out of `startup_flow::quit`
   without `app.exit`:
   - the coordinator stops scheduling;
   - a running rclone bisync gets up to the quit budget: graceful stop first, kill at the end.
     The bisync lock and listings stay consistent, and a later `--resync` recovery is only
     needed after a kill, as for Quit;
   - one final sync runs when Obsidian is open;
   - OAuth is cancelled.

   This matters on Windows: the installer replaces `rclone.exe` next to the app, which must not
   be running.
3. Starts the installer detached (`DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP` on Windows, as
   photo-cat):
   - **NSIS**: `"<setup.exe>" /P /R /UPDATE`, verified in tauri-bundler 2.10's `installer.nsi`:
     - `/P` is passive mode: progress only, no questions; the running app is closed through
       Restart Manager if still alive;
     - `/R` restarts the app after a passive install (`.onInstSuccess`);
     - `/UPDATE` skips the reinstall page.
   - **MSI**: `cmd /C msiexec /i "<file>.msi" /passive && start "" "<current exe>"`. UAC prompts,
     because the MSI is per machine. The relaunch is best effort, through the `&&` chain.
   - **macOS**: `open "<file>.dmg"`. Finder mounts it and shows the drag-to-Applications window.
4. Calls `app.exit(0)` about 400 ms after replying to the UI (photo-cat's order), passing
   through `RunEvent::Exit`.

If starting the installer fails, the app does not exit. Coordinator scheduling restarts, the
phase goes back to `Ready`, and the error is shown in the banner.

### D5. Which installer

- **Windows**: the "install kind" is
  - **NSIS** when `uninstall.exe` exists next to `std::env::current_exe()`;
  - **MSI** otherwise.

  NSIS wants the `_x64-setup.exe` asset, MSI the `_x64_en-US.msi` asset. This avoids a per-user
  NSIS install appearing next to a per-machine MSI install. Missing asset of the right kind: no
  download, only "Release notes".
- **macOS arm64**: the `_aarch64.dmg` asset.
- **macOS x86_64**: none (no Intel builds, AGENTS.md); the existing `_x64.dmg` mapping in
  `pick_asset` is removed.
- **Deliberate difference from photo-cat**: macOS gets the download too. The `.dmg` is
  downloaded by the app, not a browser, so it carries no `com.apple.quarantine` attribute.
  This is expected to avoid the "damaged app" prompt that the README's `xattr -cr` works around.
  Task 6.2 confirms it on a real Mac. If it does not hold, the banner text links the README's
  macOS steps.

### D6. Release workflow (`release.yml`)

The `publish` job keeps its current gate: Windows success required, macOS success or "never got
a runner" (`steps == 0`); a macOS job that ran and failed blocks publication. The step order:

1. After the gate, `gh release download "$TAG" --pattern '*.exe' --pattern '*.msi' --pattern
   '*.dmg'` into `dist/`.
2. For each file, write `<name>.sha256` as `<hex>  <name>\n` with `sha256sum`, LF endings, as
   photo-cat. Upload with `gh release upload --clobber`. Hashing the assets as GitHub stores them
   gives the dotted names and the exact bytes users download.
3. Fail, keeping the draft, if any installer lacks its `.sha256` (re-listed through
   `gh release view --json assets`).
4. Publish (`--draft=false`), as today.

Constraints:

- No secrets beyond `GITHUB_TOKEN`; `permissions: contents: write` stays on that job.
- No Intel runner or target is added. `tauri-action` keeps `includeUpdaterJson: false`.
- The CI workflows (`ci.yml`, `ci-macos.yml`, `test.yml`) are unchanged: the new Rust and
  vitest tests run inside `make check` as they are.

### D7. Cleanup

- When: at boot, in a background task.
- What: in `<data_dir>/updates`, files whose name parses as `Obsidian.Manager_<version>_…`
  (installer or `.part`) with a version ≤ the installed one. Unknown files are left alone.

### D8. Preferences, manual check, dev builds

- **Preference**: `Config.updates: UpdatePrefs { auto_download: bool }`, `#[serde(default)]`
  with `auto_download = true`, saved in `config.json` like `appearance`. No schema bump, because
  the field is additive. Command: `set_update_prefs`.
- **Manual check**: `check_update` runs the check now.
  - It returns `UpdateCheckResult::{UpToDate{current}, Available(UpdateStatus), Failed{message}}`.
  - Messages are user-facing: "GitHub could not be reached", "Too many checks, try again
    later" (403/429), "No release published yet" (404).
  - It clears the session's "dismissed" flag in the UI.
- **Automatic checks** keep logging failures only.
- **Dev builds** (`cfg!(debug_assertions)`): check and banner only; `download_update` and
  `install_update` return "Updates are installed only in release builds".

### D9. UI

- **One `updateBanner(ctx)`** helper in `src/views/`, used by both Library and Settings
  (replacing the two inline banners):
  - **available**: "Version X is available." with "Download" (when auto-download is off or
    after a failure) and "Release notes";
  - **downloading**: determinate `<progress>` with "40% · 12 of 30 MB" and "Cancel";
  - **ready**: "Version X is ready." with "Restart to update" and "Later";
  - **failed**: the message with "Retry";
  - **installing**: "Finishing sync, then installing…";
  - a close button (✕) hides it for the session (in `state.ts` memory, not persisted).
- **Settings** card "Updates": the "Download updates automatically" checkbox, "Check for
  updates", and the result line.
- **Events**: `update://progress|ready|failed` are wired in `src/api.ts`/`main.ts` like
  `update://available`. Strings live in `src/strings.ts`.
- **Notification**:
  - with auto-download on, the one notification per version moves from "available" to "ready"
    ("Version X is ready to install");
  - with auto-download off it stays on "available".
- **Permissions**: commands are added to `build.rs` `COMMANDS` and
  `permissions/app-commands.toml`; the existing `permission_set_matches_commands` test enforces
  it. The capability keeps no `opener`/`shell` access from the frontend: everything runs in Rust.

## Risks / Trade-offs

- [The SHA-256 comes from the same GitHub release (no signature)] → Same as photo-cat. HTTPS,
  this repository only, re-verified before running. Signed updates stay a later option (D1).
- [Unsigned Windows installer: SmartScreen can warn] → The file is downloaded by the app, so it
  has no Mark of the Web, and SmartScreen is expected not to prompt (task 6.1 checks it). If a
  warning still shows, the user sees the same prompt as with a manual download.
- [Quitting interrupts a long sync] → The install goes through the same Quit semantics and
  budget as the tray "Quit". The banner shows "Finishing sync…" first.
- [`/P /R /UPDATE` flags change in a future tauri-bundler] → Task 4.2 records the verified
  version. A test asserts the argument list, so a bundler bump is checked by hand once.
- [MSI install needs UAC, and the relaunch may not happen] → Documented in the banner text for
  MSI installs: "Windows will ask for permission". The user can start the app from the Start
  menu.
- [macOS `.dmg` flow still needs a drag, and may still hit Gatekeeper] → Accepted; verified on a
  real Mac (task 6.2), with the README fallback.
- [GitHub API limit of 60 requests per hour per IP] → One check per day plus manual checks.
  403/429 is explained on a manual check.
- [Disk use] → Only one installer (~30 MB) is kept; older ones are removed at startup.
- [Metered connections] → No metered-network detection; users can turn off automatic download.

## Migration Plan

- Installed versions ≤ 0.2.x keep the old banner. They update once by hand, or open the
  installer through the existing "Download installer" button. From the first release with this
  change, updates are in-app.
- `config.json` gains `updates.auto_download` with a default: no migration. The `updates/`
  folder is created on the first download.
- **Release order**:
  1. Ship the workflow change (task 1.x) first, so the release that carries the new client
     already has `.sha256` files.
  2. Older releases without `.sha256` still work through the API `digest`, or fall back to
     "Release notes".
- **Rollback**: revert the client change. Releases with extra `.sha256` files are harmless to
  old clients, which pick assets by suffix (`-setup.exe`, `.msi`, `.dmg`) and ignore
  `.sha256`.
- **Archive order**: `updater-ci` exists only in the in-flight changes. Archive
  `obsidian-gdrive-launcher`, then `obsidian-manager-multicloud`, then this change. At archive
  time, update the `updater-ci` Purpose ("never installs updates on its own") and the
  `openspec/config.yaml` context line about updates.

## Open Questions

- Whether `msiexec /passive` from a non-elevated process shows UAC reliably on all Windows 11
  setups. Task 6.3 checks it; if not, the MSI path falls back to opening the downloaded `.msi`
  with the shell. Neither the specs nor the task list change.
