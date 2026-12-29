# Spec Delta

## MODIFIED Requirements

### Requirement: Recovery screen
When the outcome is NeedsResync, SafetyStop, AuthError, QuotaExceeded or ConfigError, a recovery screen SHALL explain the cause and the consequence (automatic sync paused or not). It SHALL offer only the actions relevant to that outcome. For NeedsResync it SHALL also show the suggested fixes and the engine's message.

#### Scenario: Recovery for NeedsResync
- **GIVEN** the outcome is NeedsResync because the baseline is missing
- **WHEN** the recovery screen opens
- **THEN** it offers "View log", "Preview resync" and, after preview, "Run resync", and does not offer "Try again"

#### Scenario: Recovery after a file could not be synced
- **GIVEN** the outcome is NeedsResync because `Daily/today.md` could not be synced
- **WHEN** the recovery screen opens
- **THEN** it names `Daily/today.md`, shows the engine's message and the fixes, and offers "Try again", "Preview resync" and "View log"

#### Scenario: Recovery for AuthError
- **GIVEN** the outcome is AuthError on a user-login profile
- **WHEN** the recovery screen opens
- **THEN** it offers "Log in again" and "View log" and does not offer resync

#### Scenario: Recovery for SafetyStop
- **GIVEN** the outcome is SafetyStop
- **WHEN** the recovery screen opens
- **THEN** it shows how many deletions were blocked on which side and offers "View log", "Restore from remote (resync)" and a separately confirmed "Confirm deletions"

## ADDED Requirements

### Requirement: Try again after a failed sync
For a vault paused with NeedsResync, the recovery screen SHALL offer "Try again" unless the baseline is known to be missing or the vault never completed its first resync. "Try again" SHALL resume the vault and run a normal sync. Next to it, the screen SHALL say that a resync keeps only the newer copy of files that differ.

#### Scenario: Try again succeeds
- **GIVEN** a vault is paused because a file could not be synced, and the user fixed the file
- **WHEN** the user clicks "Try again" and the sync succeeds
- **THEN** the vault is no longer paused and periodic syncing resumes, without a resync

#### Scenario: Try again fails
- **GIVEN** a vault is paused because a file could not be synced
- **WHEN** the user clicks "Try again" and the sync fails for the same reason
- **THEN** the vault is paused again and the recovery screen shows the cause

### Requirement: Files not synced
The vault's card and page SHALL show how many files the last sync left out, for as long as it leaves any out. The page SHALL list each one with the reason. One notification SHALL be shown when files are left out for the first time, and none at the following syncs.

#### Scenario: One file left out
- **GIVEN** a sync left out `Daily/today.md` and synced everything else
- **WHEN** the user opens the vault's page
- **THEN** the badge says "1 file not synced", and the file is listed with the reason

#### Scenario: Still locked at the next sync
- **GIVEN** the user was notified that `Daily/today.md` was not synced
- **WHEN** the next periodic sync leaves it out again
- **THEN** no notification is shown and the badge stays
