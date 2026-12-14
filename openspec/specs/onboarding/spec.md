# onboarding Specification

## Purpose

Guides a first-time user from an unconfigured install to a vault that is bound to a validated account and has completed its initial two-way baseline sync. The resulting configuration is persisted for later launches.

## Requirements

### Requirement: First-run detection
On startup the system SHALL show the first-run flow when no valid saved configuration exists and nothing could be imported from v0.1, or when the library has no vault. Otherwise it SHALL skip onboarding and run the standard launch flow. A vault whose initial resync never completed SHALL reopen at its initial-resync step instead of blocking the other vaults.

#### Scenario: Fresh install
- **GIVEN** no configuration file exists in the app config directory
- **WHEN** the application starts
- **THEN** the first-run flow is shown and no sync or Obsidian launch happens

#### Scenario: Interrupted onboarding
- **GIVEN** a vault was added but its initial resync never completed successfully
- **WHEN** the application starts
- **THEN** that vault reopens at the initial-resync step with its previous answers prefilled, while the other vaults launch normally

#### Scenario: Corrupt configuration
- **GIVEN** the configuration file exists but cannot be parsed
- **WHEN** the application starts
- **THEN** the corrupt file is kept as a timestamped backup, the user is told why, and the first-run flow starts

### Requirement: Account step
The first-run flow SHALL start with "Connect an account", showing Dropbox and OneDrive first and the advanced and experimental providers below. After the login it SHALL run the account validation against the account's vault root and SHALL NOT advance until it passes.

#### Scenario: Validation failure blocks progress
- **GIVEN** the selected account fails the write probe
- **WHEN** validation completes
- **THEN** the "Next" button stays disabled, the failed step with cause and suggested fixes is shown, and "View diagnostics", "Retry" and "Choose another account" are available

#### Scenario: One-click start
- **GIVEN** a fresh install
- **WHEN** the user clicks "Dropbox" and approves access in the browser
- **THEN** the flow continues to the account's vaults without asking for any other input

### Requirement: Sync interval setting
The wizard SHALL ask for the automatic sync interval in minutes, default 5, accepting integers from 1 to 120.

#### Scenario: Default interval
- **GIVEN** the user does not change the interval field
- **WHEN** the wizard is completed
- **THEN** the stored interval is 5 minutes

#### Scenario: Out-of-range interval
- **GIVEN** the user enters 0 or 500
- **WHEN** the field is validated
- **THEN** the value is rejected with the allowed range shown

### Requirement: Configuration persistence
On completing the configuration steps, the system SHALL save the configuration in the OS application config directory and SHALL generate the dedicated rclone configuration and default filters file there. Writes SHALL be atomic, so that a crash never leaves a partially written file.

#### Scenario: Files generated
- **GIVEN** the user completed the vault, account and interval steps
- **WHEN** the configuration is saved
- **THEN** the app config directory contains the app configuration, an rclone configuration containing only the launcher's remotes, and a filters file with the default exclusions

#### Scenario: Existing user rclone config untouched
- **GIVEN** the user has their own rclone configuration in its default location
- **WHEN** the launcher writes its configuration
- **THEN** the user's own rclone configuration is not read or modified

### Requirement: Initial resync preview
Before the first two-way sync, the wizard SHALL run a dry-run preview of the initial resync. It SHALL show the number of files to upload, download and keep in each direction. When both sides already contain files, it SHALL explain that files present on both sides keep the newer version.

#### Scenario: Both sides non-empty
- **GIVEN** the local vault and the remote folder both contain notes
- **WHEN** the preview completes
- **THEN** the counts are shown along with a warning that differing files will resolve to the newer copy, and the user must explicitly confirm before the real resync runs

#### Scenario: Remote empty
- **GIVEN** the remote folder is empty and the local vault has files
- **WHEN** the preview completes
- **THEN** the preview shows uploads only and the user can confirm

### Requirement: Guided initial resync
After confirmation, the system SHALL run the vault's initial resync with visible progress. On success it SHALL mark that vault as initialized and open it in Obsidian. On failure it SHALL show the cause and offer "View log" and "Retry".

#### Scenario: Initial resync succeeds
- **GIVEN** the user confirmed the preview
- **WHEN** the resync finishes without error
- **THEN** the vault is marked initialized, the flow closes, and Obsidian is launched on that vault

#### Scenario: Initial resync fails
- **GIVEN** the user confirmed the preview
- **WHEN** the resync exits with an error
- **THEN** the vault stays uninitialized, the mapped cause is shown, and no automatic sync is scheduled for it

### Requirement: Choose a first vault
After the account is connected, the first-run flow SHALL show the vault browser at the account's vault root and offer to open an existing vault or create a new one. When the root has no vault, "New vault" SHALL be the highlighted action.

#### Scenario: Existing vaults found
- **GIVEN** the Dropbox root contains the vaults `Lavoro` and `Personale`
- **WHEN** the account step completes
- **THEN** both vaults are listed with "Open" and the user can open one or both

#### Scenario: Empty root
- **GIVEN** the root has no vault
- **WHEN** the account step completes
- **THEN** "New vault" is highlighted and asks only for the vault name

### Requirement: Local vault folder checks
The local folder chosen for a vault SHALL exist or be creatable, SHALL be a writable directory, and SHALL be empty or contain the same vault. A non-empty folder that is not a vault SHALL produce a warning that its files will be uploaded into the vault.

#### Scenario: Read-only folder
- **GIVEN** the user picks a folder they cannot write to
- **WHEN** the folder is checked
- **THEN** it is rejected with "Folder is not writable"

#### Scenario: Folder with unrelated files
- **GIVEN** the user picks a folder that contains files but no `.obsidian`
- **WHEN** the folder is checked
- **THEN** the system warns that those files will be uploaded into the vault and asks for confirmation
