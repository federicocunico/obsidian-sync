# Tasks

## 1. Real cause of a failed run

- [x] 1.1 Capture the fixture `filefail.log` (a normal sync where one file cannot be read, app arguments, non-local remote), rewrite paths to `/tmp/fx`, and list it in `tests/fixtures/rclone/README.md`; verify that it holds the critical line and the "Must run --resync to recover" line
- [x] 1.2 `Accumulator`: add `critical` (text and file) and `baseline_lost` (D1); verify with unit tests on `filefail.log`, on `needsresync.log` (critical, not lost), and on a run with more than 500 errors
- [x] 1.3 `errors.rs`: rename the rule to `baseline_missing` with the narrower pattern, and add the `file_failed` and generic `needs_resync` causes (D2); verify that the existing fixture tests pass with the new id and that every cause has a fix
- [x] 1.4 `classify`: apply the D2 order; verify with unit tests for a locked file, a file named `Error 401 notes.md`, a file "not found", network and quota errors during transfers, a resync with an expired login, a resync with a missing folder, and "out of sync" listings
- [x] 1.5 `name_refused` cause for names the provider refuses; verify with an anonymised fixture from the reporting user's log

## 2. Automatic recovery sync

- [x] 2.1 `EngineExecutor`: repeat a sync that lost its baseline (D3); verify with unit tests on a scripted engine for: recovered, baseline missing after a file failure (first cause reported), baseline missing at once (one run), forced sync (one run), cancelled during recovery, conflicts of both runs kept
- [x] 2.2 Leave out the files that keep failing (D3, D3a): `sync/skips.rs`, `--exclude` with escaped paths, `not_synced` hazards; verify with unit tests for release rules, network errors not blamed on files, the limit of four runs, and resyncs
- [x] 2.3 Always exclude `~$*` outside the filters file (D3b); verify with the bundled rclone on a baseline created without it
- [x] 2.4 One plain sync after a successful resync; verify that a file failure right after the first resync does not pause the vault
- [x] 2.5 Automatic resume after an hour and at start (D3c); verify with coordinator tests, also for a pause saved by an earlier version and for a missing baseline
- [x] 2.6 Integration tests with the bundled rclone (Unix permissions, exclusive open on Windows): a file that stays unreadable, a file unlocked after the first failure, an already synced note left out and brought back. Verify with `cargo test --features integration`

## 3. Recovery screen

- [x] 3.1 Add the `retry_sync` command and its `api.ts` binding (D4); verify with a coordinator test that clearing a NeedsResync pause and syncing leaves the vault unpaused on success and paused again on failure
- [x] 3.2 `canRetrySync` in `format.ts`; verify with unit tests for a file failure, a missing baseline, a cause saved by an earlier version, and other outcomes
- [x] 3.3 Vault view: for NeedsResync show the cause, engine message and fixes, with "Try again" and the resync as two options when a retry makes sense; verify with typecheck and lint, and by looking at the screen in demo mode
- [x] 3.4 README troubleshooting: explain the message, "Try again" and what a resync keeps; verify that the names match the UI
- [x] 3.5 Badge, file list and one notification for files left out; verify with unit tests in `format.test.ts` and `notify.rs`

## 4. Final checks

- [x] 4.1 `make check` passes, and `openspec validate needs-resync-real-cause --strict` reports no error
