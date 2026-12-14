## MODIFIED Requirements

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
