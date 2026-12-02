# Spec Delta

## MODIFIED Requirements

### Requirement: Final sync on Obsidian exit
When Obsidian transitions from running to closed, the system SHALL run a final sync of every vault that was open in Obsidian during that session and is not paused. When the open vaults cannot be determined, it SHALL run a final sync of every vault that is not paused.

The closure SHALL be confirmed within 5 seconds of Obsidian exiting. The system SHALL notify the user only for vaults whose final sync fails, and the app SHALL stay in the tray afterwards.

#### Scenario: User closes Obsidian
- **GIVEN** Obsidian is running with `Lavoro` and `Personale` open
- **WHEN** the closure is confirmed by monitoring
- **THEN** a final sync of each vault runs, the tray status updates to their results, and the app stays in the tray

#### Scenario: Only open vaults get a final sync
- **GIVEN** the library contains `Lavoro`, `Personale` and `Archivio`, and only `Lavoro` was open in Obsidian
- **WHEN** Obsidian quits
- **THEN** a final sync of `Lavoro` runs, while `Personale` and `Archivio` keep their normal schedule

#### Scenario: Prompt detection
- **GIVEN** Obsidian is running
- **WHEN** the user quits Obsidian at 10:00:00
- **THEN** the final sync is requested by 10:00:05

#### Scenario: Final sync fails
- **GIVEN** the user quits Obsidian while offline
- **WHEN** the final sync of `Lavoro` ends in TransientError
- **THEN** a notification says the local changes of `Lavoro` are not yet uploaded, and that vault is retried each interval until it succeeds or the user quits the app

## ADDED Requirements

### Requirement: Final sync when a vault window closes
While Obsidian keeps running, the system SHALL detect that one library vault has been closed in Obsidian, and SHALL then request a final sync of that vault only. It SHALL do so within 10 seconds of Obsidian recording the close.

A vault that is closed and opened again within a few seconds (Obsidian reloading it) SHALL NOT get a final sync.

#### Scenario: Close one of two vaults
- **GIVEN** Obsidian is running with `Lavoro` and `Personale` open
- **WHEN** the user closes the `Personale` window and keeps `Lavoro` open
- **THEN** a final sync of `Personale` is requested, and `Lavoro` keeps syncing at its interval

#### Scenario: Vault not in the library
- **GIVEN** Obsidian is running with the vault `Scratch`, which is not in the library
- **WHEN** the user closes the `Scratch` window
- **THEN** no sync is requested
