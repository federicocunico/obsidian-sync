# Spec Delta

## Purpose

Orchestrates the launcher's standard startup: update check, pre-launch sync, and opening Obsidian on the configured vault. It then watches the Obsidian process, syncing periodically while Obsidian runs and pushing a final sync when it exits.

## ADDED Requirements

### Requirement: Standard launch sequence
For an initialized configuration, startup SHALL run in this order: (1) update check, (2) pre-launch sync, (3) open Obsidian on the vault. A status window SHALL show the current step, and it SHALL hide automatically after Obsidian is opened.

#### Scenario: Happy path
- **GIVEN** an initialized configuration, network available, no update available
- **WHEN** the launcher starts
- **THEN** the status window shows "Checking for updates", then "Syncing" with progress, then Obsidian opens on the vault and the status window hides while the tray icon remains

#### Scenario: Update installed first
- **GIVEN** a newer signed release is available
- **WHEN** the launcher starts
- **THEN** the update is installed and the application restarts, and the pre-launch sync and Obsidian launch happen only in the restarted version

### Requirement: Pre-launch sync failure handling
If the pre-launch sync does not end in Success or SuccessWithConflicts, the system SHALL NOT open Obsidian automatically. It SHALL show the cause with the actions "Retry", "Open Obsidian anyway", and "View log", plus "Recover" when the outcome is NeedsResync or SafetyStop.

#### Scenario: Offline at startup
- **GIVEN** the machine is offline
- **WHEN** the pre-launch sync ends in TransientError
- **THEN** Obsidian is not opened automatically, the cause "Network unreachable" is shown, and choosing "Open Obsidian anyway" opens the vault and enables periodic sync retries

#### Scenario: Conflicts at startup
- **GIVEN** the pre-launch sync ends in SuccessWithConflicts
- **WHEN** the run completes
- **THEN** Obsidian is opened and a notification lists the conflicted files

### Requirement: Open Obsidian on the configured vault
The system SHALL open Obsidian through the `obsidian://open?path=<percent-encoded absolute vault path>` URI. All reserved characters SHALL be encoded, including spaces, `#`, `&`, `%`, and on Windows the drive colon and backslashes.

#### Scenario: Path with spaces and special characters
- **GIVEN** the vault path is `/Users/me/My Notes #1`
- **WHEN** Obsidian is opened
- **THEN** the URI used is `obsidian://open?path=%2FUsers%2Fme%2FMy%20Notes%20%231`

#### Scenario: Windows path
- **GIVEN** the vault path is `C:\Users\me\Vault`
- **WHEN** Obsidian is opened
- **THEN** the URI used is `obsidian://open?path=C%3A%5CUsers%5Cme%5CVault`

### Requirement: Obsidian installation and vault registration check
Before opening Obsidian, the system SHALL verify that the `obsidian://` handler is available. It SHALL also verify, without modifying any Obsidian file, that the vault path is registered in Obsidian's vault list. If either check fails, it SHALL show guidance instead of failing silently.

#### Scenario: Obsidian not installed
- **GIVEN** Obsidian is not installed
- **WHEN** the launcher tries to open it
- **THEN** a message explains that Obsidian is required and offers a link to obsidian.md, and syncing continues to work

#### Scenario: Vault not yet registered in Obsidian
- **GIVEN** Obsidian is installed but has never opened this vault folder
- **WHEN** the launcher tries to open it
- **THEN** the user is told to use "Open folder as vault" in Obsidian once for this path, the path is offered for copying, and Obsidian is opened

### Requirement: Obsidian process monitoring
While the launcher runs, the system SHALL detect whether the Obsidian desktop application is running by polling the OS process list at most every 5 seconds, matching only Obsidian's main executable. Obsidian is considered closed only after two consecutive polls find it absent.

#### Scenario: Obsidian started outside the launcher
- **GIVEN** the launcher is idle in the tray
- **WHEN** the user opens Obsidian from its own shortcut
- **THEN** the launcher detects Obsidian as running within 10 seconds and starts periodic syncing

#### Scenario: Brief restart of Obsidian
- **GIVEN** Obsidian restarts itself (e.g. after its own update) and is absent for only one poll
- **WHEN** monitoring continues
- **THEN** no final sync is triggered by that gap

### Requirement: Periodic sync while Obsidian is open
While Obsidian is running and automatic syncing is not paused, the system SHALL request a sync every configured interval, counted from the end of the previous run. Periodic syncing SHALL stop while Obsidian is not running.

#### Scenario: Interval elapses
- **GIVEN** Obsidian is running, the interval is 5 minutes, and the last sync ended at 10:00
- **WHEN** the clock reaches 10:05
- **THEN** a sync is requested

#### Scenario: Obsidian not running
- **GIVEN** Obsidian has been closed and the final sync completed
- **WHEN** further intervals elapse
- **THEN** no periodic sync is requested until Obsidian runs again or the user clicks "Sync now"

### Requirement: Final sync on Obsidian exit
When Obsidian transitions from running to closed, the system SHALL run a final sync to push the latest changes and notify the user only if it fails. The launcher SHALL stay in the tray afterwards.

#### Scenario: User closes Obsidian
- **GIVEN** Obsidian is running and the user quits it
- **WHEN** the closure is confirmed by monitoring
- **THEN** a final sync runs, the tray status updates to its result, and the launcher stays in the tray

#### Scenario: Final sync fails
- **GIVEN** the user quits Obsidian while offline
- **WHEN** the final sync ends in TransientError
- **THEN** a notification says local changes are not yet uploaded, and the sync is retried each interval until it succeeds or the user quits the launcher

### Requirement: Relaunch from the launcher shortcut
If the launcher is started while an instance is already running, the existing instance SHALL handle the request and no second instance SHALL remain. If Obsidian is not running, it SHALL run the pre-launch sync and then open Obsidian; if Obsidian is running, it SHALL bring Obsidian to the vault.

#### Scenario: Double-click shortcut while in tray
- **GIVEN** the launcher is idle in the tray and Obsidian is closed
- **WHEN** the user starts the launcher again from its shortcut
- **THEN** the second process exits, and the running instance shows the status window, syncs, and opens Obsidian
