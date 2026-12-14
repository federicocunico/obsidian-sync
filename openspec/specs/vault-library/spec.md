# vault-library Specification

## Purpose

Keeps the list of vaults the user has opened on this computer, each linking a remote folder on a connected account to a local folder, with its own settings and sync state.

## Requirements

### Requirement: Vault entries
Each opened vault SHALL be stored as an entry with a display name, the account and remote folder it comes from, the absolute local folder, its own sync interval and extra exclusions, and its sync state. Any number of vaults SHALL be supported, including several on the same account and vaults on different accounts. Two vaults of the same account SHALL NOT use remote folders that are equal, nested in one another, or equal ignoring letter case and Unicode normalization.

#### Scenario: Two vaults on two accounts
- **GIVEN** a Dropbox account and a OneDrive account are connected
- **WHEN** the user opens `/Obsidian/Lavoro` from Dropbox and `/Obsidian/Universita` from OneDrive
- **THEN** both vaults appear in the library, each with its own local folder and sync state

#### Scenario: Two vaults on the same account
- **GIVEN** a Dropbox account whose root contains `Lavoro` and `Personale`
- **WHEN** the user opens both
- **THEN** both are listed as separate vaults that sync independently

#### Scenario: Vault inside another vault
- **GIVEN** `Obsidian/Work/Notes` of a Dropbox account is already in the library
- **WHEN** the user tries to open or create a vault at `Obsidian/Work`
- **THEN** it is refused with a message naming the vault `Notes` it would contain, and nothing is added

#### Scenario: Same folder with different case
- **GIVEN** `Obsidian/Notes` of a Dropbox account is in the library
- **WHEN** the user tries to open `Obsidian/notes` on the same account
- **THEN** it is refused as the same folder

### Requirement: Local folder for a new vault
When a vault is opened, the system SHALL propose a local folder named after the vault inside a default parent folder (`Obsidian` in the user's Documents folder), let the user pick another folder, and refuse a folder that is already used by another vault or that lies inside another vault's folder.

#### Scenario: Default local folder
- **WHEN** the user opens the remote vault `Lavoro`
- **THEN** the proposed local folder is `<Documents>/Obsidian/Lavoro`

#### Scenario: Nested folder refused
- **GIVEN** a vault already uses `<Documents>/Obsidian/Lavoro`
- **WHEN** the user picks `<Documents>/Obsidian/Lavoro/Progetti` for another vault
- **THEN** the choice is refused with an explanation that vaults cannot be nested

### Requirement: Remove a vault from the library
The user SHALL be able to remove a vault from the library. Removing SHALL stop its syncing and forget its settings and sync state, and SHALL NOT delete any file, locally or remotely.

#### Scenario: Remove keeps files
- **GIVEN** the vault `Personale` is in the library
- **WHEN** the user removes it
- **THEN** it no longer syncs or appears in the library, and both its local folder and its remote folder still contain all files

### Requirement: Per-vault sync state
Each vault SHALL have its own initialization state, baseline, pause reason and last outcome. A problem in one vault (for example a safety stop) SHALL pause only that vault.

#### Scenario: One vault paused, others continue
- **GIVEN** vaults `Lavoro` and `Personale` are syncing
- **WHEN** `Personale` ends in a safety stop
- **THEN** `Personale` is paused and shows its recovery actions, while `Lavoro` keeps syncing on schedule

### Requirement: Shared sync queue
All sync, preview, resync and validation jobs of all vaults and accounts SHALL go through one queue, so that at most one sync engine process runs at a time. Requests for different vaults SHALL be served in order of arrival, and duplicate requests for the same vault SHALL be merged.

#### Scenario: Two vaults due at the same time
- **GIVEN** the periodic syncs of `Lavoro` and `Personale` fall due together
- **WHEN** the scheduler requests both
- **THEN** they run one after the other, never in parallel

#### Scenario: Duplicate request merged
- **GIVEN** a sync of `Lavoro` is queued
- **WHEN** the user clicks "Sync now" on `Lavoro` twice
- **THEN** only one additional sync of `Lavoro` runs

### Requirement: Account in use cannot be disconnected
The system SHALL refuse to disconnect an account while vaults in the library use it, and SHALL name those vaults.

#### Scenario: Disconnect refused
- **GIVEN** the vaults `Lavoro` and `Personale` use the Dropbox account
- **WHEN** the user tries to disconnect it
- **THEN** the system refuses and lists `Lavoro` and `Personale` as the vaults to remove first

### Requirement: Same cloud account connected twice
When two connected accounts sign in to the same cloud account, and the provider reports a user identity, the system SHALL apply the remote folder checks of "Vault entries" across both accounts.

#### Scenario: Dropbox connected twice
- **GIVEN** the accounts `Dropbox` and `Dropbox (2)` both sign in to the same Dropbox user, and `Obsidian/Lavoro` is a vault of the first
- **WHEN** the user opens `Obsidian/Lavoro` from the second
- **THEN** it is refused as already in the library

### Requirement: Unsafe local folders are refused
The system SHALL refuse the user's home folder and the root of a drive or volume as a vault's local folder.

#### Scenario: Home folder picked
- **GIVEN** the user picks their home folder as the local folder for a new vault
- **WHEN** the choice is checked
- **THEN** it is refused with a message asking for a dedicated folder
