# tray-ui Specification

## Purpose

Provides the launcher's user-facing surfaces on Windows and macOS: the system tray icon and menu, status, settings, logs, recovery screens, and notifications. It also defines how the application stays resident and how it quits.

## Requirements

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
The tray icon SHALL visually distinguish the states idle-OK, syncing, warning (unresolved conflicts, hazards, transient failures) and error (needs action), using the most severe state among all vaults. Each vault's entry SHALL show its last outcome and local time, e.g. "Lavoro — 14:32 ✓" or "Personale — needs attention", and SHALL mention unresolved conflicts until they are resolved.

#### Scenario: Syncing state
- **GIVEN** the app is idle
- **WHEN** a sync of any vault starts
- **THEN** the icon switches to the syncing variant and that vault's entry reads "Syncing…", reverting to the outcome state when the run ends

#### Scenario: Error state persists
- **GIVEN** the last outcome of `Personale` was NeedsResync and `Lavoro` is fine
- **WHEN** the user opens the menu
- **THEN** the icon shows the error variant, the overall status reads "1 vault needs attention", and the `Personale` entry reads "Sync paused — action required"

#### Scenario: Unresolved conflict after a successful run
- **GIVEN** `Lavoro` has an unresolved conflict and its last run succeeded at 14:32
- **WHEN** the user opens the menu
- **THEN** the icon shows the warning variant and the entry reads "Lavoro — 14:32, conflicts"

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

### Requirement: Log viewer
The Logs window SHALL list recent sync runs and validation runs, newest first, with outcome, time and duration. Selecting one SHALL show its full redacted output. A button SHALL open the log folder in the OS file manager.

#### Scenario: Inspect a failed run
- **GIVEN** the last three runs are Success, TransientError, Success
- **WHEN** the user opens Logs and selects the TransientError run
- **THEN** its full output and mapped cause are displayed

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

### Requirement: System notifications
The system SHALL show an OS notification on: conflicts detected, NeedsResync, SafetyStop, AuthError, QuotaExceeded, ConfigError, a failed final sync, and three consecutive TransientErrors. It SHALL NOT notify on routine successful syncs. Clicking a notification SHALL open the relevant screen: for conflicts, the view of the vault concerned with its unresolved conflicts. This SHALL work whether the app window is hidden, already open, or not yet created.

#### Scenario: No noise on success
- **GIVEN** ten consecutive periodic syncs succeed
- **WHEN** they complete
- **THEN** no notification is shown

#### Scenario: Notification opens recovery
- **GIVEN** a NeedsResync notification is shown
- **WHEN** the user clicks it
- **THEN** the recovery screen opens

#### Scenario: Conflict notification opens the vault
- **GIVEN** the app window was opened earlier and is now hidden, and a conflict notification for vault `Lavoro` is shown
- **WHEN** the user clicks it
- **THEN** the window shows `Lavoro`'s vault view with the conflict listed

#### Scenario: Later window opens do not reuse an old route
- **GIVEN** the user clicked a conflict notification and then closed the window
- **WHEN** the user opens the window from the tray
- **THEN** it opens on the screen the tray action asks for, not on the old notification's screen

### Requirement: Closing windows keeps the app resident
Closing any launcher window SHALL hide it without quitting the application. The application SHALL quit only via the tray "Quit" action, an update restart, or OS shutdown/logout.

#### Scenario: Close Settings window
- **GIVEN** the Settings window is open
- **WHEN** the user closes it with the window's close button
- **THEN** the window disappears and the tray icon stays active

### Requirement: Quit semantics
On "Quit", if a sync is running the system SHALL wait up to 60 seconds for it to finish, showing "Finishing sync…", then terminate it. If Obsidian is running when the user quits, the system SHALL run one final sync before exiting.

#### Scenario: Quit while idle with Obsidian open
- **GIVEN** Obsidian is running and no sync is in progress
- **WHEN** the user clicks "Quit"
- **THEN** a final sync runs, then the launcher exits, and Obsidian stays open

#### Scenario: Quit during a long sync
- **GIVEN** a sync has been running and does not finish within 60 seconds after "Quit"
- **WHEN** the timeout elapses
- **THEN** the sync process is terminated, the interruption is logged, and the launcher exits

### Requirement: Single application instance
Only one launcher instance SHALL run per OS user. A second start SHALL forward its request to the running instance and exit.

#### Scenario: Second instance
- **GIVEN** the launcher is running
- **WHEN** the user starts it again
- **THEN** no second tray icon appears and the running instance handles the launch request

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
