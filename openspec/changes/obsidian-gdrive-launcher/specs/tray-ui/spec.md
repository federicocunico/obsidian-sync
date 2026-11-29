# Spec Delta

## Purpose

Provides the launcher's user-facing surfaces on Windows and macOS: the system tray icon and menu, status, settings, logs, recovery screens, and notifications. It also defines how the application stays resident and how it quits.

## ADDED Requirements

### Requirement: Tray icon and menu
While running, the system SHALL show a tray icon (Windows notification area, macOS menu bar) whose menu contains in order: last-sync status (non-clickable), "Sync now", "Open Obsidian", "Settings", "Logs", "Quit". On macOS the app SHALL NOT show a Dock icon while only the tray is active.

#### Scenario: Menu contents
- **GIVEN** the launcher is running
- **WHEN** the user opens the tray menu
- **THEN** the six entries are shown in the specified order

#### Scenario: macOS menu-bar-only
- **GIVEN** the launcher is running on macOS with no window open
- **WHEN** the user looks at the Dock
- **THEN** no launcher icon is shown in the Dock and the menu bar icon is visible

### Requirement: Status reflects sync state
The tray icon SHALL visually distinguish the states idle-OK, syncing, warning (conflicts, hazards, transient failures) and error (needs action). The status entry SHALL show the last outcome and its local time, e.g. "Last sync: 14:32 ✓" or "Last sync failed: 14:32 — needs attention".

#### Scenario: Syncing state
- **GIVEN** the launcher is idle
- **WHEN** a sync starts
- **THEN** the icon switches to the syncing variant and the status entry reads "Syncing…", reverting to the outcome state when the run ends

#### Scenario: Error state persists
- **GIVEN** the last outcome was NeedsResync
- **WHEN** the user opens the menu
- **THEN** the icon shows the error variant and the status entry reads "Sync paused — action required"

### Requirement: Tray actions
"Sync now" SHALL request a manual sync and is disabled while automatic sync is paused for recovery. "Open Obsidian" SHALL open the vault in Obsidian without syncing first when Obsidian is already running. Otherwise it SHALL run the pre-launch sync flow. "Settings" and "Logs" SHALL open their respective windows and focus them if already open.

#### Scenario: Sync now while paused
- **GIVEN** automatic sync is paused because the outcome is NeedsResync
- **WHEN** the user opens the tray menu
- **THEN** "Sync now" is disabled and the status entry links to the recovery screen

#### Scenario: Settings already open
- **GIVEN** the Settings window is open behind other windows
- **WHEN** the user clicks "Settings" in the tray
- **THEN** the existing window is focused and no second Settings window is created

### Requirement: Settings window
The Settings window SHALL let the user view and change the vault path, the account profiles and the active binding, the remote folder, the sync interval, and the extra exclusion patterns. It SHALL show the app version and the bundled sync engine version. Changes that alter the sync baseline SHALL trigger the guided resync before saving takes effect.

#### Scenario: Change interval only
- **GIVEN** the interval is 5 minutes
- **WHEN** the user sets it to 15 and saves
- **THEN** the next periodic sync is scheduled 15 minutes after the last run, with no resync required

#### Scenario: Change vault path
- **GIVEN** the vault is syncing normally
- **WHEN** the user picks a different vault folder and saves
- **THEN** automatic syncing pauses and the guided preview and resync run for the new path before it takes effect

### Requirement: Log viewer
The Logs window SHALL list recent sync runs and validation runs, newest first, with outcome, time and duration. Selecting one SHALL show its full redacted output. A button SHALL open the log folder in the OS file manager.

#### Scenario: Inspect a failed run
- **GIVEN** the last three runs are Success, TransientError, Success
- **WHEN** the user opens Logs and selects the TransientError run
- **THEN** its full output and mapped cause are displayed

### Requirement: Recovery screen
When the outcome is NeedsResync, SafetyStop, AuthError, QuotaExceeded or ConfigError, a recovery screen SHALL explain the cause and the consequence (automatic sync paused or not). It SHALL offer only the actions relevant to that outcome.

#### Scenario: Recovery for NeedsResync
- **GIVEN** the outcome is NeedsResync
- **WHEN** the recovery screen opens
- **THEN** it offers "View log", "Preview resync" and, after preview, "Run resync"

#### Scenario: Recovery for AuthError
- **GIVEN** the outcome is AuthError on a user-login profile
- **WHEN** the recovery screen opens
- **THEN** it offers "Log in again" and "View log" and does not offer resync

#### Scenario: Recovery for SafetyStop
- **GIVEN** the outcome is SafetyStop
- **WHEN** the recovery screen opens
- **THEN** it shows how many deletions were blocked on which side and offers "View log", "Restore from remote (resync)" and a separately confirmed "Confirm deletions"

### Requirement: System notifications
The system SHALL show an OS notification on: conflicts detected, NeedsResync, SafetyStop, AuthError, QuotaExceeded, ConfigError, a failed final sync, and three consecutive TransientErrors. It SHALL NOT notify on routine successful syncs. Clicking a notification SHALL open the relevant screen.

#### Scenario: No noise on success
- **GIVEN** ten consecutive periodic syncs succeed
- **WHEN** they complete
- **THEN** no notification is shown

#### Scenario: Notification opens recovery
- **GIVEN** a NeedsResync notification is shown
- **WHEN** the user clicks it
- **THEN** the recovery screen opens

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
