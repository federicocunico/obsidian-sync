# Spec Delta

## Purpose

Guides a first-time user from an unconfigured install to a vault that is bound to a validated account and has completed its initial two-way baseline sync. The resulting configuration is persisted for later launches.

## ADDED Requirements

### Requirement: First-run detection
On startup the system SHALL show the onboarding wizard when no valid saved configuration exists or the saved configuration has never completed an initial resync. Otherwise it SHALL skip onboarding and run the standard launch flow.

#### Scenario: Fresh install
- **GIVEN** no configuration file exists in the app config directory
- **WHEN** the application starts
- **THEN** the onboarding wizard is shown and no sync or Obsidian launch happens

#### Scenario: Interrupted onboarding
- **GIVEN** a configuration exists but the initial resync never completed successfully
- **WHEN** the application starts
- **THEN** the wizard reopens at the initial-resync step with the previous answers prefilled

#### Scenario: Corrupt configuration
- **GIVEN** the configuration file exists but cannot be parsed
- **WHEN** the application starts
- **THEN** the corrupt file is kept as a timestamped backup, the user is told why, and the wizard starts

### Requirement: Vault folder selection
The wizard SHALL let the user pick the local vault folder with a native folder picker. The folder SHALL exist, be a directory and be writable. If it has no `.obsidian` subfolder, the wizard SHALL warn but allow continuing, because the vault may come from the remote.

#### Scenario: Valid existing vault
- **GIVEN** the user picks a folder containing `.obsidian/`
- **WHEN** the step is validated
- **THEN** the step passes and the absolute, normalized path is stored

#### Scenario: Read-only folder
- **GIVEN** the user picks a folder they cannot write to
- **WHEN** the step is validated
- **THEN** the step is rejected with "Folder is not writable"

#### Scenario: Empty folder
- **GIVEN** the user picks an empty folder
- **WHEN** the step is validated
- **THEN** the wizard warns "No Obsidian vault found here — it will be downloaded from the remote" and allows continuing

### Requirement: Account step
The wizard SHALL let the user add a new account profile or select an existing one. It SHALL then run the account validation, and SHALL NOT advance until the selected account and remote folder pass validation.

#### Scenario: Validation failure blocks progress
- **GIVEN** the selected account fails the write probe
- **WHEN** validation completes
- **THEN** the "Next" button stays disabled, the failed step with cause and suggested fixes is shown, and "View diagnostics", "Retry" and "Choose another account" are available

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
After confirmation, the wizard SHALL run the initial resync with visible progress. On success it SHALL mark the configuration as initialized and continue into the standard launch flow. On failure it SHALL show the cause and offer "View log" and "Retry".

#### Scenario: Initial resync succeeds
- **GIVEN** the user confirmed the preview
- **WHEN** the resync finishes without error
- **THEN** the configuration is marked initialized, the wizard closes, and Obsidian is launched on the vault

#### Scenario: Initial resync fails
- **GIVEN** the user confirmed the preview
- **WHEN** the resync exits with an error
- **THEN** the configuration stays uninitialized, the mapped cause is shown, and no automatic sync is scheduled
