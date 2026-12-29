# Design

## Context

See proposal.md for the motivation. What shapes the approach is how rclone v1.76.0 (the pinned version) ends a failed bisync, read from its source and reproduced with the app's exact arguments:

- **Failures before anything is copied** (listing, filters, access) are "retryable": with `--resilient` the baseline is kept and the run ends with "Error is retryable without --resync".
- **Failures while applying changes** are not. After its internal retries rclone renames `*.lst` to `*.lst-err` and ends with two error lines:
  ```
  Bisync critical error: failed to open source object: open /…/Daily/locked.md: permission denied
  Bisync aborted. Must run --resync to recover.
  ```
- The next run with `--recover` (always passed) finds no `*.lst`, reverts to `*.lst-old` when both exist, and continues normally. `*.lst-old` is the baseline from before the last successful run, so it is missing until a normal sync has succeeded once after a resync. Then the run ends with "cannot find prior Path1 or Path2 listings".
- A **resync** always ends with "Must run --resync to recover" when it fails, whatever the reason (offline, login expired, folder missing).

In every case tried (unreadable file, network drop mid-transfer, offline resync, bad login, missing folder) the `Bisync critical error:` line holds the real cause. For a file it repeats the text of an error line whose `object` field is the file's path in the vault.

Today the `needs_resync` rule matches the last line, and it comes before the quota, login and network rules. Its excerpt is that same line, so the real error is only in the log file.

Process lifecycle, locking and parsing stay as they are: one rclone process at a time under the engine lock, JSON lines parsed into an `Accumulator`, `classify` as a pure function of exit status and accumulated output.

## Goals / Non-Goals

**Goals:**

- Classify from the critical error, with the closing line used only to know that the baseline was lost.
- Never leave a device unsynced because of one file, or because nobody noticed a pause.
- Recover inside the sync job, so that callers (pre-launch, Sync now, final sync) see one result.

**Non-Goals:**

- Touching rclone's listing files. Restoring `*.lst-err` would give a fresher baseline than `*.lst-old`, but it relies on rclone internals; `--recover` is the supported way.
- New rules for local disk errors (disk full, bad sector). They are reported as a file failure with rclone's text.
- Changing how often a vault with a network or quota problem retries.

## Decisions

### D1. The accumulator records the critical error and the file it concerns

`Accumulator` gains `critical: Option<CriticalError { text, file }>` and `baseline_lost: bool`, set in `push_log` from the two closing lines. `file` is the `object` of the error line whose message ends with the critical text. Lines whose `objectType` is a whole side (`*dropbox.Fs`) are not about a file and are skipped.

These are dedicated fields because `errors` and `error_msgs` stop at 500 entries and drop the *newest* ones: a run with many failing files would lose exactly the two lines that matter. To find the file, the accumulator keeps the latest error message of each object in a bounded list (`MAX_NAMES`).

*Alternative:* take the last error line with an object. Rejected: normal conflict handling logs "md5 differ" at error level, and that file is not the cause.

### D2. Classification order when the baseline is lost

In `classify`, for a failed run with `baseline_lost`, only the critical text is matched:

1. **The critical error concerns a file.** The file's path (with `/` and with `\`) is removed from the text, then the rules are tried. Only quota, login and transient outcomes count. "Not found" rules describe the vault folder and would blame the wrong thing. Otherwise the cause is `file_failed`: outcome NeedsResync, `Could not sync "<path>"`, the critical text as excerpt.
   A name that the provider refuses (`disallowed_name`) gets its own cause, `name_refused`, because the advice differs: rename or exclude the file.
2. **It does not concern a file** (a resync that fails while listing). All rules are tried, as today, on the critical text.
3. **No rule matches** (for example "path1 and path2 are out of sync"): NeedsResync with the generic cause and the critical text as excerpt.

Without `baseline_lost`, the rule table applies as before. Its `needs_resync` rule becomes `baseline_missing` and matches only messages that mean a normal sync cannot recover: "cannot find prior Path1 or Path2 listings", "(must run --resync)" (filters changed) and the two older wordings. The generic cause keeps the id `needs_resync`.

The new id is what tells the UI and the executor whether a normal sync is worth trying (D3, D3c, D4). A run saved by an earlier version has the id `needs_resync`, so it falls on the "worth trying" side. That is right for the common case and harmless for the other.

*Alternative:* move `needs_resync` to the end of the table. Rejected: rules would then match every error line of the run, including those of files that an internal retry fixed.

### D3. The executor repeats the run, then leaves out the files that fail

`EngineExecutor::until_synced`, for `Job::Sync` and `Job::Resync`, while the summary is NeedsResync with a cause other than `baseline_missing`, up to four runs in all:

1. The run as requested.
2. The same run again: a file locked for a moment is synced here. A name that the provider refuses is left out already.
3. and 4. Without the files that failed, passed as `--exclude /<escaped path>`. Two runs, because downloads come before uploads and each direction can fail on its own files.

Files that failed for a network, quota or login error are not left out: they are not the problem.

`--exclude` next to `--filters-file` does not change the filters file, whose hash is in the baseline. Verified with the bundled rclone: no resync is asked, an excluded file that is in the baseline is dropped from it and **not** seen as a deletion, on either side, and `[ ] { } * ?` are matched literally when escaped.

The combined result is the last run's, with the conflicts of all. If a repeated run finds no baseline, or stops for safety against the older one, the first cause is returned and nothing more is tried. Each run writes its own log and history entry.

*Why at once and not at the next scheduled sync:* files uploaded by the failed run are not in the restored baseline. Verified: a note uploaded by the failed run and edited again before the recovery ends as two conflict copies. Running at once keeps that window to a few seconds, and leaving the file out keeps the next runs clean.

*Alternative:* do not pause and let each interval fail and recover. Rejected for the same reason: every cycle would open that window, for as long as the file fails.

*Why not after "Confirm deletions":* a forced run against an older baseline could delete more than the user confirmed.

**After a successful resync** one plain sync follows. rclone keeps `*.lst-old` only from the first normal sync on; without it, a failure in the very next sync could not recover.

### D3a. When a file left out is tried again

`Skips` holds, per vault, the path, the reason and the file's size and time. It lives in memory: after a restart the file is simply tried again. Before each run a file is released when:

- it was deleted or renamed;
- it can be opened, if it could not be read;
- it changed, or an hour passed, for any other error. A refused name waits for a rename.

So a file that stays locked costs one run per interval, not three. A released file is remembered until a sync succeeds, so a file that keeps failing is notified once.

Files left out are `Hazard`s of kind `not_synced`: the vault's page already lists those, and the vault's badge shows their number.

### D3b. Office lock files

`filters::ALWAYS_EXCLUDED` (`~$*`) is passed as `--exclude`, not written in the filters file: existing vaults get it without a resync. Lock files already synced stay where they are. *Alternative:* a new version of the default exclusions. Rejected: it would reach only new vaults.

### D3c. A pause ends by itself

A vault paused with NeedsResync, whose first resync completed and whose cause is not `baseline_missing`, is resumed one hour after its last run and at app start, and then syncs at its next scheduled time. If it fails again it is paused and notified again. SafetyStop, a changed folder or exclusions, login and configuration pauses still wait for the user: there a person must decide.

### D4. "Try again"

New command `retry_sync(vault_id)`: when the vault is paused with NeedsResync, clear the pause, then run `Job::Sync(Manual)`. Both go through the coordinator's queue in order. Clearing the pause re-checks the settings fingerprint, so a vault whose folder or exclusions changed meanwhile is still sent to a resync.

`canRetrySync(status)` in `format.ts` decides whether the button is shown: pause NeedsResync, vault initialized, and cause id other than `baseline_missing`. It looks at the pause and not at the last outcome, because a resync preview that fails offline replaces the last result. A vault that never completed its first resync has no baseline to restore; the command refuses it too.

For the same reason, such a run is labelled "Did not finish" and not "Resync required" (`runLabel`), also in the run history, where a failed run may be followed by its successful recovery.

`resume_vault` is not reused: it is limited to deletion pauses and does not sync.

## Risks / Trade-offs

- **[A file left out is edited on both sides]** When it comes back, both versions are kept as conflict copies. Verified in the integration tests. → No data lost.
- **[A synced note, left out and then deleted here]** It is no longer in the baseline, so it comes back from the cloud. → Never the loss of a note. Accepted.
- **[Leaving out a file hides a problem]** → One notification, the badge "1 file not synced" for as long as it lasts, and the reason on the vault's page and in the log.
- **[A file that never syncs]** With an unknown error it costs up to three runs an hour. → Accepted.
- **[Windows]** A file can open and still have its content locked, so "readable" means that its start can be read. A lock further on is not noticed: the file is tried again at every sync. → Rare, and the vault keeps syncing. The integration tests lock the content and not the open, because on GitHub's runners (administrator) rclone was seen copying a file that another process had opened exclusively.
- **[Extra conflict copies after a network or quota failure]** Those retry at the normal interval, so a note uploaded by the failed run and edited before the next sync gets conflict copies. → No data is lost, and interrupted runs already behave this way. Before this change these vaults were paused, against the "Quota exhausted mid-sync" scenario.
- **[Restored baseline is one sync older]** A file deleted since then on one side may come back. → Same as a resync, and never a lost edit.
- **[rclone changes its wording]** → The captured fixture and the integration test fail on an rclone bump. If only the critical line changes, the result is the generic cause, as today.
- **[The vault's own folder is named like an error]** Only the file's path in the vault is removed from the text, not the vault's folder. → Existing limitation for errors that contain full paths. Accepted.

## Migration Plan

No data migration. A vault that an earlier version paused for a sync that did not finish is resumed at the first start. Rolling back is safe: older versions read cause ids as plain text.
