## ADDED Requirements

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
