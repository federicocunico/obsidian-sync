# Spec Delta

## MODIFIED Requirements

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

## ADDED Requirements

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
