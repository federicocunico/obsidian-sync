# Tasks

## 1. Scaffolding

- [ ] 1.1 Scaffold a Tauri v2 app with Vite + vanilla TypeScript using the repository layout of design D1. Set product name `Obsidian GDrive Launcher`, identifier `io.github.federicocunico.obsidian-gdrive-launcher`, and repo `federicocunico/obsidian-sync` in `tauri.conf.json`. Verify `cargo build` succeeds; also verify that `npm run tauri dev` opens an empty window on macOS (manual)
  - Nota: richiede verifica manuale su macOS/Windows — `cargo build` passa su Linux; resta da verificare `npm run tauri dev` su macOS.
- [x] 1.2 Add Rust dependencies (tokio, serde/serde_json, regex, sha2, uuid, percent-encoding, dunce, walkdir, unicode-normalization, sysinfo, winreg[windows], libc[unix]) and Tauri plugins (updater, process, notification, dialog, opener, single-instance, log). Verify `cargo build` succeeds on macOS and Windows
- [x] 1.3 Lock down `capabilities/default.json` so the `main` window gets only `core:event` plus the app's own commands, with no fs or shell permissions. Verify a frontend call to a non-granted plugin API is rejected
- [x] 1.4 Add `.gitignore` entries (`src-tauri/binaries/rclone-*`, `target/`, `dist/`, `node_modules/`), plus `rustfmt.toml`, ESLint and `tsc --noEmit` scripts. Verify `cargo fmt --check`, `npm run lint` and `npm run typecheck` pass on the scaffold

## 2. rclone provisioning and PR CI

- [x] 2.1 Add `rclone.version` (latest stable ≥ 1.66) and `scripts/fetch-rclone.mjs --target <triple>` per design D15: download, SHA-256 check against `SHA256SUMS`, extract to `src-tauri/binaries/rclone-<triple>[.exe]`, chmod +x. Also map `x86_64-unknown-linux-gnu` → `linux-amd64` for dev/test environments only; it is never a release target. Verify it on the host, then verify a tampered hash makes the script exit non-zero
- [x] 2.2 Register `binaries/rclone` as `externalBin` in `tauri.conf.json`. Verify a `tauri build --debug` bundle contains `rclone[.exe]` next to the main executable
- [x] 2.3 Add `.github/workflows/ci.yml` (macOS + Windows matrix: fetch rclone, fmt, clippy `-D warnings`, cargo test, npm typecheck/lint/test). Verify the workflow passes on a test PR
- [x] 2.4 Add the README "Development" section (prerequisites, `fetch-rclone`, `tauri dev`). Verify a clean clone builds by following it verbatim

## 3. Config, paths and filters core

- [x] 3.1 Implement `config/model.rs` (config.json and state.json types with `schema_version`) and `config/store.rs` (atomic tmp+fsync+rename writes, corrupt-file backup to `*.corrupt-<ts>`). Verify unit tests cover round-trip, atomicity on a simulated mid-write failure, and corrupt-file backup
- [x] 3.2 Implement path normalization (dunce canonicalize, strip trailing separators, reject non-absolute paths). Verify unit tests for `C:\Users\me\Vault\` → `C:\Users\me\Vault`, `..` segments, and macOS paths with spaces
- [x] 3.3 Implement `config/filters.rs`: generate `filters.txt` from the defaults (design D9) plus user extras, and reject invalid patterns. Verify a test running bundled `rclone lsf --filters-file` on a fixture tree excludes the workspace files, `/.trash/**`, and nested `.DS_Store`/`Thumbs.db`/`.ogl-probe-*`, and keeps everything else
- [x] 3.4 Implement the baseline fingerprint (design D2). Verify unit tests show that changing the vault path, profile, remote target, or filters each changes the fingerprint, while changing the interval does not

## 4. Sidecar runner (process lifecycle)

- [x] 4.1 Implement sidecar resolution (`current_exe().parent()/rclone[.exe]`) and a startup `rclone version` probe that stores the version or a sticky EngineError. Verify a test in which a missing binary yields EngineError "Sync engine missing — reinstall the application"
- [x] 4.2 Implement `RcloneRunner::run`: tokio Command, `RCLONE_*` env removal, explicit `--config`, `CREATE_NO_WINDOW` on Windows, `process_group(0)` on Unix, piped stdout/stderr line readers, and `engine_lock` held until reap. Verify a test that two concurrent `run` calls never overlap, by asserting run timestamps
- [x] 4.3 Implement `rclone/redact.rs` (token JSON, access/refresh tokens, `private_key`, PEM blocks, `client_secret`). Verify fixture tests show no secret survives, and redaction runs before both log write and event dispatch
- [x] 4.4 Implement `rclone/events.rs`, the JSON-log line parser (Stats/Log/Raw). Verify fixture tests use lines captured from the pinned rclone, including malformed and non-JSON lines
- [x] 4.5 Implement `terminate(grace)` (SIGINT → SIGKILL on Unix, TerminateProcess on Windows) and the stall watchdog (30 min without counter change, with an injectable clock). Verify tests against a long-running `rclone serve http` child for termination, and with a fake clock for the watchdog firing and not firing
- [x] 4.6 Implement per-run log files and `runs/index.json` with retention of max(last 50 runs, 14 days). Verify unit tests for pruning boundaries

## 5. Sync engine (local-to-local vertical slice)

- [x] 5.1 Implement the bisync argument builder (design D5 flag set, resync/dry-run/force variants). Verify snapshot tests of the generated argv for each variant
- [x] 5.2 Implement `rclone/errors.rs` (ErrorRule table) and `sync/classify.rs` (design D7 ordered rules). Verify fixture tests (captured redacted logs plus exit codes) for every outcome: Success, SuccessWithConflicts, NeedsResync, SafetyStop, AuthError, QuotaExceeded, TransientError, ConfigError, Cancelled, EngineError
- [x] 5.3 Implement the run accumulator: counters, bounded error list, conflict markers, phase tracking, and dry-run per-direction counts. Verify unit tests on fixture streams
- [x] 5.4 Implement `sync/coordinator.rs` (actor, pending slot with Final > Manual, Periodic drop, interactive FIFO, pause gating, state.json updates, `status://changed` emit). Verify tests with a fake runner cover each coalescing scenario in the sync-engine spec (tick during run, double "Sync now", Obsidian closes mid-run, paused rejects)
- [x] 5.5 Add integration tests that use the real bundled rclone with two temp dirs as Path1/Path2: clean two-way sync, a both-sides edit producing `*.conflict1.md`/`*.conflict2.md` with no data lost, a 100%-deletion SafetyStop that leaves Path2 untouched, deleted workdir listings → NeedsResync, resync `--resync-mode newer`, and kill mid-transfer followed by a run that recovers without resync. Verify `cargo test --features integration` passes on macOS and Windows CI
- [x] 5.6 Implement `sync/preflight.rs`, the hazard scan (forbidden chars, trailing dot/space, reserved names, NFC case collisions, Windows full-width decode). Verify unit tests over fixture trees for each hazard type, and verify the scan never renames files
- [x] 5.7 Implement the transient-failure counter (notify at 3 consecutive, reset on any other outcome) and QuotaExceeded retry-per-interval behaviour. Verify coordinator tests

## 6. Remote accounts and validation

- [x] 6.1 Implement profile CRUD in config (Drive SA / Drive OAuth / Dropbox, labels, ids; refuse deleting the bound profile; delete credentials and conf section for others). Verify unit tests for each rule in the remote-accounts "single active binding" requirement
- [x] 6.2 Implement Service Account key checks (valid JSON, `type == service_account`, `client_email`, `private_key`) and copy the key into `credentials/` with user-only permissions (0600 / user ACL). Verify tests with a valid key, an OAuth client-secret JSON, and a malformed file. Verify the permissions on both OSes
- [x] 6.3 Implement Drive folder reference parsing (bare ID, `/drive/folders/<id>` URLs with query strings, `/drive/u/N/folders/<id>`) and Dropbox/Drive path targets. Verify unit tests including the spec example → `1AbCdEf` and invalid input
- [x] 6.4 Implement `config/rclone_conf.rs`, the INI merge writer (managed keys per kind, preserve the `token` key, drop deleted sections, atomic write, only while holding engine_lock). Verify unit tests that a refreshed token survives regeneration, and that `rclone config show --config <file>` parses the output
- [ ] 6.5 Implement `accounts/oauth.rs` (`rclone authorize <drive|dropbox> --auth-no-open-browser`, URL capture → opener, token capture between markers, 5-min timeout, cancel kills the child and frees port 53682). Verify parser unit tests on captured output, then manually complete a Dropbox and a Google login
  - Nota: richiede verifica manuale su macOS/Windows — implementato; parser su output catturato, cancel/timeout che liberano la porta 53682 testati; manca il login reale Dropbox/Google nel browser.
- [x] 6.6 Implement `accounts/validate.rs`, the five-step pipeline of design D8 (about → lsjson → quota reuse and low-space warning → write probe with verify and permanent delete), streaming `validation://step` events and writing `diag-<ts>.log`. Verify tests against a `type=local` test remote for all-pass, folder-missing stop-at-step-3, and probe-cleanup-failure warning, plus classifier fixtures for SA `storageQuotaExceeded`, `invalid_grant`, Dropbox `insufficient_space`, and offline
- [ ] 6.7 Manual verification with real accounts: (a) a Drive SA on a personal My Drive folder fails at step 5 with the "no storage quota" cause and both fixes; (b) a Drive user login with a Google One account passes all steps; (c) a Dropbox login passes. Record the results in the PR description, and verify that no secret appears in the diagnostics logs
- [ ] 6.8 Add README "Accounts" guides: SA + Shared Drive setup and sharing with `client_email`, Drive user login (optional own client ID), Dropbox login, and why an SA cannot write to My Drive. Verify a reviewer can follow each guide end-to-end
  - Nota: richiede verifica manuale su macOS/Windows — guide scritte nel README; seguirle end-to-end richiede account Google/Dropbox reali.

## 7. App shell, tray and status UI

- [ ] 7.1 Implement the single hidden `main` window with a hash router and close-to-hide (`prevent_close` + `hide`), plus prevention of `ExitRequested` without an explicit code. Verify that closing the window keeps the process alive on both OSes
- [ ] 7.2 Implement the tray (menu order per the tray-ui spec, disabled status item updated via `status://changed`, state icons, macOS template icons + `ActivationPolicy::Accessory`). Verify manually on macOS (no Dock icon) and Windows (notification area) that the icon and text follow idle → syncing → result
- [ ] 7.3 Wire the IPC commands and events of design D13 with typed TS wrappers. Verify the TS unit tests and an invocation smoke test for every command from the dev console
- [ ] 7.4 Implement the status view with step label, progress bar (files/bytes), current file, and outcome banner. Verify a manual "Sync now" against a local test remote shows progress advancing at least once per second
- [ ] 7.5 Implement notifications for the outcomes listed in the tray-ui spec (none on success), with click routing to the relevant view and a tray-status fallback. Verify by forcing each outcome via local-remote fixtures
- [ ] 7.6 Add `tauri-plugin-single-instance`, forwarding the second-instance request to the running app. Verify that starting the app twice leaves exactly one tray icon

## 8. Onboarding wizard

- [x] 8.1 Implement first-run detection in `startup.rs` (no config, corrupt config with backup, or uninitialized/fingerprint mismatch → wizard at the right step). Verify unit tests for each branch
- [ ] 8.2 Implement the vault step (native folder picker, exists/dir/writable checks, warning on missing `.obsidian`). Verify manually with an existing vault, a read-only folder and an empty folder
- [ ] 8.3 Implement the account step UI (add or select a profile, live step-by-step validation display with cause/fixes/excerpt, Retry, View diagnostics, Choose another; Next disabled until all steps pass). Verify that a failing local test remote blocks progress
- [x] 8.4 Implement the interval step (default 5, 1–120) and persistence (config.json, rclone.conf, filters.txt written atomically; user's own rclone config untouched). Verify the files exist with the expected content after completion, and the user's `~/.config/rclone/rclone.conf` mtime is unchanged
- [x] 8.5 Implement the initial resync preview (dry-run per-direction counts, newer-wins warning when both sides are non-empty, explicit confirm) and the guided resync (progress, mark initialized + store fingerprint, failure → stays uninitialized with Retry/View log). Verify against local test remotes for the remote-empty, both-non-empty and failure cases

## 9. Obsidian launch and monitoring

- [x] 9.1 Implement `obsidian/uri.rs` (percent-encoding per design D11). Verify unit tests for both spec examples, plus `&`, `%`, and non-ASCII characters
- [ ] 9.2 Implement the Obsidian installed check (`open -Ra Obsidian` on macOS, registry on Windows) and the read-only `obsidian.json` vault registration check with normalized, case-insensitive comparison. Verify unit tests over fixture `obsidian.json` files, and manually with Obsidian absent and with an unregistered vault
  - Nota: richiede verifica manuale su macOS/Windows — implementato, unit test sui fixture `obsidian.json` passano; mancano le prove manuali (Obsidian assente, vault non registrato).
- [ ] 9.3 Implement `obsidian/monitor.rs` (5 s sysinfo polling, exact main-executable match, two-absent-polls debounce, Running → Closed sends Final). Verify state-machine unit tests with a fake process source, then manually that quitting Obsidian triggers exactly one final sync
  - Nota: richiede verifica manuale su macOS/Windows — implementato, unit test della state machine con sorgente fittizia passano; manca la prova manuale con Obsidian reale.
- [x] 9.4 Implement the scheduler (interval from last run end, only while Obsidian is running and not paused, re-arm on config change, fire immediately if the deadline passed after wake). Verify tests with an injectable clock
- [ ] 9.5 Implement the startup state machine of design D12 (pre-launch sync → launch → resident, background new-version check), the pre-launch failure decision UI (Retry / Open anyway / View log / Recover), and second-instance relaunch behaviour. Verify manually: happy path, offline start, conflicts at start, and a double-click on the shortcut while in the tray
- [ ] 9.6 Document in the README the launcher-as-Obsidian-shortcut usage, the one-time "Open folder as vault" step, and the per-app (not per-vault) monitoring limitation. Verify the README steps on a fresh macOS user
  - Nota: richiede verifica manuale su macOS/Windows — sezione "Using it" scritta; da provare su un utente macOS pulito.

## 10. Settings, logs and recovery

- [x] 10.1 Implement the Settings view (vault path, profiles and binding, remote folder, interval, extra excludes, app and rclone versions). Baseline-changing saves pause auto-sync and launch the guided resync, and an interval-only save does not. Verify both spec scenarios manually and with coordinator tests
- [ ] 10.2 Implement the Logs view (runs and validations newest first, full redacted output, "Open log folder"). Verify that a forced TransientError run is listed and viewable
- [ ] 10.3 Implement the Recovery view per outcome (NeedsResync: preview → run resync; SafetyStop: blocked-deletion counts, restore via resync, separately confirmed "Confirm deletions" with `--force`; AuthError: "Log in again" re-runs the OAuth flow for the same profile; QuotaExceeded/ConfigError: cause + fixes). Verify each path against local-remote fixtures and a revoked-token manual test

## 11. Quit semantics

- [ ] 11.1 Implement tray Quit: a final sync if Obsidian is running, then wait up to 60 s for an active run with "Finishing sync…", terminate after the timeout, log the interruption, then exit. Verify manually for both quit scenarios in the tray-ui spec, and that the next start recovers without resync

## 12. New-version notification and OAuth clients

- [x] 12.1 Remove `tauri-plugin-updater`/`process` and the updater config; implement `update_check.rs` (GitHub latest-release query with 10 s timeout at boot and daily, semantic version compare ignoring drafts/pre-releases, per-platform installer selection, allow-listed links) and the status-view banner with "Download installer". Verify unit tests on recorded release JSON for all three platforms, newer/same/older/pre-release, and rejected foreign links
- [x] 12.2 Google browser login with the user's own OAuth client (entered in the login form, stored in `credentials/`, required — no embedded client and no fallback to rclone's shared Google client), `drive.file` scope passed with the client to `rclone authorize` as a base64 blob, optional own Dropbox app, and path-only Google-login targets. Verify unit tests for the authorize argv, blob redaction, `scope = drive.file` in rclone.conf, refusing Google login without a client, path-only targets, and the generated consent URL (scope, client, loopback redirect)
- [ ] 12.3 Add the README per-user Google OAuth client guide (incl. publishing status "In production") and optional Dropbox app, and the maintainer section (no secrets needed, version bump in three manifests, rclone version bump requiring fixture re-recording). Verify the checklist against task 13.2
  - Nota: richiede verifica manuale su macOS/Windows — guida OAuth per utente e sezione Maintainers scritte; da verificare con un login Google reale e contro la release 13.2.

## 13. Release CI

- [x] 13.1 Add `.github/workflows/release.yml` per design D15 (verify job for tag/manifest versions and secrets; build matrix for aarch64/x86_64 macOS and x86_64 Windows with fetch-rclone and tauri-action into a draft release; publish job). Verify a mismatched tag fails in the verify job
- [ ] 13.2 Run a full release dry run with a pre-release tag (e.g. `v0.0.1-rc.1`) on a fork or test repo. Verify the draft-then-published release contains `.msi`, `.exe` and two `.dmg` files
- [ ] 13.3 Add README "Install" sections for unsigned builds (macOS `xattr -cr "/Applications/<App Name>.app"`, Windows SmartScreen "More info → Run anyway"). Verify by installing the 13.2 artifacts on a clean macOS and Windows machine
  - Nota: richiede verifica manuale su macOS/Windows — sezione Install scritta; va verificata installando gli artifact su macOS e Windows puliti.

## 14. End-to-end integration checks

- [ ] 14.1 Two-machine round trip (macOS + Windows, the same Drive user-login account): edit on A, launch on B (pre-sync pulls the edit), edit on both offline, sync both. Verify the conflict copies appear on both machines with no lost edits, and `.obsidian/workspace.json` is never transferred
- [ ] 14.2 Cross-OS filename check: create `Meeting 10:30.md` on macOS and sync to Windows. Verify macOS reports the hazard, Windows shows the decoded original name in the hazard list, and the file round-trips unchanged back to macOS
- [ ] 14.3 Update banner end-to-end: install `v0.1.0`, publish `v0.1.1`, start the launcher. Verify the banner and notification appear, "Download installer" downloads the right installer for the platform, and installing it keeps settings and sync state

## Workflow follow-up

- After implementation and review, archive the change with the OpenSpec archive workflow so the six capability specs land in `openspec/specs/`.
