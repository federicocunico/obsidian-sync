## MODIFIED Requirements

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

## ADDED Requirements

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
