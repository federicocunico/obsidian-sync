## MODIFIED Requirements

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

## ADDED Requirements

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
