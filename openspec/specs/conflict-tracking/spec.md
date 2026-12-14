# conflict-tracking Specification

## Purpose

Keeps track of each vault's unresolved conflict copies: how they are detected, stored, shown and cleared, so that a conflict stays visible until the user resolves it.

## Requirements

### Requirement: Unresolved conflicts persist until resolved
For each vault the system SHALL keep a list of unresolved conflicts: the original note's vault-relative path and its conflict copies. A conflict SHALL remain listed, across runs and app restarts, for as long as at least one of its conflict copies exists in the local vault folder.

#### Scenario: Next successful run does not hide a conflict
- **GIVEN** a run of vault `Lavoro` produced conflict copies `Note.conflict1.md` and `Note.conflict2.md`
- **WHEN** the next periodic run succeeds with no new conflicts
- **THEN** the vault view still lists `Note.md` with both copies as unresolved

#### Scenario: Survives an app restart
- **GIVEN** vault `Lavoro` has one unresolved conflict
- **WHEN** the user quits and restarts the app
- **THEN** the conflict is still listed for `Lavoro`

### Requirement: Conflicts clear when the copies are gone
The system SHALL re-check unresolved conflicts against the local vault folder at the end of every run of that vault and whenever the vault view is opened. A conflict SHALL be removed from the list once none of its copies exists. Copies that still exist SHALL keep the conflict listed with only those copies.

#### Scenario: User merges and deletes the copies
- **GIVEN** `Note.md` is listed with `Note.conflict1.md` and `Note.conflict2.md`
- **WHEN** the user merges the text into `Note.md`, deletes both copies, and the next run completes
- **THEN** the conflict is no longer listed and the vault's status is no longer a warning

#### Scenario: One copy left
- **GIVEN** `Note.md` is listed with two copies
- **WHEN** the user deletes `Note.conflict2.md` only and opens the vault view
- **THEN** `Note.md` is still listed, with `Note.conflict1.md` only

### Requirement: Conflict detection does not rely on modification times
The system SHALL detect conflicts produced by a run from the sync engine's output and, as a fallback, from the conflict copies present in the vault after the run that were not present before it. File modification times SHALL NOT decide whether a copy is new.

#### Scenario: Copies keep their original modification time
- **GIVEN** a run renames `Note.md` to `Note.conflict1.md` and downloads `Note.conflict2.md`, both with modification times earlier than the run start
- **WHEN** the run's output cannot be attributed to a conflict
- **THEN** the fallback still lists `Note.md` as conflicted with both copies

#### Scenario: Editing an old copy during a run
- **GIVEN** `Old.conflict1.md` existed before the run and the user edits it while the run is in progress
- **WHEN** the run ends without conflicts in its output
- **THEN** no new conflict is reported for that run

### Requirement: Conflict paths are vault-relative
Every listed conflict and copy SHALL be shown with its path relative to the vault root, using `/` as separator on every platform. The path SHALL be exact for any file or folder name, including names that contain " - ", spaces, non-ASCII characters, or a remote root that contains " - ".

#### Scenario: Name containing a dash separator
- **GIVEN** `Work - Projects/Meeting - 2026-12-14.md` was edited on both sides
- **WHEN** the run resolves the conflict
- **THEN** the conflict is listed as `Work - Projects/Meeting - 2026-12-14.md` with copies `Work - Projects/Meeting - 2026-12-14.conflict1.md` and `…conflict2.md`

#### Scenario: Two conflicts with the same name ending
- **GIVEN** `X - Notes.md` and `Y - Notes.md` were both edited on both sides
- **WHEN** the run resolves the conflicts
- **THEN** two separate conflicts are listed, each with its own two copies

#### Scenario: Windows local root
- **GIVEN** on Windows the vault is `C:\Users\me\Vault` and `sub\Note.md` conflicts
- **WHEN** the run resolves it
- **THEN** the copies are listed as `sub/Note.conflict1.md` and `sub/Note.conflict2.md`

### Requirement: Conflicts from a failed run are kept
When a run creates conflict copies and then ends in a non-success outcome, its conflicts SHALL still be added to the unresolved list. The user SHALL be notified of them, separately from the failure.

#### Scenario: Network drops after the renames
- **GIVEN** a run renamed `Note.md` into two conflict copies
- **WHEN** the run then ends in TransientError
- **THEN** `Note.md` is listed as an unresolved conflict and a conflict notification is shown, even though transient failures alone are not notified

### Requirement: Unresolved conflicts drive the warning state
A vault with at least one unresolved conflict SHALL be shown in the warning state in the tray, the library and the vault view. A run outcome that is more severe SHALL take precedence. The vault view SHALL list every unresolved conflict with its copies.

#### Scenario: Tray after a later success
- **GIVEN** vault `Lavoro` has one unresolved conflict and its last run succeeded
- **WHEN** the user opens the tray menu
- **THEN** the icon shows the warning variant and the `Lavoro` entry mentions conflicts
