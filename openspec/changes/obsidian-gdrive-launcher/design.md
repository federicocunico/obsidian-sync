# Design

## Context

Greenfield repository (`github.com/federicocunico/obsidian-sync`, public): only OpenSpec scaffolding exists, no application code. Product name is `Obsidian GDrive Launcher`, and the bundle identifier is `io.github.federicocunico.obsidian-gdrive-launcher`; it determines the config/data dir paths, so it must not change after the first release. The motivation and scope are in `proposal.md`, and the behaviour contracts are in `specs/*/spec.md`. This document covers only how they are met.

Constraints that shape the design:

- The project is a Tauri v2 app targeting Windows 10/11 x64 and macOS arm64/x64, without paid code signing.
- All file sync, diff, retry and conflict logic belongs to `rclone bisync`. The Rust backend orchestrates, observes and classifies, and never moves vault files itself.
- Google service accounts created after 15 Apr 2025 have no storage quota. That is why the account model has both Service Account and user-login (OAuth) modes, plus a write probe (see `specs/remote-accounts`).
- rclone's human-readable log messages are not a stable API. Anything we parse must be pinned to one rclone version and covered by fixture tests.

## Goals / Non-Goals

**Goals:**
- One backend component owns every rclone process, so "single run at a time" is guaranteed structurally rather than by convention.
- Outcome classification is a pure function of (exit status, parsed output, post-run scan), and is unit-testable from recorded fixtures.
- Every sync-engine behaviour can be tested end-to-end with no cloud account, using rclone local-to-local bisync between two temp folders.
- The frontend is a thin view layer. All state and decisions live in Rust and are exposed through a small typed IPC surface.

**Non-Goals:**
- Real-time file watching (inotify/FSEvents) to trigger syncs. v1 uses interval plus Obsidian-exit triggers only.
- Per-vault detection of Obsidian windows. v1 tracks whether the Obsidian application process is running, not which vault is open.
- Running rclone as a long-lived daemon (`rclone rcd`). Each operation is a short-lived process.
- An abstraction over providers beyond "an rclone remote plus a target path". Adding a provider means adding a profile type and its error rules.

## Decisions

### D1. Repository layout

```
package.json, vite.config.ts, tsconfig.json   # frontend tooling (Vite + vanilla TS)
src/                                          # frontend: router, views, styles
  views/{status,wizard,settings,accounts,logs,recovery}.ts
src-tauri/
  tauri.conf.json, Cargo.toml, build.rs, capabilities/default.json
  binaries/rclone-<target-triple>[.exe]       # provisioned by script, git-ignored
  icons/ (app + tray: ok, syncing, warning, error; macOS template variants)
  src/
    lib.rs / main.rs        # builder, plugins, setup, run-event handling
    app_state.rs            # shared handles (coordinator, config store, emitter)
    config/                 # model.rs, store.rs (atomic IO, schema version), rclone_conf.rs, filters.rs
    accounts/               # profiles.rs, oauth.rs (rclone authorize), validate.rs (5-step pipeline)
    rclone/                 # runner.rs (process lifecycle), events.rs (line parser), redact.rs, errors.rs (rule table)
    sync/                   # coordinator.rs (actor), classify.rs, preflight.rs (hazard scan), runs.rs (run logs/retention)
    obsidian/               # uri.rs, registry.rs (obsidian.json), monitor.rs, launch.rs
    startup.rs              # boot state machine: onboarding | update → pre-sync → launch
    tray.rs, notify.rs, update_check.rs, commands.rs (IPC)
scripts/fetch-rclone.mjs, rclone.version
.github/workflows/{ci.yml,release.yml}
README.md
```

*Alternative considered:* React/Svelte frontend. Rejected: about six simple screens do not justify a framework, and vanilla TS keeps the bundle and the dependency surface small.

### D2. On-disk layout and configuration model

Base directories are Tauri's path resolver dirs, all keyed by the bundle identifier:

| Location | Contents |
|---|---|
| `app_config_dir/config.json` | `{ schema_version, vault: { path, profile_id, remote_target }, sync: { interval_min, extra_excludes[] }, profiles: [{ id, label, kind, ...non-secret fields }] }` |
| `app_config_dir/rclone.conf` | One section per profile, named `p_<profile_id>`. Written by the launcher, and also by rclone itself when it refreshes OAuth tokens. |
| `app_config_dir/filters.txt` | Generated from the defaults plus `extra_excludes`. |
| `app_config_dir/credentials/<profile_id>.json` | Copied Service Account key, with mode 0600 on macOS and a user-only ACL on Windows. |
| `app_data_dir/state.json` | `{ baseline_fingerprint, initialized, paused: Option<PauseReason>, last_outcome, consecutive_transient }` |
| `app_data_dir/bisync/` | bisync `--workdir` (listings, lock files). |
| `app_data_dir/rclone-cache/` | `--cache-dir` |
| `app_log_dir/runs/` | One redacted log per run plus `index.json`. App log via `tauri-plugin-log`. |

**Baseline fingerprint.** The fingerprint is `sha256(normalized vault path ‖ profile id ‖ remote target ‖ sha256(filters.txt))`. `initialized` is valid only while the stored fingerprint matches the current one. Changing vault, account, remote folder or exclusions therefore lands in "needs initial resync" through a single mechanism (specs: onboarding initial resync; sync-engine filter change; remote-accounts single active binding).

**Atomic writes.** All writes go to `*.tmp`, then fsync, then rename. A config that fails to parse is renamed to `config.json.corrupt-<ts>` (onboarding spec).

*Alternative considered:* `tauri-plugin-store`. Rejected: we need atomic writes, schema migration and Rust-side ownership. The plugin adds JS-side access we do not want.

### D3. rclone remote configuration

The launcher renders `rclone.conf` itself as INI and does not shell out to `rclone config create`. This keeps tokens off process command lines, which are visible to other local processes. The writer is a merge:

1. Parse the existing file.
2. For each profile, set the launcher-managed keys.
3. Preserve the existing `token` value, because rclone may have refreshed it.
4. Drop sections whose profile was deleted.
5. Write atomically.

Writes happen only while holding the engine lock (D5), so they never race rclone's own token-refresh rewrite.

Section contents by profile kind:

- **Drive SA:** `type=drive`, `scope=drive`, `service_account_file=<credentials path>`, `root_folder_id=<id>`, optional `team_drive=<shared drive id>`, `skip_gdocs=true`.
- **Drive OAuth:** `type=drive`, `scope=drive.file`, `token=<json>`, `client_id`/`client_secret` (the user's own Desktop OAuth client, required; no client is embedded in the app and rclone's shared Google client, retired by rclone in 2026, is never used), `skip_gdocs=true`. Targets are paths: with `drive.file` the launcher sees only the files and folders it created.
- **Dropbox OAuth:** `type=dropbox`, `token=<json>`, optional `client_id`/`client_secret`.

The remote target string becomes `p_<id>:` when the target is the root folder ID, or `p_<id>:<path>` for a path target.

Every rclone invocation passes `--config <app_config_dir>/rclone.conf` explicitly. The runner also removes inherited `RCLONE_*` environment variables, so the user's own rclone setup can never leak in (onboarding spec: user config untouched).

### D4. OAuth login via `rclone authorize`

The flow, with a 5-minute deadline and a cancel handle:

1. The runner spawns `rclone authorize <drive|dropbox> <base64 JSON blob> --auth-no-open-browser`. The blob carries the user's OAuth client and, for Drive, `"scope": "drive.file"` (verified against the consent URL rclone v1.76.0 generates). The blob is redacted from logs like any secret.
2. The parser watches stderr for the `http://127.0.0.1:53682/auth?state=…` URL.
3. Rust opens that URL with `tauri-plugin-opener`, and the UI shows "Waiting for browser login…".
4. After consent, rclone prints the token JSON between the markers `Paste the following into your remote machine --->` and `<---End paste`. The parser extracts it and never logs it.
5. The token is stored into the profile section (D3), then validation starts (D8).

Cancel or timeout kills the process, which frees port 53682.

*Alternatives considered:* implementing OAuth (PKCE plus a loopback server) in Rust; rejected, because it duplicates rclone, and rclone's refresh logic expects its own token format. Interactive `rclone config`; rejected, because it is prompt-driven and fragile to script.

### D5. rclone sidecar process lifecycle (`rclone/runner.rs`)

**Binary resolution.** Tauri `externalBin: ["binaries/rclone"]` ships `rclone-<triple>[.exe]` renamed to `rclone[.exe]`, next to the main executable: `Contents/MacOS/` on macOS, the install dir on Windows, and `target/<profile>/` in dev. The runner resolves `current_exe().parent()/rclone[.exe]` at startup and runs `rclone version` once. A missing or failing binary sets a sticky `EngineError` (sync-engine spec: bundled binary missing).

**Spawning.** The runner uses `tokio::process::Command` directly, not `tauri-plugin-shell`'s sidecar API, because it needs full control:
- Environment scrubbing: `env_remove` for every `RCLONE_*` variable.
- `kill_on_drop(true)`.
- Windows: `creation_flags(CREATE_NO_WINDOW)`, so no console window flashes.
- Unix: `process_group(0)`, so signals reach only rclone.
- stdin is null, and stdout/stderr are piped.

The shell plugin is therefore not needed at all, which also removes its IPC permissions from the attack surface.

*Alternative considered:* `app.shell().sidecar("rclone")`; rejected, because it lacks env removal and process-group control.

**Engine lock.** `RcloneRunner::run(spec) -> RunHandle` first acquires `engine_lock: Arc<tokio::sync::Mutex<()>>` and holds the guard until the child is reaped. Every rclone invocation goes through `run`: bisync, dry-run, validation steps, authorize, and `version`. This is the hard guarantee behind "at most one rclone process". The coordinator (D6) decides what runs next, and the lock makes it impossible to violate that decision by accident.

**Standard flags for bisync:**

```
rclone bisync <vault> <remote-target>
  --config <cfg>/rclone.conf  --workdir <data>/bisync  --cache-dir <data>/rclone-cache
  --filters-file <cfg>/filters.txt
  --create-empty-src-dirs  --compare size,modtime
  --resilient  --recover  --max-lock 2m
  --conflict-resolve none  --conflict-loser num  --conflict-suffix conflict  --suffix-keep-extension
  --max-delete 50
  --use-json-log  --log-level INFO  --stats 1s
  [--resync --resync-mode newer]   # initial / guided resync only
  [--dry-run]                      # previews
  [--force]                        # only after explicit "Confirm deletions"
```

Why these flags:

- `--conflict-resolve none` with `--conflict-loser num` keeps both versions as `note.conflict1.md` and `note.conflict2.md`. `--suffix-keep-extension` keeps them visible as notes in Obsidian. Together they meet the "never overwrite silently" requirement.
- `--resilient --recover --max-lock 2m` gives automatic recovery from interruptions and stale locks (sync-engine spec: interrupted runs).
- **Stale locks (decided during implementation).** With rclone v1.76.0, a run that finds an *expired* lock moves the listings to `*.lst-err` and then needs a resync, while a run that finds *no* lock recovers cleanly with `--recover`. Before every bisync run, the executor therefore deletes `*.lck` files in its own `--workdir`, under the engine lock. This is safe because the coordinator runs one job at a time and single-instance excludes a second app process. `--max-lock 2m` remains as a safety net for anything outside the launcher.
- **Grace periods (decided during implementation).** rclone's own graceful SIGINT shutdown takes ~30 s plus finalization, so explicit cancel uses a 40 s grace, and Quit sends SIGINT 35 s before the end of its 60 s budget.
- `--max-delete 50` is the mass-deletion guard.
- `--resync-mode newer` matches the onboarding promise that "files present on both sides keep the newer version".

**Reading output.** Two tokio tasks read stdout and stderr line by line (`BufReader::lines`). Each line goes through:

1. `redact::line()`, which removes token JSON, `private_key`, `client_secret` and `refresh_token`/`access_token` values. It runs before anything else touches the line.
2. An append to the run log file.
3. `events::parse()`, which produces an `RcloneEvent`.
4. Dispatch to the run's accumulator and the progress throttle.

**Progress and stall detection.** Progress events are emitted to the UI (`sync://progress`) at most 4 times per second. A watchdog tracks the counters `bytes`, `checks` and `transfers` from stats events, and kills the run if none changes for 30 minutes (sync-engine spec: stalled run timeout).

**Termination.** One routine, `terminate(grace)`, handles quit, cancel and stall:
- Unix: send `SIGINT`, so bisync can do its graceful shutdown and keep listings consistent. If the process is still alive after the grace period, send `SIGKILL`.
- Windows: there is no console to deliver Ctrl-C to a `CREATE_NO_WINDOW` child, so the runner calls `TerminateProcess` immediately. `--recover` repairs the state on the next run.

Grace periods are 30 s for an explicit cancel and the remainder of the 60 s budget for quit (tray-ui spec: quit semantics).

**Exit.** `child.wait()` gives the exit status. The accumulator, exit status and post-run scan go to `classify()` (D7). The run record, with outcome, counts, duration and log path, is appended to `runs/index.json`.

### D6. Sync coordinator: single-flight actor and request coalescing

`SyncCoordinator` is a tokio task that owns the sync state. It receives `Request { kind, reply: Option<oneshot> }` over an mpsc channel. `kind` is one of PreLaunch, Periodic, Manual, Final, Preview, Resync, ForceDeletions or Validate.

- **Idle:** a request starts immediately.
- **Busy:**
  - Periodic is dropped and logged as skipped.
  - Manual or Final fill a single `pending` slot. Final outranks Manual, and duplicates merge.
  - Interactive kinds (Preview, Resync, Validate, ForceDeletions) are queued FIFO behind the current run, because the user is waiting for them.
- **Paused** (`state.paused = Some(reason)`): Periodic, Manual and Final are rejected with `Paused(reason)`, and recovery kinds are allowed. Pause reasons are NeedsResync, SafetyStop, AuthError, ConfigError and BaselineChanged.
- **After each run:** the coordinator updates `state.json`, emits `status://changed` (consumed by tray, UI and notifier), and starts `pending` if one is set.

The **scheduler** is a separate loop. While `obsidian_running && !paused`, it does `sleep_until(last_run_end + interval)` and then sends Periodic. It re-arms on config change, on a run ending, or when `obsidian_running` flips.

There are three layers of mutual exclusion, each covering a different failure:

1. The coordinator actor handles ordering and coalescing.
2. The runner's engine lock guarantees one rclone process even if a future code path bypasses the coordinator.
3. `tauri-plugin-single-instance` covers a second app process. Because of that guarantee, the executor removes bisync lock files left in its `--workdir` by a crashed or hard-killed run (see D5).

*Alternative considered:* a bare `Mutex<()>` with `try_lock` in each caller. Rejected: it cannot express "queue exactly one follow-up", which the coalescing rules need, and it scatters policy across callers.

### D7. Output parsing and outcome classification

With `--use-json-log`, rclone writes each log line as JSON to stderr, `{ "level", "msg", "object"?, "objectType"?, "source", "time", "stats"? }`. `events::parse()` turns each line into one of:

- `Stats(Stats)`: the `stats` object, with `bytes`, `totalBytes`, `transfers`, `totalTransfers`, `checks`, `errors`, `eta` and `transferring[]`.
- `Log { level, msg, object }`
- `Raw(String)`: a non-JSON line, for example output emitted before the logger initialises.

The run accumulator keeps the following, all bounded:

- Counters.
- All `error` and `warning` messages, capped at 500.
- Conflict markers: messages about changes in both paths, and the conflict renames.
- Phase markers, which drive the UI phase listing → transferring → finalizing.
- For dry-runs, per-direction counts. Each "skipped … as --dry-run is set" object is attributed to the most recent Path1→Path2 or Path2→Path1 section marker.

`classify(exit, acc, scan) -> Outcome` checks the rules in this order, first match wins:

| # | Condition | Outcome | Pauses auto-sync |
|---|---|---|---|
| 1 | Run killed by our cancel or quit | Cancelled | no |
| 2 | Watchdog stall kill | TransientError | no |
| 3 | Error text matches the "too many deletes" safety abort | SafetyStop | yes |
| 4 | Error text matches "must run --resync", or a bisync critical error not recoverable by `--resilient` | NeedsResync | yes |
| 5 | Error rule match: storage quota (`storageQuotaExceeded`, Dropbox `insufficient_space`) | QuotaExceeded | no (retries per interval) |
| 6 | Error rule match: auth (`invalid_grant`, `401`, `unauthorized_client`, expired or revoked token, key parse failure) | AuthError | yes |
| 7 | Error rule match: config (remote folder not found, section missing, local vault missing) | ConfigError | yes |
| 8 | Error rule match: network (`no such host`, `dial tcp`, `i/o timeout`, `connection reset`, 5xx, rate-limit exhaustion) | TransientError | no |
| 9 | exit ≠ 0 with no rule match | EngineError (raw excerpt surfaced) | no |
| 10 | exit = 0 and (conflict markers present, or the post-run scan finds new `*.conflictN.*` files with mtime ≥ run start) | SuccessWithConflicts | no |
| 11 | exit = 0 | Success | no |

The error rules live in one table, `rclone/errors.rs`, of `ErrorRule { id, pattern: Regex, outcome, cause, fixes[] }`. Account validation (D8) uses the same table, so the same error gets the same cause text everywhere (remote-accounts spec: failure cause mapping).

Every rule and classifier branch has a fixture test: a captured, redacted log from the pinned rclone version, plus its expected outcome. Bumping `rclone.version` requires re-recording fixtures, a step listed in the README release checklist.

`consecutive_transient` counts consecutive TransientError outcomes. It triggers a notification at 3 and resets on any non-transient outcome.

### D8. Account validation pipeline (`accounts/validate.rs`)

Five steps run sequentially through the coordinator as one Validate job. Each step has a 60 s budget and emits `validation://step { step, status, duration, cause?, fixes?, excerpt? }`. Each step also writes a structured diagnostics entry to `runs/diag-<ts>.log`: the command with redacted args, exit code, duration, relevant lines, cause and fixes.

1. **Config check** (Rust only). The profile has its fields. For an SA key: `type == "service_account"`, and `client_email` and `private_key` are present. The rclone.conf section exists.
2. **Connect and authenticate:** `rclone about <remote-root> --json`. The quota result is cached for step 4. If the backend reports that `about` is unsupported, the fallback is `rclone lsjson <target> --max-depth 1`.
3. **Target access:** `rclone lsjson <target> --max-depth 1 --files-only`. A not-found result maps to "Folder not found or not shared with <client_email>" for SA profiles. For path targets, the UI offers "Create folder" after confirmation, via `rclone mkdir`.
4. **Quota:** reuse step 2's `{ total, used, free }`. Fields that are missing or zero for an SA mean "Not reported by provider", which is not a failure. This step adds a warning when free < 100 MB or free < local vault size (the size comes from a quick walk).
5. **Write probe:**
   1. `rclone copyto <tmpfile 1 KiB> <target>/.ogl-probe-<uuid>.tmp`
   2. `rclone lsjson <target>/.ogl-probe-<uuid>.tmp`, checking that the size matches.
   3. `rclone deletefile <target>/.ogl-probe-<uuid>.tmp --drive-use-trash=false`; the flag is ignored for Dropbox.

   An upload failure with `storageQuotaExceeded` on an SA profile maps to the "Service Account has no storage quota" cause, with the two suggested fixes from the remote-accounts spec.

`.ogl-probe-*` is also added to the default filters, so a leftover probe file never gets synced.

### D9. Filters file

The generated `filters.txt` uses rclone filter syntax with `/` separators:

```
- /.obsidian/workspace.json
- /.obsidian/workspace-mobile.json
- /.trash/**
- .DS_Store
- Thumbs.db
- .ogl-probe-*
# user extras appended below (validated with `rclone lsf --filters-file … --dry-run`-style check before save)
```

Unanchored patterns match a basename at any depth, which covers the nested `.DS_Store` scenario.

The file's SHA-256 is part of the baseline fingerprint (D2). bisync also refuses to run when the filters file changed and asks for a resync. The fingerprint catches that case first, so the user gets the guided flow rather than a raw error.

### D10. Cross-OS filename handling

There are two layers:

1. **No data loss.** We rely on rclone's default local-backend encoding on Windows. It maps forbidden characters to full-width look-alikes (`:`→`：`, `?`→`？`, and so on) and maps trailing spaces and dots, then reverses the mapping on upload. Files therefore round-trip byte-exact through the remote.
2. **Visibility.** `sync/preflight.rs` walks the vault before each sync, skipping excluded paths, and reports:
   - names with `: * ? " < > |`;
   - trailing `.` or space;
   - reserved device names, case-insensitive and with or without extension;
   - case-only collisions, compared after NFC Unicode normalization;
   - on Windows, names containing rclone's full-width substitutes, reported as their decoded original names.

Results are attached to the run record and shown as a warning state. Nothing is ever renamed automatically.

Path normalization: `dunce::canonicalize`, which avoids `\\?\` prefixes, then strips trailing separators. Paths are stored as native strings, and comparisons with `obsidian.json` are case-insensitive on Windows and on macOS.

### D11. Obsidian integration

- **URI:** `obsidian://open?path=` plus `percent_encoding::utf8_percent_encode(path, NON_ALPHANUMERIC minus -._~)`. This reproduces `encodeURIComponent` semantics and matches the spec examples. It is opened with `tauri-plugin-opener`.
- **Installed check:**
  - Windows: read `HKCU`/`HKCR\obsidian\shell\open\command` with the `winreg` crate.
  - macOS: `open -Ra Obsidian`, where exit 0 means the app is resolvable.
  - If the handler is not found, the UI shows the "Obsidian not installed" guidance.
- **Vault registry check and registration:**
  - macOS: `~/Library/Application Support/obsidian/obsidian.json`
  - Windows: `%APPDATA%\obsidian\obsidian.json`
  - The launcher parses `vaults.*.path` and compares normalized paths. `obsidian://open?path=` fails with "Unable to find a vault" for a folder not listed there, so a missing entry is added (`{"path", "ts"}` under a new 16-hex id) before opening, but only while Obsidian is not running: Obsidian reads the file at start and rewrites it from memory. The write keeps every other field, copies the old file to `obsidian.json.bak`, and replaces it atomically; a file that is not a JSON object is never replaced. While Obsidian runs, no link is sent and the guidance asks to quit Obsidian and retry, or to use "Open folder as vault".
- **Process monitor:** a `sysinfo` refresh limited to process names, every 5 s, on a blocking thread.
  - Main-executable match: `Obsidian` on macOS, an exact name match that excludes `Obsidian Helper*`; `Obsidian.exe` on Windows, where any instance counts.
  - The state machine `Unknown → Running → AbsentOnce → Closed` requires two absent polls before reporting Closed.
  - On `Running → Closed`, the monitor sends a Final request to the coordinator (obsidian-launcher spec: final sync on exit).

*Alternative considered:* spawning Obsidian as a child process to get an exit handle. Rejected: it breaks when Obsidian is already running (single-instance Electron hands off to the existing process and exits), it bypasses the URI vault selection, and it misses Obsidian sessions started outside the launcher.

### D12. Startup state machine (`startup.rs`)

```
Boot ─▶ load config ─┬─(none/corrupt/uninitialized)─▶ Onboarding ─▶ InitialResync ─▶ Launch
                     └─(initialized)─▶ PreLaunchSync ─┬─ ok ─▶ Launch ─▶ Resident
                                                      └─ fail ─▶ Decision UI (Retry | Open anyway | Log | Recover)
Background: new-version check at boot and every 24 h (D14), independent of syncing.
Resident: tray + monitor + scheduler; second-instance callback ─▶ (Obsidian running ? Launch : PreLaunchSync)
```

A paused configuration (needs resync, safety stop, changed settings) never opens Obsidian automatically: the pre-launch request is rejected and the recovery screen opens.

### D13. Tray and windows

- **Tray:** `TrayIconBuilder` with the menu from the tray-ui spec. The status entry is a disabled `MenuItem` whose text is updated via `set_text` on `status://changed`. Each state has its own icon, swapped via `set_icon`. macOS uses template icons (`icon_as_template(true)`) and `ActivationPolicy::Accessory`, so there is no Dock icon.
- **Single window:** one webview window labelled `main`, created hidden, with hash routes `#/status`, `#/wizard`, `#/settings`, `#/accounts`, `#/logs` and `#/recovery`. "Open Settings" means navigate plus show plus focus, which meets the "no second Settings window" rule trivially. `CloseRequested` calls `prevent_close()` and then `hide()`.
- **Exit control:** `RunEvent::ExitRequested` without an explicit code is prevented, so the app stays resident. Quit goes through the D5 terminate path and then `app.exit(0)`.
- **Notifications:** `tauri-plugin-notification`. Unsigned macOS apps may have notifications suppressed, so every notification-worthy state is also visible in the tray status and as a banner in the status view. Clicking a notification routes to the relevant view, where the platform supports it. Otherwise the tray status entry opens recovery.
- **IPC:**
  - Commands: `get_status`, `get_config`, `save_settings`, `list_profiles`, `add_sa_profile`, `start_oauth`, `cancel_oauth`, `delete_profile`, `bind_profile`, `validate_profile`, `preview_resync`, `run_resync`, `confirm_deletions`, `sync_now`, `open_obsidian`, `list_runs`, `read_run_log`, `open_log_dir`, `pick_folder`.
  - Events: `status://changed`, `sync://progress`, `validation://step`, `oauth://state`.
  - `capabilities/default.json` grants the `main` window only these commands plus `core:event`. No filesystem or shell permissions are granted to the frontend.

### D14. New-version notification (decided during implementation)

The launcher does not install updates itself, so there is no updater signing key to manage.

- `update_check.rs` calls `GET https://api.github.com/repos/federicocunico/obsidian-sync/releases/latest` with a 10 s timeout, at boot and every 24 h, in the background.
- Draft and pre-release entries are ignored. A newer semantic version produces `UpdateInfo { version, page_url, download_url }`, where `download_url` is the installer for the platform (`*-setup.exe` on Windows, `*_aarch64.dmg` / `*_x64.dmg` on macOS).
- The status window shows a banner with **Download installer**; one notification per new version. The command opens only URLs under `https://github.com/federicocunico/obsidian-sync/releases/`.
- The user quits the launcher and runs the installer; settings live outside the app bundle and are kept.

*Alternative considered:* `tauri-plugin-updater` with signed bundles (the original D14). Rejected by the maintainer to avoid managing a signing key; can be added later, but only installs of that later version would update automatically.

### D15. CI/CD and rclone provisioning

**`scripts/fetch-rclone.mjs --target <triple>`.** It reads `rclone.version` and maps the target triple to rclone's asset names:

| Target triple | rclone asset |
|---|---|
| `aarch64-apple-darwin` | `osx-arm64` |
| `x86_64-apple-darwin` | `osx-amd64` |
| `x86_64-pc-windows-msvc` | `windows-amd64` |
| `x86_64-unknown-linux-gnu` | `linux-amd64` (dev/test only, for cloud or Linux dev environments; never a release target) |

It then downloads `https://downloads.rclone.org/v<ver>/rclone-v<ver>-<os>-<arch>.zip` and that version's `SHA256SUMS`, verifies the hash (failing on mismatch), extracts the binary to `src-tauri/binaries/rclone-<triple>[.exe]`, and sets the executable bit. The script is written in Node so that one script works on all runners and dev machines.

**`ci.yml`** runs on PRs and pushes to main. The matrix is `macos-latest` and `windows-latest`. Steps:

1. Fetch rclone for the host target.
2. `cargo fmt --check`.
3. `cargo clippy -- -D warnings`.
4. `cargo test`, including the local-to-local bisync integration tests.
5. `npm ci && npm run typecheck && npm run lint && npm test` (Vitest for the pure TS helpers).

**`release.yml`** runs on `push: tags: ['v*']`:

1. **verify** job: the tag equals the `version` in `tauri.conf.json`, `Cargo.toml` and `package.json`. No secrets are required.
2. **build** matrix: `{macos-latest, aarch64-apple-darwin}`, `{macos-latest, x86_64-apple-darwin}` (cross-compiled) and `{windows-latest, x86_64-pc-windows-msvc}`. Steps: rust target, rust cache, `npm ci`, fetch rclone for the target, then `tauri-apps/tauri-action` with `tagName: ${{ github.ref_name }}`, `releaseDraft: true`, `args: --target <triple>`, and env `GITHUB_TOKEN`; no other secret. tauri-action uploads the installers.
3. **publish** job: after all builds succeed, flip the draft to published. Users never see a partial release.

*Alternative considered:* a single macOS universal `.dmg`. Rejected: rclone ships per-arch binaries, so we would need a `lipo` step for the sidecar. Two `.dmg` files are simpler, and the updater handles `darwin-aarch64` and `darwin-x86_64` natively.

## Risks / Trade-offs

- **[Service Account has zero quota on My Drive]** → Step 5 of validation (write probe) catches it with a precise cause, and the user-login modes cover personal accounts. Shared Drive is supported for Workspace users.
- **[rclone log text changes between versions break classification]** → The version is pinned, every classifier rule has a fixture test, and a version bump means re-recording fixtures. Unknown errors degrade to EngineError with the raw excerpt shown, and are never silently treated as success.
- **[Obsidian writes a file while bisync is running]** → bisync detects files that change during the run, and `--resilient` keeps the next run eligible. Such a change is picked up by the next interval or by the final sync.
- **[Modtime-based "newer" resolution with clock skew between machines]** → Applies only to resync, never to normal runs, which keep both versions. The resync preview shows what will change before the user confirms.
- **[Google Drive allows duplicate names in one folder]** → A dedicated error rule maps rclone's duplicate warnings to guidance about cleaning up with `rclone dedupe`, which the user runs manually (documented in the README). The launcher never deduplicates on its own.
- **[OAuth refresh tokens and SA keys stored in plaintext files]** → Files have user-only permissions and are redacted from all logs. Keychain-backed encryption of `rclone.conf` (`RCLONE_CONFIG_PASS`) is deferred: unsigned macOS builds change their code signature on every update, which would trigger repeated Keychain access prompts.
- **[Port 53682 already in use during OAuth]** → An error rule maps it to "Close other rclone logins or apps using port 53682 and retry".
- **[rclone's shared Google client is rate-limited and retired by rclone during 2026]** → Not used. Each user creates their own Desktop OAuth client (README guide, also summarised in the login form) with the non-sensitive `drive.file` scope (no Google verification; the consent screen must be "In production", because "Testing" expires refresh tokens after 7 days). Users can still enter their own client.
- **[`drive.file` only sees launcher-created files]** → A vault uploaded to Drive by another tool is invisible; the README tells users to start from the local copy. Every machine uses the same account, the same OAuth client and the same path.
- **[Monitoring is per application, not per vault]** → If Obsidian keeps running with another vault, the final sync is deferred until the app exits, but periodic sync still runs. This is documented in the README.
- **[Windows termination is a hard kill]** → `--recover` repairs the state on the next run, and quit waits for the run to finish first whenever possible.
- **[Unsigned builds: Gatekeeper, SmartScreen, suppressed notifications]** → The README documents the workarounds. In-app status and banners make notifications non-essential.
- **[Sleep/wake makes timers fire late]** → The scheduler computes deadlines from the wall-clock end of the last run and fires immediately on wake if the deadline has passed.

## Migration Plan

- **Greenfield**, so there is no data migration. `config.json` and `state.json` carry `schema_version` from day one. The loader applies forward migrations step by step and backs up the previous file before rewriting.
- **First release:** tag `v0.1.0`; no repository secrets are needed.
- **Rollback:** fixes ship as a higher version, announced by the in-app banner. Users can always reinstall an older installer manually. Their config and vault state live outside the app bundle and survive.

## Open Questions

- **UI language.** v1 ships English with all strings centralized in one module. Adding Italian later is a data-only change.
- **Exact pinned rclone version.** The latest stable at scaffolding time, ≥ 1.66.
