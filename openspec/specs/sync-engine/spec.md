# sync-engine Specification

## Purpose

Performs two-way synchronization between the local vault and the bound remote folder by running the bundled rclone `bisync`. It guarantees a single run at a time, never silently overwrites diverging edits, and reports every outcome in a way the user can act on.

## Requirements

### Requirement: Delegated sync via bundled rclone bisync
All file synchronization SHALL be performed by the rclone binary bundled with the application, using `bisync` between the local vault and the bound remote folder. The application SHALL NOT transfer, diff or merge vault files itself, and SHALL NOT use any rclone installed elsewhere on the system.

#### Scenario: Bundled binary used
- **GIVEN** a different rclone version is installed on the user's PATH
- **WHEN** a sync runs
- **THEN** the bundled rclone binary executes, with the launcher's own rclone configuration and working directory

#### Scenario: Bundled binary missing
- **GIVEN** the bundled rclone binary is missing or not executable
- **WHEN** a sync is requested
- **THEN** the sync fails with cause "Sync engine missing — reinstall the application" and no other sync is attempted until restart

### Requirement: Single concurrent run
At most one rclone process SHALL run at any time for the application, covering syncs, previews, validations, resyncs and remote listings of every vault and account. Requests arriving during a run SHALL be coalesced per vault: periodic ticks for a vault that is already queued or running are dropped, and at most one manual or final-sync request per vault is queued and runs after the current run.

#### Scenario: Periodic tick during a run
- **GIVEN** a sync of the vault `Lavoro` is in progress
- **WHEN** the periodic timer of `Lavoro` fires
- **THEN** no second rclone process starts and the tick is recorded as skipped

#### Scenario: Manual sync during a run
- **GIVEN** a sync is in progress
- **WHEN** the user clicks "Sync now" twice on the same vault
- **THEN** exactly one additional sync of that vault runs after the current one finishes

#### Scenario: Obsidian closes during a periodic sync
- **GIVEN** a periodic sync of `Lavoro` is in progress and `Personale` is also opened
- **WHEN** Obsidian exits
- **THEN** a final sync of `Lavoro` and one of `Personale` run one after the other once the current sync finishes

### Requirement: Default exclusion filters
Every sync SHALL apply a filters file that excludes, at minimum: `.obsidian/workspace.json`, `.obsidian/workspace-mobile.json`, the vault-root `.trash/` folder, `.DS_Store` at any depth, and `Thumbs.db` at any depth. Vaults added after this change SHALL also exclude `desktop.ini`, `._*` and `Icon\r` at any depth. Existing vaults SHALL keep their filters unchanged. The user SHALL be able to add extra exclusion patterns for each vault separately.

#### Scenario: Workspace file not synced
- **GIVEN** `.obsidian/workspace.json` changed locally
- **WHEN** a sync completes
- **THEN** the file is neither uploaded nor overwritten from the remote

#### Scenario: Nested OS metadata excluded
- **GIVEN** `attachments/img/.DS_Store` exists locally
- **WHEN** a sync completes
- **THEN** the file is not uploaded

#### Scenario: Exclusion for one vault only
- **GIVEN** the vaults `Lavoro` and `Personale`
- **WHEN** the user excludes `*.mp4` in `Lavoro`
- **THEN** videos are excluded from `Lavoro` only and `Personale` still syncs them

#### Scenario: New defaults for new vaults only
- **GIVEN** vault `Lavoro` existed before this change and vault `Nuovo` is added after it
- **WHEN** both sync and `desktop.ini` exists in each
- **THEN** `Nuovo` does not upload `desktop.ini`, and `Lavoro` keeps its previous filters and is not asked to resync

### Requirement: Filter change requires resync
When the effective filters of a vault change (user edits its exclusions), the system SHALL pause automatic syncing of that vault only and require a guided resync of that vault before resuming. Syncing with changed filters against the old baseline is not permitted.

#### Scenario: User adds an exclusion
- **GIVEN** the vault is syncing normally
- **WHEN** the user adds `*.pdf` to the exclusions and saves
- **THEN** automatic sync of that vault pauses and the user is guided to preview and run a resync, while other vaults keep syncing

### Requirement: Conflicts never overwrite silently
When the same file changed on both sides since the last sync, neither version SHALL overwrite the other. Both SHALL be kept as copies renamed with a numbered conflict suffix and synced to both sides. The system SHALL notify the user listing the affected files by their exact vault-relative paths, and SHALL keep them listed until resolved (see conflict-tracking), also when the run that created them later fails.

#### Scenario: Edit on two machines
- **GIVEN** `Daily/2026-11-29.md` was edited on machine A (already synced) and differently on machine B since B's last sync
- **WHEN** machine B syncs
- **THEN** both versions exist afterwards as conflict-suffixed files on both sides, no edit is lost, and machine B shows a notification naming `Daily/2026-11-29.md`

#### Scenario: Conflicts listed in status
- **GIVEN** a sync produced conflicts
- **WHEN** the user opens the vault view or the log view
- **THEN** each conflicted path and its conflict copies are listed

#### Scenario: Name containing " - "
- **GIVEN** `Meeting - 2026-12-14.md` was edited on both sides
- **WHEN** the sync resolves the conflict
- **THEN** the notification and the vault view name `Meeting - 2026-12-14.md`, not `2026-12-14.md`

### Requirement: Mass-deletion safety guard
The system SHALL abort a sync that would delete more than 50% of the files on either side. It SHALL report the abort as a safety stop, and SHALL NOT retry or force it automatically. Only an explicit user confirmation from the recovery screen SHALL allow forcing it.

#### Scenario: Vault folder emptied
- **GIVEN** the local vault previously had 1,000 files and now has 0
- **WHEN** a sync runs
- **THEN** no remote file is deleted, the outcome is "Safety stop: too many deletions", and the user is notified with options "View log", "Restore from remote (resync)" and "Confirm deletions"

### Requirement: Outcome classification
Every run SHALL end in exactly one of: Success, SuccessWithConflicts, NeedsResync, SafetyStop, AuthError, QuotaExceeded, TransientError, ConfigError, Cancelled, or EngineError. Classification SHALL use the process exit status and the run's output, and SHALL be recorded with start time, duration and transfer counts. The engine's closing statement that a resync is needed SHALL NOT by itself decide the outcome when the same run also reports why it failed.

#### Scenario: Clean sync
- **GIVEN** both sides have changes that do not overlap
- **WHEN** the run exits successfully with no conflicts
- **THEN** the outcome is Success with upload/download counts recorded

#### Scenario: Critical bisync error
- **GIVEN** the bisync baseline is missing or corrupt and cannot be recovered
- **WHEN** the run reports that a resync is required
- **THEN** the outcome is NeedsResync and automatic syncing is paused

#### Scenario: Quota exhausted mid-sync
- **GIVEN** the remote account runs out of storage during uploads
- **WHEN** the run ends
- **THEN** the outcome is QuotaExceeded, the user is notified with the account name, and automatic syncing continues to retry no more often than the configured interval

#### Scenario: Offline
- **GIVEN** the network is unavailable
- **WHEN** a periodic sync runs
- **THEN** the outcome is TransientError and no notification is shown unless three consecutive runs fail this way

#### Scenario: Network drops during transfers
- **GIVEN** a sync is uploading files
- **WHEN** the network drops and the engine ends the run saying that a resync is needed
- **THEN** the outcome is TransientError with the cause "Network unreachable", the vault is not paused, and the next scheduled sync recovers

### Requirement: Progress reporting
While a run is active, the system SHALL expose live progress: phase (listing, transferring, finalizing), bytes and files transferred versus total when known, and the current file name. Updates SHALL be emitted at least once per second while data is moving.

#### Scenario: Pre-launch progress
- **GIVEN** the pre-launch sync is downloading 40 files
- **WHEN** the status window is visible
- **THEN** it shows the transferred/total file count and a progress bar that advances during the run

### Requirement: Interrupted runs recover automatically
If a run is interrupted (application quit, crash, power loss, kill), the next run SHALL attempt automatic recovery from the interruption. A resync SHALL be required only when recovery is impossible.

#### Scenario: Quit during sync
- **GIVEN** a sync is transferring files
- **WHEN** the user forcibly quits the application
- **THEN** the next run recovers and completes without requiring a resync

#### Scenario: Stale lock from crashed run
- **GIVEN** a previous run crashed and left its lock behind
- **WHEN** a new run starts more than 2 minutes later
- **THEN** the stale lock is treated as expired and the run proceeds

### Requirement: Guided resync
From the recovery screen, the user SHALL be able to run a resync. A dry-run preview SHALL run first and show what would change, and the user SHALL explicitly confirm the real run. After a successful resync, automatic syncing SHALL resume.

#### Scenario: Recover from NeedsResync
- **GIVEN** the last outcome is NeedsResync
- **WHEN** the user opens recovery, reviews the preview and confirms
- **THEN** the resync runs, the outcome becomes Success, and periodic syncing resumes

#### Scenario: User declines after preview
- **GIVEN** the preview is shown
- **WHEN** the user clicks Cancel
- **THEN** no files are changed and automatic syncing stays paused

### Requirement: Stalled run timeout
A run SHALL be terminated when it makes no progress for 30 minutes. No progress means none of the transferred bytes, checked files or completed transfers counters changed. The termination SHALL be classified as TransientError and logged. Long runs that keep making progress SHALL NOT be terminated.

#### Scenario: Hung network
- **GIVEN** a run's progress counters have not changed for 30 minutes
- **WHEN** the stall timeout elapses
- **THEN** the rclone process is terminated, the outcome is TransientError, and the next run recovers

#### Scenario: Large initial resync
- **GIVEN** an initial resync uploading 5 GB is still transferring after 45 minutes
- **WHEN** progress counters keep changing
- **THEN** the run is not terminated

### Requirement: Cross-OS filename hazard report
Before each sync, the system SHALL scan the vault for names that will not round-trip between Windows, macOS and Linux. Hazards are characters `: * ? " < > | \`, trailing dots or spaces, Windows reserved names (CON, PRN, AUX, NUL, COM1–9, LPT1–9), paths longer than 260 characters, and paths differing only by letter case or Unicode normalization, locally or on the remote. Hazards SHALL be reported but SHALL NOT be auto-renamed or block the sync.

#### Scenario: Colon in a filename on macOS
- **GIVEN** the vault on macOS contains `Meeting 10:30.md`
- **WHEN** a sync runs
- **THEN** the sync proceeds and the status view lists `Meeting 10:30.md` with the hint that Windows machines will see it under a substituted name

#### Scenario: Case-only collision
- **GIVEN** the vault contains `Notes/Idea.md` and `Notes/idea.md`
- **WHEN** the scan runs
- **THEN** both paths are reported as a case collision that will break on Windows and default macOS volumes

#### Scenario: Case-only collision on the remote
- **GIVEN** on macOS the local vault has `Notes/Idea.md` and the Google Drive folder holds both `Notes/Idea.md` and `Notes/idea.md`
- **WHEN** a sync completes
- **THEN** both remote paths are reported as a case collision, although the local folder can hold only one of them

#### Scenario: Unicode normalization collision on the remote
- **GIVEN** the remote holds `Café.md` once in composed (NFC) and once in decomposed (NFD) form
- **WHEN** a sync completes
- **THEN** both are reported as a normalization collision

#### Scenario: Backslash in a name from macOS or Linux
- **GIVEN** the vault on Linux contains `a\b.md`
- **WHEN** the scan runs
- **THEN** it is reported with the hint that Windows machines will see it under a substituted name

#### Scenario: Path too long for Windows
- **GIVEN** the vault contains a note whose path relative to the vault, joined to a typical Windows vault folder, is longer than 260 characters
- **WHEN** the scan runs
- **THEN** the note is reported as a long path that may fail on Windows

#### Scenario: Encoded names arriving on Windows
- **GIVEN** on Windows a synced file name contains a full-width character, including `＼`, that the sync engine may have substituted for a forbidden character
- **WHEN** the scan runs
- **THEN** the file is listed as "may have been renamed", with its probable original name, without asking the user to rename a name that is genuinely full-width

### Requirement: Path normalization
Vault and filter paths SHALL be stored and passed to the sync engine as absolute, normalized native paths: no trailing separator, no `.`/`..` segments, and no Windows extended-length prefix. Filter patterns SHALL always use `/` as separator regardless of OS.

#### Scenario: Windows path with trailing backslash
- **GIVEN** the user picked `C:\Users\me\Vault\` on Windows
- **WHEN** the path is saved
- **THEN** the stored path is `C:\Users\me\Vault`

### Requirement: Sync run logging
Each run SHALL produce a persistent log containing the full rclone output (secrets redacted) plus the classified outcome. Logs SHALL be retained for at least the last 50 runs of each vault or 14 days, whichever is more, with at most 2,000 runs in total (oldest pruned first, never a vault's last 50). Older logs SHALL be pruned automatically. A run history that cannot be read SHALL never be replaced by a history holding only the newest run.

#### Scenario: Log after failure
- **GIVEN** a run ended in AuthError
- **WHEN** the user opens Logs
- **THEN** the run is listed with outcome, time and duration, and its full output is viewable

#### Scenario: Frequent syncs
- **GIVEN** three vaults syncing every minute for 14 days
- **WHEN** a new run is recorded
- **THEN** the history holds at most 2,000 runs and each vault keeps at least its last 50

#### Scenario: History temporarily unreadable
- **GIVEN** the run history file cannot be read because another program holds it open
- **WHEN** a run ends
- **THEN** the existing history is not truncated, and the run is recorded once the history can be read again

#### Scenario: File name that looks like a secret
- **GIVEN** the vault contains `token=abc.md`, which is copied during a run
- **WHEN** the log is written and parsed
- **THEN** the log line still parses, so the copy is counted like any other file (its name may appear partly redacted, as it cannot be told apart from a secret), and real secrets in the output are still redacted

### Requirement: Independent sync baselines per vault
Each vault SHALL have its own sync baseline, lock and working state, so that resyncing, recovering or removing one vault never affects another, even when both are on the same account.

#### Scenario: Resync one vault
- **GIVEN** the vaults `Lavoro` and `Personale` on the same Dropbox account
- **WHEN** `Lavoro` is resynced after a safety stop
- **THEN** the next sync of `Personale` runs normally without a resync

### Requirement: Large files
Files of any size up to the provider's limit SHALL be synced with resumable chunked transfers, and a file above the provider's limit SHALL be reported for that file without failing the rest of the sync.

#### Scenario: 4 GB attachment
- **GIVEN** a 4 GB video in a Dropbox vault
- **WHEN** the vault syncs
- **THEN** the video is uploaded completely and the run succeeds

#### Scenario: File above the limit
- **GIVEN** a 300 GB file in a OneDrive vault
- **WHEN** the vault syncs
- **THEN** the other changes are synced, and the run reports that this file exceeds OneDrive's 250 GB limit

### Requirement: All-files-changed safety abort
When the sync engine aborts because every file on one side appears changed, the system SHALL classify the run as a SafetyStop with an explanation of this cause. It SHALL NOT retry or force the run automatically. The recovery screen SHALL offer "View log", "Restore from remote (resync)" and a separately confirmed "Sync anyway".

#### Scenario: Formatter plugin touched every note
- **GIVEN** a plugin rewrote every note in vault `Lavoro`
- **WHEN** a sync runs and the engine aborts because all files changed on Path1
- **THEN** the outcome is "Safety stop: every file changed", the user is notified, and nothing is uploaded until the user confirms "Sync anyway"

#### Scenario: Confirmed
- **GIVEN** the recovery screen shows an all-files-changed safety stop
- **WHEN** the user confirms "Sync anyway"
- **THEN** one sync runs with the engine's force option and automatic syncing resumes after it succeeds

### Requirement: Failure causes are matched on messages, not file names
When a run fails, the system SHALL determine the cause from the sync engine's messages only, never from the file or folder names they refer to.

#### Scenario: Note named like an error
- **GIVEN** the vault contains `Error 401 notes.md` and `Directory not found.md`, and the network drops during a run
- **WHEN** the run fails
- **THEN** the outcome is TransientError, not AuthError or ConfigError

### Requirement: Engine warnings at notice level are reported
Warnings that the sync engine emits at notice level, such as duplicate objects on Google Drive, SHALL be matched by the warning rules and shown to the user like other warnings.

#### Scenario: Duplicate names on Google Drive
- **GIVEN** the Drive folder holds two files named `Note.md` in the same folder
- **WHEN** a sync completes and the engine logs "Duplicate object found in source - ignoring"
- **THEN** the vault view shows a duplicate-files warning naming `Note.md`, with the hint to remove one copy on Drive

### Requirement: Filter matching agrees with the sync engine
Previews, hazard scans and conflict checks SHALL treat a path as excluded exactly when the sync engine's filters exclude it. Glob syntax SHALL follow the engine: a comma is literal outside `{}`; a pattern ending in `/` matches directories; a pattern ending in `/**` matches everything below; other patterns match file names.

#### Scenario: Comma in an exclusion
- **GIVEN** the user excluded `Notes, old/**`
- **WHEN** the preview counts files
- **THEN** `Notes 2024/a.md` is counted as synced, and only files below the folder `Notes, old` are excluded

#### Scenario: Pattern without slash
- **GIVEN** the user excluded `Archive`
- **WHEN** the hazard scan runs and `Archive/x:y.md` exists
- **THEN** `Archive/x:y.md` is scanned and reported, because the engine still syncs the folder `Archive`

#### Scenario: Directory pattern
- **GIVEN** the user excluded `Archive/`
- **WHEN** the preview counts files
- **THEN** files below `Archive` are not counted

### Requirement: A live sync process is never run twice
Before starting a sync, the system SHALL check whether a sync engine process from an earlier session still holds the vault's lock. If it does, the system SHALL stop that process before starting, and SHALL remove only locks whose process is no longer alive. On every platform the sync engine SHALL stop when the app exits, including on a crash or a forced quit.

#### Scenario: Relaunch after a forced quit
- **GIVEN** the app was force-quit while rclone was syncing vault `Lavoro`, and rclone kept running
- **WHEN** the app is relaunched and the pre-launch sync of `Lavoro` starts
- **THEN** the leftover rclone is stopped first, and only one bisync runs on `Lavoro`

#### Scenario: Crash on Windows
- **GIVEN** on Windows the app crashes while rclone is syncing
- **WHEN** the app process ends
- **THEN** the rclone process ends with it

### Requirement: Graceful stop on every platform
Cancel and Quit SHALL first ask the sync engine to stop cleanly and SHALL force-stop it only after the grace period, on Windows as on macOS and Linux.

#### Scenario: Cancel on Windows
- **GIVEN** on Windows a sync is transferring files
- **WHEN** the user clicks Cancel
- **THEN** rclone receives an interrupt, finishes or abandons the current file cleanly and releases its lock, and is force-stopped only if it is still running after the grace period

### Requirement: Baseline recorded from the run's configuration
When a resync or forced sync succeeds, the system SHALL record as the vault's baseline the configuration (local folder, remote folder, filters) that the run started with. Settings saved during the run SHALL be applied from the next run on.

#### Scenario: Exclusions changed during a resync
- **GIVEN** a resync of `Lavoro` is running
- **WHEN** the user adds an exclusion before it finishes
- **THEN** after the resync the vault is marked as needing a resync for the new filters, and the next run does not fail on a filters mismatch

### Requirement: Underlying cause of a failed run
When a run fails while applying changes, the system SHALL report the error that stopped it. When that error concerns one file and is not a network, login, rate-limit or storage problem, the cause SHALL name the file by its path in the vault, and SHALL come with the engine's own message and at least one suggested fix. The generic "baseline missing or out of date" cause SHALL be used only when the baseline is missing or the engine gives no other reason.

#### Scenario: Locked file
- **GIVEN** `Daily/today.md` is held open by another program that does not let anyone else read it
- **WHEN** a sync tries to upload it and fails
- **THEN** the reason given for `Daily/today.md` is that it cannot be read

#### Scenario: Name refused by the provider
- **GIVEN** Dropbox does not accept the name of `Daily/bad.md`
- **WHEN** a sync tries to upload it and fails
- **THEN** the reason given for `Daily/bad.md` is that the provider does not accept the name, and the advice is to rename it

#### Scenario: File named like an error
- **GIVEN** `Error 401 notes.md` cannot be read
- **WHEN** a sync tries to upload it and fails
- **THEN** the cause names `Error 401 notes.md` and the outcome is not AuthError

#### Scenario: Missing remote file is not a missing folder
- **GIVEN** a file disappears from the remote while a sync is downloading it
- **WHEN** the run fails with a "not found" error for that file
- **THEN** the cause names the file, and does not say that the vault's remote folder was not found

#### Scenario: Resync fails because of the login
- **GIVEN** the account's login has expired
- **WHEN** the user runs a guided resync and it fails
- **THEN** the outcome is AuthError with the cause "The account is no longer authorized"

### Requirement: A failing file does not stop the vault
When a sync or a resync fails because of one or more files, the system SHALL repeat it at once, and SHALL leave out the files that still fail so that every other change is synced in both directions, deletions included. A file left out SHALL NOT be deleted or overwritten on either side. There SHALL be at most four runs per requested sync, none of them forced. A run confirmed with "Confirm deletions" SHALL NOT be repeated.

#### Scenario: Problem gone at the second attempt
- **GIVEN** a file is locked for a moment and makes a sync fail
- **WHEN** the sync is repeated and the file is readable again
- **THEN** the sync ends in Success with that file synced, and no notification is shown

#### Scenario: File that stays locked
- **GIVEN** `Daily/today.md` stays unreadable, and other notes changed on both sides
- **WHEN** the vault syncs
- **THEN** the other changes are synced, the outcome is Success, the vault is not paused, and the next periodic sync takes place

#### Scenario: Note edited while another file is left out
- **GIVEN** `Daily/today.md` is left out, and `a.md` was synced by the previous run
- **WHEN** `a.md` is edited again and the vault syncs
- **THEN** `a.md` is synced without conflict copies

#### Scenario: Network error on one file
- **GIVEN** one file fails because it cannot be read and another because the network dropped
- **WHEN** the sync is repeated without the failing files
- **THEN** only the unreadable file is left out

#### Scenario: Baseline missing from the start
- **GIVEN** the vault's baseline files were deleted
- **WHEN** a sync runs
- **THEN** the outcome is NeedsResync after a single run, because a normal sync cannot recover

### Requirement: Files left out are tried again
A file left out of the syncs SHALL be tried again without any user action: at the first sync after it can be read, if it could not be read; after it is renamed, if the provider refuses its name; in any other case after it changes or after one hour. It SHALL also be tried again after the app restarts.

#### Scenario: Unlocked
- **GIVEN** `Daily/today.md` was left out because another program kept it locked
- **WHEN** the program closes it and the next periodic sync runs
- **THEN** `Daily/today.md` is synced and no longer reported

#### Scenario: Both sides changed meanwhile
- **GIVEN** `Daily/today.md` was left out after an edit on this computer, and differs from the cloud's copy
- **WHEN** it is synced again
- **THEN** no version is lost

### Requirement: Office lock files
Files whose name starts with `~$` SHALL never be synced, in every vault, and this SHALL NOT require a resync of existing vaults. Those already synced SHALL NOT be deleted.

#### Scenario: Document open in Word
- **GIVEN** an existing Dropbox vault, and Word has `Daily/report.docx` open, so `Daily/~$report.docx` exists
- **WHEN** the vault syncs
- **THEN** `Daily/report.docx` is synced, `Daily/~$report.docx` is not, and nothing is reported

### Requirement: Result of a repeated sync
The result of the last run SHALL become the result of the requested sync. When a repeated run cannot recover the baseline or stops for safety, the earlier cause SHALL be reported instead. Conflicts found by any run SHALL be kept, and every run SHALL appear in the run history.

#### Scenario: Nothing to recover from
- **GIVEN** a sync fails on an unreadable file and no backup of the baseline exists
- **WHEN** the repeated run reports that the baseline is missing
- **THEN** the vault is paused with outcome NeedsResync and the cause names the unreadable file

#### Scenario: Cancelled while repeating
- **GIVEN** a repeated run is in progress
- **WHEN** the user cancels it or quits the app
- **THEN** the outcome is Cancelled, the vault is not paused, and the next sync recovers

#### Scenario: Conflicts of the first run
- **GIVEN** a sync keeps both versions of `Note.md` and then fails on another file
- **WHEN** the repeated run succeeds
- **THEN** the conflict on `Note.md` is still listed for the vault

### Requirement: Recovery right after a resync
A successful resync SHALL be followed by one normal sync, so that a backup of the baseline exists from the start.

#### Scenario: First sync after a resync fails on a file
- **GIVEN** a vault has just completed its first resync
- **WHEN** the next sync finds a file that cannot be read
- **THEN** the file is left out and the vault keeps syncing, without another resync

### Requirement: Automatic resume
A vault paused with NeedsResync SHALL sync again without user action one hour after its last run and when the app starts, unless its baseline is known to be missing or its first resync never completed. Vaults paused for any other reason SHALL stay paused until the user acts.

#### Scenario: Nobody noticed the pause
- **GIVEN** a vault was paused because a sync did not finish
- **WHEN** one hour passes and the problem is gone
- **THEN** the vault syncs and is no longer paused

#### Scenario: Paused by an earlier version
- **GIVEN** an earlier version paused a vault with the generic "baseline missing or out of date" cause
- **WHEN** the updated app starts
- **THEN** the vault is no longer paused, and it syncs at its next scheduled time

#### Scenario: Baseline missing
- **GIVEN** a vault is paused because its baseline is missing
- **WHEN** one hour passes or the app restarts
- **THEN** the vault stays paused, because only a resync confirmed by the user helps
