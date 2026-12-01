# Spec Delta

## MODIFIED Requirements

### Requirement: Tray icon and menu
While running, the system SHALL show a tray icon (Windows notification area, macOS menu bar) whose menu contains in order: an overall status (non-clickable unless action is needed), one submenu per vault (its status, "Open in Obsidian", "Sync now"), "Sync all", "Open Obsidian Manager", "Logs", "Quit". On macOS the app SHALL NOT show a Dock icon while only the tray is active.

#### Scenario: Menu contents
- **GIVEN** the library contains `Lavoro` and `Personale`
- **WHEN** the user opens the tray menu
- **THEN** it shows the overall status, a submenu for `Lavoro` and one for `Personale`, then "Sync all", "Open Obsidian Manager", "Logs" and "Quit", in that order

#### Scenario: macOS menu-bar-only
- **GIVEN** the app is running on macOS with no window open
- **WHEN** the user looks at the Dock
- **THEN** no app icon is shown in the Dock and the menu bar icon is visible

### Requirement: Status reflects sync state
The tray icon SHALL visually distinguish the states idle-OK, syncing, warning (conflicts, hazards, transient failures) and error (needs action), using the most severe state among all vaults. Each vault's entry SHALL show its last outcome and local time, e.g. "Lavoro — 14:32 ✓" or "Personale — needs attention".

#### Scenario: Syncing state
- **GIVEN** the app is idle
- **WHEN** a sync of any vault starts
- **THEN** the icon switches to the syncing variant and that vault's entry reads "Syncing…", reverting to the outcome state when the run ends

#### Scenario: Error state persists
- **GIVEN** the last outcome of `Personale` was NeedsResync and `Lavoro` is fine
- **WHEN** the user opens the menu
- **THEN** the icon shows the error variant, the overall status reads "1 vault needs attention", and the `Personale` entry reads "Sync paused — action required"

### Requirement: Tray actions
A vault's "Sync now" SHALL request a manual sync of that vault and is disabled while that vault is paused for recovery. "Sync all" SHALL request a sync of every vault that is not paused. A vault's "Open in Obsidian" SHALL open it without syncing first when Obsidian is already running, and otherwise run that vault's pre-launch sync first. "Open Obsidian Manager" and "Logs" SHALL open the main window on the right screen and focus it if already open.

#### Scenario: Sync now while paused
- **GIVEN** `Personale` is paused because its outcome is NeedsResync
- **WHEN** the user opens its submenu
- **THEN** "Sync now" is disabled and the status entry links to its recovery screen

#### Scenario: Settings already open
- **GIVEN** the main window is open behind other windows
- **WHEN** the user clicks "Open Obsidian Manager" in the tray
- **THEN** the existing window is focused and no second window is created

### Requirement: Settings window
The main window SHALL let the user manage accounts (connect, re-login, change the vault root, disconnect) and vaults (open, remove from the library, change the local folder, the sync interval and the extra exclusions). It SHALL show the app version, the bundled sync engine version and the unofficial notice. Changes that alter a vault's sync baseline SHALL trigger that vault's guided resync before saving takes effect.

#### Scenario: Change interval only
- **GIVEN** the interval of `Lavoro` is 5 minutes
- **WHEN** the user sets it to 15 and saves
- **THEN** the next periodic sync of `Lavoro` is scheduled 15 minutes after its last run, with no resync required

#### Scenario: Change vault path
- **GIVEN** `Lavoro` is syncing normally
- **WHEN** the user picks a different local folder for it and saves
- **THEN** automatic syncing of `Lavoro` pauses and the guided preview and resync run for the new folder before it takes effect

## ADDED Requirements

### Requirement: Vault library view
The main window SHALL open on the vault library: one card per vault with its name, provider and account, last sync result and time, size, and the actions "Open in Obsidian", "Sync now", "Show in folder" and "Settings". An "Add vault" action SHALL lead to the vault browser, or to "Connect an account" when none is connected.

#### Scenario: Library at a glance
- **GIVEN** the library contains `Lavoro` (Dropbox, synced 14:32) and `Universita` (OneDrive, syncing)
- **WHEN** the main window opens
- **THEN** both cards are shown with their provider, state and actions, and an "Add vault" action is available

#### Scenario: No account yet
- **GIVEN** no account is connected
- **WHEN** the user clicks "Add vault"
- **THEN** the "Connect an account" screen opens
