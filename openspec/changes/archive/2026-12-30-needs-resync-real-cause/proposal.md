# Proposal

## Why

A user saw "The sync baseline is missing or out of date, so a resync is required" with no way to tell what had happened. The sync engine prints "Must run --resync to recover" at the end of **every** run that fails while applying changes: one note locked by another program, a network drop during an upload or a full cloud account all end the same way. The app matches that closing line before anything else, so it hides the real cause, pauses the vault, and asks for a resync, even though a normal sync would usually have recovered on its own. Until someone notices and acts, that device does not sync at all, and what was written on it is missing everywhere else. In the reported case the trigger was Word's lock file `~$….docx`, whose name Dropbox refuses. A resync is also the riskier way out: where the two sides differ it keeps only the newer copy, while a normal sync keeps both.

## What Changes

- A failed run is classified by its real cause. A network drop, provider rate limit, full storage or expired login during the transfers is reported as such, with the outcome it already has when it happens earlier in a run.
- When a single file made the run fail, the app names the file and shows the engine's reason (for example "permission denied" or "used by another process") with suggested fixes.
- One file that cannot be synced no longer stops the vault. The sync is repeated at once; if the file still fails it is left out, everything else is synced, and the file is reported on the vault's page and in one notification. It is tried again by itself once it may work.
- Office lock files (`~$*`) are never synced, in existing vaults too and without a resync.
- A vault paused by a sync that did not finish tries again every hour and when the app starts, also when an earlier version paused it. Only a baseline that is really missing waits for the user.
- The recovery screen for such a vault shows the cause, the engine's message and the fixes, and offers **Try again** (a normal sync) next to the guided resync. It is not offered when the baseline is really missing, where only a resync helps. Vaults already paused by an earlier version get it too.
- The README's troubleshooting section explains the message.

Desktop only (Windows 10/11 x64 and macOS Apple Silicon), like the rest of the app.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `sync-engine`: "Outcome classification" (the closing "resync required" line no longer decides the outcome), plus added requirements for the underlying cause, repeated runs, files left out, Office lock files and automatic resume.
- `tray-ui`: "Recovery screen" (cause details and "Try again" for a vault that needs attention after a failed sync), plus an added requirement for showing files left out.

## Impact

- **Rust:** `rclone/errors.rs` (rules), `sync/accumulator.rs` (critical error and the file it is about), `sync/classify.rs`, `sync/engine.rs` (repeated runs inside a job), `sync/skips.rs` (new: files left out), `sync/coordinator.rs` (automatic resume), `rclone/args.rs` (`--exclude`), `notify.rs`, `commands.rs` and `lib.rs` (new `retry_sync` command).
- **Frontend:** `views/vault.ts`, `format.ts`, `api.ts`, `strings.ts`.
- **Tests:** a captured rclone fixture for a file that cannot be read; unit tests for classification and recovery; an integration test with the bundled rclone on both platforms.
- **Saved data:** the run history gains an optional field; older versions ignore it. No new dependency. Bisync runs gain `--exclude` arguments; the filters file, and so the baseline, does not change.
