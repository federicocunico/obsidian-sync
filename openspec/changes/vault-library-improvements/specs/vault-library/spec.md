# Spec Delta

## MODIFIED Requirements

### Requirement: Remove a vault from the library
The user SHALL be able to remove a vault from the library. Removing SHALL stop its syncing and forget its settings and sync state, and SHALL NOT delete any file, locally or remotely. Removing is the "library only" scope of the "Delete vault…" dialog (vault-deletion spec). It SHALL also drop the vault from its library group.

#### Scenario: Remove keeps files
- **GIVEN** the vault `Personale` is in the library
- **WHEN** the user removes it
- **THEN** it no longer syncs or appears in the library, and both its local folder and its remote folder still contain all files

#### Scenario: Remove drops the group membership
- **GIVEN** the vault `Personale` is in the group "Home"
- **WHEN** the user removes it from the library
- **THEN** the group "Home" no longer lists `Personale`

### Requirement: Per-vault sync state
Each vault SHALL have its own initialization state, baseline, pause reason, last outcome and time of last successful sync. A problem in one vault (for example a safety stop) SHALL pause only that vault. A failed run SHALL NOT change the time of the last successful sync.

#### Scenario: One vault paused, others continue
- **GIVEN** vaults `Lavoro` and `Personale` are syncing
- **WHEN** `Personale` ends in a safety stop
- **THEN** `Personale` is paused and shows its recovery actions, while `Lavoro` keeps syncing on schedule

#### Scenario: Failure keeps the last success
- **GIVEN** `Lavoro` last synced successfully at 14:32
- **WHEN** a sync at 14:37 ends in TransientError
- **THEN** the last successful sync of `Lavoro` is still 14:32
