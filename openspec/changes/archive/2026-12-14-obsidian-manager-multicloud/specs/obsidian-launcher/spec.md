# Spec Delta

## MODIFIED Requirements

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

## RENAMED Requirements

- FROM: `### Requirement: Periodic sync`
- TO: `### Requirement: Periodic sync while Obsidian is open`
