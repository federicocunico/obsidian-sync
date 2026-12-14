# obsidian-launcher Specification

## Purpose

Orchestrates the launcher's standard startup: pre-launch sync and opening Obsidian on the configured vault. It then watches the Obsidian process, syncing periodically while Obsidian runs and pushing a final sync when it exits.

## Requirements

### Requirement: Standard launch sequence
For an initialized library, startup SHALL run the pre-launch sync of the last used vault and then open Obsidian on it; the other opened vaults SHALL be synced afterwards in the background. The new-version check runs in the background and SHALL NOT delay these steps. A status window SHALL show the current step, and it SHALL hide automatically after Obsidian is opened.

#### Scenario: Happy path
- **GIVEN** an initialized library whose last used vault is `Lavoro`, network available, no update available
- **WHEN** the app starts
- **THEN** the status window shows "Syncing Lavoro" with progress, then Obsidian opens on `Lavoro` and the status window hides while the tray icon remains

#### Scenario: Other vaults synced afterwards
- **GIVEN** the library also contains `Personale`
- **WHEN** Obsidian has been opened on `Lavoro`
- **THEN** `Personale` is synced in the background without opening it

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
The system SHALL open Obsidian on a chosen vault of the library through the `obsidian://open?path=<percent-encoded absolute vault path>` URI. All reserved characters SHALL be encoded, including spaces, `#`, `&`, `%`, and on Windows the drive colon and backslashes. The chosen vault SHALL become the last used vault.

#### Scenario: Path with spaces and special characters
- **GIVEN** the vault path is `/Users/me/My Notes #1`
- **WHEN** Obsidian is opened
- **THEN** the URI used is `obsidian://open?path=%2FUsers%2Fme%2FMy%20Notes%20%231`

#### Scenario: Windows path
- **GIVEN** the vault path is `C:\Users\me\Vault`
- **WHEN** Obsidian is opened
- **THEN** the URI used is `obsidian://open?path=C%3A%5CUsers%5Cme%5CVault`

#### Scenario: Open another vault
- **GIVEN** Obsidian is open on `Lavoro`
- **WHEN** the user clicks "Open in Obsidian" on `Personale`
- **THEN** `Personale` is synced if Obsidian was not using it, then opened, and becomes the last used vault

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

### Requirement: Periodic sync while Obsidian is open
While Obsidian is running, the system SHALL request a sync of every opened vault that is not paused, each at its own interval counted from the end of that vault's previous run. Periodic syncing SHALL stop while Obsidian is not running.

#### Scenario: Interval elapses
- **GIVEN** Obsidian is running, the interval is 5 minutes, and the last sync of `Lavoro` ended at 10:00
- **WHEN** the clock reaches 10:05
- **THEN** a sync of `Lavoro` is requested

#### Scenario: Obsidian not running
- **GIVEN** Obsidian has been closed and the final syncs completed
- **WHEN** further intervals elapse
- **THEN** no periodic sync is requested until Obsidian runs again or the user clicks "Sync now"

### Requirement: Final sync on Obsidian exit
When Obsidian transitions from running to closed, the system SHALL run a final sync of every opened vault that is not paused, and notify the user only for those that fail. The app SHALL stay in the tray afterwards.

#### Scenario: User closes Obsidian
- **GIVEN** Obsidian is running and the library contains `Lavoro` and `Personale`
- **WHEN** the closure is confirmed by monitoring
- **THEN** a final sync of each vault runs, the tray status updates to their results, and the app stays in the tray

#### Scenario: Final sync fails
- **GIVEN** the user quits Obsidian while offline
- **WHEN** the final sync of `Lavoro` ends in TransientError
- **THEN** a notification says the local changes of `Lavoro` are not yet uploaded, and that vault is retried each interval until it succeeds or the user quits the app

### Requirement: Relaunch from the launcher shortcut
If the app is started while an instance is already running, the existing instance SHALL handle the request and no second instance SHALL remain. If Obsidian is not running, it SHALL run the pre-launch sync of the last used vault and then open Obsidian; if Obsidian is running, it SHALL show the vault library.

#### Scenario: Double-click shortcut while in tray
- **GIVEN** the app is idle in the tray and Obsidian is closed
- **WHEN** the user starts the app again from its shortcut
- **THEN** the second process exits, and the running instance shows the status window, syncs the last used vault, and opens Obsidian on it

### Requirement: Merged open requests share the pending sync
When the user asks to open a vault whose pre-launch sync is already pending or running, the request SHALL wait for that sync and act on its outcome, as the first request does. It SHALL NOT be treated as a failure.

#### Scenario: Open clicked twice
- **GIVEN** the user clicked "Open" for `Lavoro` and its pre-launch sync is running
- **WHEN** the user clicks "Open" for `Lavoro` again
- **THEN** Obsidian opens once on `Lavoro` after the sync succeeds, and the recovery screen is not shown

### Requirement: Vault paths compared after resolving links and normalization
Whenever the system compares a vault's local folder with a path from Obsidian's vault list, it SHALL compare them after resolving symbolic links and aliases and normalizing Unicode. Letter case SHALL be ignored only on case-insensitive filesystems. This applies to checking whether a vault is open, whether it is registered, and to unregistering it.

#### Scenario: Vault opened through a symlink
- **GIVEN** on macOS `~/Documents` is a symbolic link, and Obsidian has `~/Documents/Lavoro` open while the library stores its resolved path
- **WHEN** the user asks to delete `Lavoro`'s local files
- **THEN** the vault is recognized as open in Obsidian and the deletion is refused until it is closed

#### Scenario: Not registered twice
- **GIVEN** Obsidian's vault list holds `Lavoro` under a path with a different Unicode normalization than the stored one
- **WHEN** the user opens `Lavoro` from the app
- **THEN** no second entry is added to Obsidian's vault list
