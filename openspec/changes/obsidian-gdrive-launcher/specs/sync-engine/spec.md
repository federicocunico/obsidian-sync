# Spec Delta

## Purpose

Performs two-way synchronization between the local vault and the bound remote folder by running the bundled rclone `bisync`. It guarantees a single run at a time, never silently overwrites diverging edits, and reports every outcome in a way the user can act on.

## ADDED Requirements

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
At most one rclone process SHALL run at any time for the application, covering syncs, previews, validations and resyncs. Requests arriving during a run SHALL be coalesced: periodic ticks are dropped, while at most one manual or final-sync request is queued and runs right after the current run.

#### Scenario: Periodic tick during a run
- **GIVEN** a sync is in progress
- **WHEN** the periodic timer fires
- **THEN** no second rclone process starts and the tick is recorded as skipped

#### Scenario: Manual sync during a run
- **GIVEN** a sync is in progress
- **WHEN** the user clicks "Sync now" twice
- **THEN** exactly one additional sync runs after the current one finishes

#### Scenario: Obsidian closes during a periodic sync
- **GIVEN** a periodic sync is in progress
- **WHEN** Obsidian exits
- **THEN** a final sync runs immediately after the current sync finishes

### Requirement: Default exclusion filters
Every sync SHALL apply a filters file that excludes, at minimum: `.obsidian/workspace.json`, `.obsidian/workspace-mobile.json`, the vault-root `.trash/` folder, `.DS_Store` at any depth, and `Thumbs.db` at any depth. The user SHALL be able to add extra exclusion patterns in Settings.

#### Scenario: Workspace file not synced
- **GIVEN** `.obsidian/workspace.json` changed locally
- **WHEN** a sync completes
- **THEN** the file is neither uploaded nor overwritten from the remote

#### Scenario: Nested OS metadata excluded
- **GIVEN** `attachments/img/.DS_Store` exists locally
- **WHEN** a sync completes
- **THEN** the file is not uploaded

### Requirement: Filter change requires resync
When the effective filters change (user edits exclusions), the system SHALL pause automatic syncing and require a guided resync before resuming. Syncing with changed filters against the old baseline is not permitted.

#### Scenario: User adds an exclusion
- **GIVEN** the vault is syncing normally
- **WHEN** the user adds `*.pdf` to the exclusions and saves
- **THEN** automatic sync pauses and the user is guided to preview and run a resync

### Requirement: Conflicts never overwrite silently
When the same file changed on both sides since the last sync, neither version SHALL overwrite the other. Both SHALL be kept as copies renamed with a numbered conflict suffix and synced to both sides. The system SHALL notify the user listing the affected files.

#### Scenario: Edit on two machines
- **GIVEN** `Daily/2026-11-29.md` was edited on machine A (already synced) and differently on machine B since B's last sync
- **WHEN** machine B syncs
- **THEN** both versions exist afterwards as conflict-suffixed files on both sides, no edit is lost, and machine B shows a notification naming `Daily/2026-11-29.md`

#### Scenario: Conflicts listed in status
- **GIVEN** a sync produced conflicts
- **WHEN** the user opens the status or log view
- **THEN** each conflicted path and its conflict copies are listed

### Requirement: Mass-deletion safety guard
The system SHALL abort a sync that would delete more than 50% of the files on either side. It SHALL report the abort as a safety stop, and SHALL NOT retry or force it automatically. Only an explicit user confirmation from the recovery screen SHALL allow forcing it.

#### Scenario: Vault folder emptied
- **GIVEN** the local vault previously had 1,000 files and now has 0
- **WHEN** a sync runs
- **THEN** no remote file is deleted, the outcome is "Safety stop: too many deletions", and the user is notified with options "View log", "Restore from remote (resync)" and "Confirm deletions"

### Requirement: Outcome classification
Every run SHALL end in exactly one of: Success, SuccessWithConflicts, NeedsResync, SafetyStop, AuthError, QuotaExceeded, TransientError, ConfigError, Cancelled, or EngineError. Classification SHALL use the process exit status and the run's output, and SHALL be recorded with start time, duration and transfer counts.

#### Scenario: Clean sync
- **GIVEN** both sides have changes that do not overlap
- **WHEN** the run exits successfully with no conflicts
- **THEN** the outcome is Success with upload/download counts recorded

#### Scenario: Critical bisync error
- **GIVEN** the bisync baseline is missing or corrupt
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
Before each sync, the system SHALL scan the vault for names that will not round-trip between Windows and macOS. Hazards are characters `: * ? " < > |`, trailing dots or spaces, Windows reserved names (CON, PRN, AUX, NUL, COM1–9, LPT1–9), and paths differing only by letter case. Hazards SHALL be reported but SHALL NOT be auto-renamed or block the sync.

#### Scenario: Colon in a filename on macOS
- **GIVEN** the vault on macOS contains `Meeting 10:30.md`
- **WHEN** a sync runs
- **THEN** the sync proceeds and the status view lists `Meeting 10:30.md` with the hint that Windows machines will see it under a substituted name

#### Scenario: Case-only collision
- **GIVEN** the vault contains `Notes/Idea.md` and `Notes/idea.md`
- **WHEN** the scan runs
- **THEN** both paths are reported as a case collision that will break on Windows and default macOS volumes

#### Scenario: Encoded names arriving on Windows
- **GIVEN** on Windows a synced file name contains a substituted (full-width) character produced by the sync engine for a forbidden character
- **WHEN** the scan runs
- **THEN** the file is listed with its original remote name so the user can rename it at the source

### Requirement: Path normalization
Vault and filter paths SHALL be stored and passed to the sync engine as absolute, normalized native paths: no trailing separator, no `.`/`..` segments, and no Windows extended-length prefix. Filter patterns SHALL always use `/` as separator regardless of OS.

#### Scenario: Windows path with trailing backslash
- **GIVEN** the user picked `C:\Users\me\Vault\` on Windows
- **WHEN** the path is saved
- **THEN** the stored path is `C:\Users\me\Vault`

### Requirement: Sync run logging
Each run SHALL produce a persistent log containing the full rclone output (secrets redacted) plus the classified outcome. Logs SHALL be retained for at least the last 50 runs or 14 days, whichever is more, and older logs SHALL be pruned automatically.

#### Scenario: Log after failure
- **GIVEN** a run ended in AuthError
- **WHEN** the user opens Logs
- **THEN** the run is listed with outcome, time and duration, and its full output is viewable
