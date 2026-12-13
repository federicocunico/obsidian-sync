# Tasks

Tasks marked **[USER]** need the repository owner: they push tags or run installers on real
machines. No updater signing key or GitHub secret is needed (design D1).

## 1. Release checksums (CI)

- [x] 1.1 In `.github/workflows/release.yml`, `publish` job, add a step after the existing
  Windows/macOS gate and before `--draft=false` (design D6):
  - `gh release download "$GITHUB_REF_NAME"` the `*.exe`, `*.msi` and `*.dmg` assets into `dist/`;
  - write `<name>.sha256` (`<hex>  <name>\n`, LF) for each with `sha256sum`;
  - `gh release upload --clobber` the files.

  Keep `includeUpdaterJson: false`. Add no Intel target and no secret.
  Verify: `actionlint` (or `gh workflow view`) parses the file, and a local dry run of the
  step's shell on two dummy files produces files that `sha256sum -c` accepts.
- [x] 1.2 In the same job, before publishing, list the draft's assets
  (`gh release view --json assets`). Fail with `::error::<installer> has no .sha256` and keep
  the draft when any installer lacks its checksum. The macOS-missing note and the "macOS ran and
  failed" error are unchanged. Verify: the step's `jq` logic run locally on a saved assets JSON
  with one `.sha256` removed exits non-zero and names the installer.
- [x] 1.3 **[USER]** Push a pre-release tag (`make release VERSION=X.Y.Z-1`; numeric
  pre-releases do not reach `releases/latest`). Verify:
  - every installer in the release has a `.sha256`, and `sha256sum -c` passes on downloaded
    copies;
  - `make ci-status` shows the Release run's conclusion as success;
  - if no macOS runner was available, the release is published with the "No macOS build" note.

## 2. Check: installer, checksum, allowed sources

- [x] 2.1 In `src-tauri/src/update_check.rs`, add the pure helpers (design D1, D2):
  - `parse_sha256`, for `<hex>  <name>` or `sha256:<hex>`, returning lowercase hex;
  - `allowed_download_url`, for this repository's `releases/download/` over HTTPS, rejecting
    `..`, `@`, `http:`, other repositories and other hosts;
  - `allowed_redirect_host`.

  Verify: unit tests mirror photo-cat's `sha256_from_release_file_or_digest` and
  `urls_outside_the_project_releases_are_refused`. `cargo test update_check` passes.
- [x] 2.2 Add install-kind detection (`uninstall.exe` next to the exe → NSIS, else MSI) and
  kind-aware asset selection (design D5):
  - NSIS → `_x64-setup.exe`, MSI → `_x64_en-US.msi`, macOS arm64 → `_aarch64.dmg`;
  - remove the `_x64.dmg` (Intel) mapping.

  Verify: unit tests with a temp dir with and without `uninstall.exe`, and the existing
  `picks_installer_per_platform` test updated so Intel macOS gets no asset.
- [x] 2.3 Extend the check:
  - `UpdateInfo` gains `current` and `installer: Option<InstallerAsset { name, url, size,
    sha256 }>`;
  - the checksum comes from the `.sha256` asset, else from the asset `digest`; without either,
    `installer = None`;
  - replace `AppCore.update_available` with the `Updates` state (`last`, `phase`, `downloading`,
    `cancel`);
  - `get_status` returns `update: Option<UpdateStatus>`.

  Verify: unit tests of `evaluate` with a `.sha256` asset, a digest only, and neither. An
  `#[ignore]` live test (`cargo test live_ -- --ignored`) against the real latest release, as in
  photo-cat.

## 3. Download

- [x] 3.1 Implement the resumable, verified download (design D3):
  - `.part` file and `Range` resume, restarting on `200`;
  - `chunk()` streaming and a size check;
  - SHA-256 check, deleting the file on a mismatch;
  - 3 retries with backoff on network errors;
  - cancel flag;
  - a redirect policy limited to the allowed hosts.

  Verify: tests against a local `tokio` HTTP server cover a full download, a resume after a
  dropped connection (server closes mid-body), a checksum mismatch (file deleted), a cancel
  (`.part` kept) and a redirect to a disallowed host (refused).
- [x] 3.2 Add the `download_update(version)` and `cancel_update_download` commands:
  - emit `update://progress` (≤ 4/s), `update://ready` and `update://failed`;
  - allow one download at a time;
  - refuse in debug builds (design D8).

  Register both in `build.rs` `COMMANDS` and `permissions/app-commands.toml`.
  Verify: `permission_set_matches_commands` and `build_manifest_matches_commands` pass. A unit
  test covers the progress throttle and the "already downloading" refusal.
- [x] 3.3 At startup:
  - a background cleanup of `<data_dir>/updates` (≤ installed version; unknown files kept);
  - mark the update `Ready` when a verified newer installer is already there.

  Verify: a unit test mirrors photo-cat's `cleanup_keeps_only_newer_installers`, using dotted
  asset names and `-N` pre-release versions. A test covers "already downloaded → Ready, no
  request".
- [x] 3.4 Add `Config.updates.auto_download` (serde default `true`) and the `set_update_prefs`
  command. In `startup_flow::spawn_update_checks`, start the download automatically when it is
  on, and move the one-per-version notification to "ready", or keep it on "available" when it is
  off. Register the command. Verify:
  - config tests: a missing field → `true`, and a round trip;
  - a test of the check loop's decision function (auto on/off, no installer, debug build);
  - `make check` passes.

## 4. Install

- [ ] 4.1 Factor the quit sequence out of `startup_flow::quit` into a function that does
  everything except `app.exit`:
  - coordinator quit with `QUIT_BUDGET`;
  - final sync when Obsidian is open;
  - OAuth cancel.

  Tray "Quit" keeps its behavior. Verify: existing quit tests pass, and a manual `make dev` tray
  Quit during a sync still shows "Finishing sync…".
- [x] 4.2 Add the `install_update(version)` command (design D4):
  - re-verify the file, deleting it and returning to `Available` on a mismatch;
  - set `Installing`, run the quit sequence, then launch:
    - NSIS: `/P /R /UPDATE`, detached;
    - MSI: the `cmd /C msiexec /i … /passive && start "" <exe>` chain;
    - macOS: `open <dmg>`;
  - exit after about 400 ms; if the launch fails, do not exit and restore scheduling;
  - record in a code comment the tauri-bundler version whose `installer.nsi` was checked for
    the flags.

  Register the command. Verify: unit tests assert the exact argument lists per install kind,
  the mismatch path (file deleted, no launch), and the launch-failure path (no exit). The
  permission tests pass.

## 5. In-app UX

- [x] 5.1 Frontend plumbing:
  - `src/types.ts`: `UpdateStatus`, `UpdatePhase`, `UpdateCheckResult`, `Config.updates`;
  - `src/api.ts`: `checkUpdate`, `downloadUpdate`, `cancelUpdateDownload`, `installUpdate`,
    `setUpdatePrefs`, and listeners for `update://progress|ready|failed`;
  - `src/main.ts`: re-render on these events.

  Verify: `npm run typecheck` and `npm run lint` pass.
- [x] 5.2 Add a shared `updateBanner` view helper used by Library and Settings, replacing both
  inline banners (design D9):
  - states: available, downloading (determinate progress, "40% · 12 of 30 MB", Cancel), ready
    (Restart to update, Later), failed (Retry), installing;
  - "Release notes" on every state;
  - ✕ dismisses it for the session.

  Strings go in `src/strings.ts`, and the old `howto` text is removed.
  Verify: vitest tests render each state from a status fixture, check the buttons call the
  right API, and check that dismiss hides the banner until a manual check. `npm test` passes.
- [x] 5.3 Add an "Updates" card in Settings: the "Download updates automatically" checkbox
  (calls `setUpdatePrefs`), "Check for updates", and the result line (up to date / version
  found / failure reason). Verify: vitest covers the three results and the checkbox call;
  `make dev` shows the card in light and dark themes.
- [x] 5.4 Add the demo-mode fixtures (`src/demo`) for the downloading and ready banners, so the
  README screenshots can show them. Verify: `make screenshots` renders the banner without a
  backend.
- [x] 5.5 Rewrite the README's update section for users: updates download by themselves, and
  "Restart to update" installs them; what happens on Windows (NSIS/MSI) and on macOS (drag from
  the opened `.dmg`); how to turn automatic download off. Do this after the concurrent README
  edit has landed. Verify: the section follows the project-docs README requirements (users first) and
  the section matches the spec scenarios.

## 6. End-to-end on real machines

- [ ] 6.1 **[USER]** Windows, NSIS per-user install: install release N, publish N+1 (pre-release
  tags are not seen by `releases/latest`, so use a real patch release or a test fork). Verify:
  - the banner downloads N+1 with progress and turns to ready;
  - "Restart to update" finishes a running sync first, and the passive installer runs without
    SmartScreen or "app is running" prompts;
  - the app restarts as N+1 with the same vaults and accounts;
  - the N+1 installer is gone from `updates/` after the restart.
- [ ] 6.2 **[USER]** macOS Apple Silicon (best effort, when a release has the `.dmg`). Verify:
  - the `.dmg` downloads and opens in Finder after "Restart to update", and the app quits;
  - after dragging onto Applications, N+1 launches without the "damaged" prompt, so no
    `xattr -cr` is needed (design D5).

  If the prompt still appears, add the README link to the banner's macOS text.
- [ ] 6.3 **[USER]** Windows, MSI install. Verify: the `.msi` asset is picked, UAC appears,
  the upgrade keeps the vaults, and the app restarts or is startable from the Start menu.
  Record the result in design.md's Open Questions.

## Workflow follow-up

- Archive order: `obsidian-gdrive-launcher`, then `obsidian-manager-multicloud`, then this
  change. `updater-ci` exists only in those in-flight changes; `openspec validate` reports that
  archive would refuse this MODIFIED delta until then.
- **[USER]** Update `openspec/config.yaml` context: replace "Updates: no automatic install; the
  app checks GitHub Releases and shows a banner…" with the new rule (verified in-app download,
  install on confirmation). Its proposal rule still lists "macOS Apple Silicon/Intel", which
  contradicts AGENTS.md.
- After archiving, edit the `updater-ci` Purpose in `openspec/specs/updater-ci/spec.md`: remove
  "the launcher never installs updates on its own".
