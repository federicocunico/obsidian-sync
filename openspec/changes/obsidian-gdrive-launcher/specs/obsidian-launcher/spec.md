# Spec Delta

## Purpose

Orchestrates the launcher's standard startup: pre-launch sync and opening Obsidian on the configured vault. It then watches the Obsidian process, syncing periodically while Obsidian runs and pushing a final sync when it exits.

## ADDED Requirements

### Requirement: Standard launch sequence
For an initialized configuration, startup SHALL run the pre-launch sync and then open Obsidian on the vault. The new-version check (updater-ci) runs in the background and SHALL NOT delay these steps. A status window SHALL show the current step, and it SHALL hide automatically after Obsidian is opened.

#### Scenario: Happy path
- **GIVEN** an initialized configuration, network available, no update available
- **WHEN** the launcher starts
- **THEN** the status window shows "Syncing" with progress, then Obsidian opens on the vault and the status window hides while the tray icon remains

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
Before opening Obsidian, the system SHALL verify that the `obsidian://` handler is available. It SHALL also verify that the vault path is registered in Obsidian's vault list (`obsidian.json`), because `obsidian://open?path=` cannot open an unlisted folder. While Obsidian is not running, the system SHALL register the vault itself, keeping every other entry and a backup of the previous file; it SHALL NOT write the file while Obsidian runs. If either check fails, it SHALL show guidance instead of failing silently.

#### Scenario: Obsidian not installed
- **GIVEN** Obsidian is not installed
- **WHEN** the launcher tries to open it
- **THEN** a message explains that Obsidian is required and offers a link to obsidian.md, and syncing continues to work

#### Scenario: Vault not yet registered, Obsidian closed
- **GIVEN** Obsidian is installed and closed, and has never opened this vault folder
- **WHEN** the launcher tries to open it
- **THEN** the vault is added to `obsidian.json` (the previous file kept as `obsidian.json.bak`) and Obsidian opens on it

#### Scenario: Vault not yet registered, Obsidian running
- **GIVEN** Obsidian is running and has never opened this vault folder
- **WHEN** the launcher tries to open it
- **THEN** no `obsidian://` link is sent (it would fail), and the user is told to quit Obsidian and retry, or to use "Open folder as vault" for this path, which is offered for copying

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

### Requirement: Periodic sync
While automatic syncing is not paused, the system SHALL request a sync of each vault every configured "open" interval while Obsidian is running, and every configured "closed" interval while it is not (each 1–120 minutes per vault, default 5), counted from the end of the previous run.

#### Scenario: Interval elapses
- **GIVEN** Obsidian is running, the interval is 5 minutes, and the last sync ended at 10:00
- **WHEN** the clock reaches 10:05
- **THEN** a sync is requested

#### Scenario: Obsidian not running
- **GIVEN** Obsidian has been closed, the closed interval is 30 minutes, and the final sync ended at 10:00
- **WHEN** the clock reaches 10:05
- **THEN** no sync is requested
- **WHEN** the clock reaches 10:30
- **THEN** a sync is requested, so the local copy picks up changes made on other computers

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
