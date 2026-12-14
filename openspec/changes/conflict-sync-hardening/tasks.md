# Tasks

## 1. Conflict parsing (D1)

- [x] 1.1 Change `bisync_item` in `sync/accumulator.rs` to split on the first " - ". Capture a fixture `conflict-dash.log` with the bundled rclone v1.76 (local↔local, using the app's flags) where `Work - Projects/Meeting - 2026-12-14.md`, `X - Notes.md` and `Y - Notes.md` conflict, and add it to the fixtures README. Verify a new accumulator test lists three separate conflicts with exact vault-relative paths and two copies each.

## 2. Classification and notices (D6, D7, D8)

- [x] 2.1 Capture `allchanged.log` (exit 1, "Safety abort: all files were changed"). Add rule `all_files_changed` → SafetyStop with its own cause and fix texts in `rclone/errors.rs`. Verify a classify test returns SafetyStop with `rule_id == "all_files_changed"` and empty `blocked`.
- [x] 2.2 Recovery screen: for `all_files_changed`, show "Sync anyway" behind a confirmation that runs `ForceDeletions`. Verify with a frontend test on the recovery view and a coordinator test that the confirmed job passes `--force` and resumes automatic syncing on success.
- [x] 2.3 Store the bare `msg` alongside the display line in the accumulator, and match failure rules on bare messages only. Verify a test where an `md5 differ` error on `Error 401 notes.md`, followed by a network error, classifies as TransientError.
- [x] 2.4 Keep bounded notice-level messages (excluding bisync item lines) and feed them to `match_warnings` only. Verify that `synthetic-duplicate.log`, run through the accumulator and `classify`, yields the `drive_duplicates` warning, and that `clean.log` and `conflict.log` gain no warnings.
- [x] 2.5 Stop `KV_SECRET` at the end of a JSON string. Verify a redact test: a JSON line with `"object":"token=abc.md"` still parses and is counted, and `--dropbox-token=secret` is still redacted.

## 3. Unresolved conflicts (D2, D3, D4)

- [x] 3.1 Add `unresolved_conflicts` to `VaultState` with serde default. At the end of every run, merge (NFC-keyed) and prune against files on disk. Verify unit tests: a later success keeps a conflict, deleting both copies clears it, deleting one copy keeps the other, and the list survives a state reload.
- [x] 3.2 Replace the mtime filter with before/after snapshots of conflict-named files, and attribute each new copy to its original by stripping `.conflictN`. Verify tests: copies with mtimes older than the run start are found, an edited pre-existing `Old.conflict1.md` is not reported, and the attributed original is `a/Note.md` for `a/Note.conflict1.md`.
- [x] 3.3 Keep the conflicts of failed runs. Make `notify::for_run` return all notifications and add a conflict notification on failure outcomes. Verify a test where a TransientError run with conflicts yields exactly one "Sync conflicts" notification and an unresolved conflict entry.
- [x] 3.4 Add the `refresh_conflicts(vault_id)` command. The vault view lists `unresolved_conflicts`, and the tray (`tray.rs`) and library badge use them for the warning state, with run outcomes that are more severe taking precedence. Verify tray tests ("Lavoro — 14:32, conflicts" after a success) and a vault-view frontend test.
- [x] 3.5 Migration: on first load, seed each vault's list from its last run's conflicts, then prune. Verify a test that loads a pre-change `state.json` and run index.

## 4. Notification routing (D5)

- [x] 4.1 Emit a `navigate` event when the webview is loaded, consume `pending_route` on use, and replace it on every `show_route`. Point conflict notifications at `#/vault?id=…`. Verify Rust tests for the route state, and a frontend router test that a `navigate` event switches views.

## 5. Filters and hazards (D9, D10, D11, D12)

- [x] 5.1 Rewrite `glob_to_regex` and `filter_matcher` after rclone's glob rules, with an `is_dir`-aware matcher used by the hazard walk, `count_files` and the conflict snapshots. Verify unit tests for comma, braces, trailing `/`, `/**` and anchoring.
- [x] 5.2 Add a parity test (`--features integration`, bundled rclone): `rclone lsf -R --filters-file` against the matcher on a fixture tree for the pattern table in D9. Verify it passes in `make check`.
- [x] 5.3 Add `\` to FORBIDDEN on non-Windows, `＼` to `decode_fullwidth`, the `LongPath` hazard (more than 200 UTF-16 units), and turn `EncodedName` into an info-level "may have been renamed" hint. Verify preflight tests for each case, with the `\` test under `cfg(not(windows))`.
- [x] 5.4 Capture a bisync workdir with a `.path2.lst` from rclone v1.76. Parse the quoted path column tolerantly, and report remote case and NFC collisions as hazards with `side: remote`. Verify tests: `Notes/Idea.md` + `Notes/idea.md` and NFC/NFD `Café.md` are reported, and a garbled line is skipped. Document the re-recording rule in the fixtures README.
- [x] 5.5 Version the default exclusions (v2 adds `desktop.ini`, `._*`, `Icon\r`) and store `defaults_version` per vault (missing = v1). Verify tests: the filters file of an existing vault is byte-identical, a new vault gets v2, and the existing vault's fingerprint is unchanged.

## 6. Vault library checks (D13)

- [x] 6.1 In `add_vault`, refuse equal, nested or case/NFC-equal remote folders on the same account, with a message naming the other vault. Verify `library.rs` tests for parent, child, case-only and NFC-only cases, and that distinct siblings are still accepted.
- [x] 6.2 Extend 6.1's check across accounts on the same cloud storage, using what login already stores: same OneDrive `drive_id`, or same Dropbox `identity` (email, ignoring case); Drive and MEGA report none, so the cross-account check is skipped for them. Verify with a test on two accounts sharing an identity, and a test where a missing identity skips the cross-account check.
- [x] 6.3 In `check_local_folder`, refuse the home folder, drive roots and `/Volumes/<name>`. Verify tests per platform (`cfg`-gated) and the error text in the onboarding/new-vault UI.

## 7. Obsidian registry (D18)

- [x] 7.1 Make `registry::same()` canonicalize existing paths (`dunce` on Windows), apply NFC, and lowercase only on case-insensitive filesystems. Route `is_open_in`, `check` and `without_vault` through it. Verify tests: a symlinked parent on Unix (open vault detected, deletion gate refuses), an NFD path not registered twice, and Windows drive-letter case.

## 8. Process lifecycle (D14, D15, D16)

- [x] 8.1 Spike: prove that ctrl-break makes a `CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW` rclone exit cleanly, releasing its lock: the graceful-cancel integration test runs on the Windows CI runner too and asserts no `.lck` is left. The interrupt is sent in-process (design D14), not through a helper mode. A check on a real Windows 11 machine is part of 10.2.
- [x] 8.2 Implement the graceful Windows stop in `runner::terminate` with the grace fallback, per 8.1. Verify the integration test (`cargo test --features integration`, run by `ci.yml`): cancelling a long local↔local bisync leaves no `.lck`, and the next run succeeds without a resync.
- [x] 8.3 Assign each Windows child to a `KILL_ON_JOB_CLOSE` job object (`windows-sys` features). Verify a Windows-only test that dropping the job handle ends the child.
- [x] 8.4 Add the pid file (`<data_dir>/rclone.pids`: pid, start time, exe path) and stop live, matching leftovers at startup before the first job. Remove locks only when no live owner remains. Verify Unix and Windows tests with a dummy long-running child, including a reused pid whose exe does not match, which must not be killed.
- [x] 8.5 Replace `Rejected(Coalesced)` with shared result senders in the coordinator. Verify coordinator tests: two pre-launch requests both receive the run's result, and `prelaunch_and_open` opens Obsidian once without showing recovery.
- [x] 8.6 Record `fp_at_start` at dispatch and use it for the baseline. If the fingerprint changed meanwhile, pause with `BaselineChanged` (guided resync, as for any settings change). Verify a coordinator test that changes filters during a resync.

## 9. Run history (D17)

- [x] 9.1 Change `retain()` to keep 50 per vault plus 14 days, with a total cap of 2,000. Verify tests with 3 vaults × 20,000 runs (cap held, each vault keeps 50), and that the logs of dropped runs are deleted.
- [x] 9.2 Make `list()` return a `Result`. An unreadable index makes `append` fail without writing, and the summary is retried on the next append. An unparseable index is renamed to `index.json.corrupt-<ts>`. Verify tests for missing, unreadable (permission-denied file) and corrupt indexes.

## 10. Integration

- [ ] 10.1 Run `make check` and verify it passes. Push and verify that the **run** conclusion of both `ci.yml` (Windows) and `ci-macos.yml` is success (`make ci-status`).
- [ ] 10.2 Manual check on macOS and Windows with a real Dropbox vault. Verify that a conflict on `Meeting - 2026-12-14.md` is notified, opens the vault view on click, stays listed after the next successful run, and clears after the copies are deleted.

## Workflow follow-up

- Archive `obsidian-gdrive-launcher` and `obsidian-manager-multicloud` before archiving this change, because its deltas modify their capabilities.
- Release as `v0.4.2` (`make release VERSION=0.4.2`) once CI is green.
