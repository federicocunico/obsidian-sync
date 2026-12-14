# remote-accounts Specification

## Purpose

Manages the cloud storage accounts the launcher can sync a vault with: Google Drive (Service Account or user login) and Dropbox (user login). It proves each account can actually store the vault and explains precisely why when it cannot.

## Requirements

### Requirement: Supported account types
The system SHALL let the user connect accounts of exactly these types: Dropbox and OneDrive (personal Microsoft accounts) with browser login as the main options; Google Drive with browser login and Google Drive with a Service Account JSON key, both marked "Advanced"; and MEGA with email and password, marked "Experimental". Each account SHALL have a user-editable label and a unique identifier.

#### Scenario: Add a Google Drive Service Account profile
- **GIVEN** the user is on the "Add account" screen
- **WHEN** the user opens "Advanced", selects "Google Drive – Service Account", picks a JSON key file and enters a label
- **THEN** a new Google Drive Service Account profile is created with that label and becomes available for validation

#### Scenario: Add a Dropbox profile
- **GIVEN** the user is on the "Add account" screen
- **WHEN** the user selects "Dropbox" and completes the login in the browser
- **THEN** a new Dropbox profile is created and becomes available for validation

#### Scenario: Unsupported provider is not offered
- **GIVEN** the user is on the "Add account" screen
- **WHEN** the provider list is shown
- **THEN** Dropbox and OneDrive are shown first, Google Drive (user login and Service Account) under "Advanced", MEGA under "Experimental", and no other provider is offered

### Requirement: Service Account key validation
The system SHALL reject a Service Account key file that is not valid JSON, whose `type` is not `service_account`, or that lacks `client_email` or `private_key`. For a valid key, the system SHALL display its `client_email` so the user can share the target folder with it.

#### Scenario: Valid key shows the share email
- **GIVEN** the user picked a JSON file with `type` = `service_account` and a `client_email`
- **WHEN** the key is checked
- **THEN** the `client_email` is shown with a copy button and the instruction to share the Drive folder (or Shared Drive) with it as Editor/Content manager

#### Scenario: Wrong JSON type
- **GIVEN** the user picked an OAuth client-secret JSON instead of a Service Account key
- **WHEN** the key is checked
- **THEN** the profile is not created and the error states that the file is not a Service Account key

### Requirement: Service Account target selection
For a Google Drive Service Account profile, the system SHALL require a target folder, either as a folder ID or a Drive folder URL from which the ID is extracted. It SHALL also accept an optional Shared Drive ID.

#### Scenario: Folder URL is accepted
- **GIVEN** the user pastes `https://drive.google.com/drive/folders/1AbCdEf?usp=sharing`
- **WHEN** the target is saved
- **THEN** the stored folder ID is `1AbCdEf`

#### Scenario: Invalid folder reference
- **GIVEN** the user enters text that is neither a folder ID nor a Drive folder URL
- **WHEN** the target is saved
- **THEN** the field is rejected with an explanation of the expected formats

### Requirement: User-login (OAuth) accounts
For Dropbox, OneDrive and Google Drive user-login profiles, the system SHALL open the provider's consent page in the default browser, wait for the local loopback callback, and store the resulting long-lived (refreshable) token. The user SHALL be able to cancel. Waiting SHALL time out after 5 minutes.

#### Scenario: Successful login
- **GIVEN** the user started a Dropbox login
- **WHEN** the user approves access in the browser
- **THEN** the profile stores the token and the UI shows "Connected" with the account identity, when the provider exposes it

#### Scenario: Login cancelled or timed out
- **GIVEN** the user started a Google Drive login
- **WHEN** the user closes the browser without approving and 5 minutes elapse, or the user presses Cancel
- **THEN** no profile is created, the local callback listener is stopped and the diagnostics log records the reason

#### Scenario: Token later revoked
- **GIVEN** a user-login profile whose token was revoked at the provider
- **WHEN** any sync or validation runs
- **THEN** the outcome is reported as an authentication failure with a "Log in again" action that re-runs the login for the same profile

### Requirement: Login mechanisms that are not deprecated
Browser login SHALL NOT depend on deprecated or retiring mechanisms, and the application SHALL NOT embed any OAuth client secret. Dropbox and OneDrive login SHALL use the project's public application IDs with PKCE and require no input besides the login itself. Google login SHALL use the user's own OAuth client, never rclone's shared Google client, and SHALL request only the `drive.file` scope.

#### Scenario: Dropbox login without setup
- **GIVEN** the user chose Dropbox
- **WHEN** they click "Log in with browser"
- **THEN** the Dropbox consent page opens immediately, without asking for any key, ID or secret

#### Scenario: Google login without the user's client
- **GIVEN** the user chose Google Drive login
- **WHEN** they start the login without entering a client ID and secret
- **THEN** the login does not start and the form explains how to create a Desktop OAuth client (with a link to the full guide)

#### Scenario: Minimal Google permission
- **GIVEN** the user starts a Google Drive login
- **WHEN** the consent page opens
- **THEN** it requests only access to the files the launcher creates (`drive.file`)

### Requirement: Step-by-step account validation
Before an account can be bound to the vault, the system SHALL run these steps in order and record each one's result: (1) configuration check, (2) connectivity and authentication, (3) target folder access, (4) storage quota query, (5) write probe. Validation SHALL stop at the first failed step, except that an unsupported quota query is not a failure.

#### Scenario: All steps pass
- **GIVEN** a profile with valid credentials and a writable target folder
- **WHEN** validation runs
- **THEN** each of the five steps is shown as passed with its duration, and the profile is marked "Validated" with a timestamp

#### Scenario: Stop at first failure
- **GIVEN** a Service Account profile whose target folder is not shared with the Service Account
- **WHEN** validation runs
- **THEN** steps 1–2 pass, step 3 fails with cause "Folder not found or not shared with <client_email>", and steps 4–5 are shown as not run

#### Scenario: Quota query unsupported
- **GIVEN** a target on which the provider does not report quota (e.g. some Shared Drives)
- **WHEN** step 4 runs
- **THEN** step 4 is shown as "Not reported by provider" and validation continues to the write probe

### Requirement: Write probe proves the account can store files
The write-probe step SHALL upload a small uniquely named temporary file into the target folder, confirm it exists remotely with the expected size, then delete it permanently (bypassing the provider trash where supported). An account that fails the write probe SHALL NOT be bindable to the vault.

#### Scenario: Service Account without storage quota
- **GIVEN** a Google Drive Service Account profile targeting a folder in a personal My Drive, and the Service Account has no storage quota
- **WHEN** the write probe runs
- **THEN** the step fails with cause "This Service Account has no storage quota and cannot save files in My Drive", the suggested fixes "Use a Shared Drive" and "Use Google Drive user login instead" are shown, and the profile cannot be bound

#### Scenario: User account with available quota
- **GIVEN** a Google Drive user-login profile whose owner has free storage (e.g. a Google One subscription)
- **WHEN** the write probe runs
- **THEN** the probe file is uploaded, verified and deleted, and the step passes

#### Scenario: Probe cleanup fails
- **GIVEN** the probe upload succeeded but the delete call fails
- **WHEN** the write probe finishes
- **THEN** the step passes with a warning naming the leftover probe file so the user can remove it

### Requirement: Quota reporting
When the provider reports storage quota, the system SHALL display total, used and free space for the account. It SHALL warn, without failing validation, when free space is below 100 MB or below the local vault size.

#### Scenario: Low free space warning
- **GIVEN** the local vault is 800 MB and the account reports 300 MB free
- **WHEN** the quota step completes
- **THEN** the step passes with a warning that the vault may not fit in the remaining space

### Requirement: Failure cause mapping
Every failed step SHALL be shown with a human-readable cause, the raw provider/rclone error excerpt, and at least one suggested fix. Errors that no rule matches SHALL be shown as "Unrecognised error" with the raw excerpt.

#### Scenario: Known error is mapped
- **GIVEN** the provider responds with a storage-quota-exceeded error during any step
- **WHEN** the step result is displayed
- **THEN** the cause reads "Storage quota exceeded" and the raw error excerpt is shown underneath

#### Scenario: Network unavailable
- **GIVEN** the machine is offline
- **WHEN** step 2 runs
- **THEN** the step fails with cause "Network unreachable" and the suggested fix "Check your internet connection and retry"

### Requirement: Diagnostics log
Every validation run SHALL write a diagnostics log entry per step with timestamp, step name, the command run (credentials redacted), exit code, duration, relevant output lines, mapped cause and suggested fix. The user SHALL be able to view the log in-app and open its folder.

#### Scenario: View diagnostics after a failure
- **GIVEN** a validation run failed at the write probe
- **WHEN** the user clicks "View diagnostics"
- **THEN** the log shows all executed steps in order, including the failing step's raw error, with no token, private key or secret value visible

### Requirement: Credential storage and redaction
Credentials (Service Account keys, OAuth tokens) SHALL be stored only inside the application's config directory, readable only by the current OS user. They SHALL never appear in logs, notifications or the UI.

#### Scenario: Key file copied into app storage
- **GIVEN** the user picked a Service Account key from their Downloads folder
- **WHEN** the profile is saved
- **THEN** a copy is stored in the app config directory with user-only permissions, and later deleting the original in Downloads does not break syncing

#### Scenario: Secrets redacted in logs
- **GIVEN** rclone output or a command line contains a token or key value
- **WHEN** it is written to any log
- **THEN** the secret value is replaced by `[REDACTED]`

### Requirement: OneDrive personal accounts only
OneDrive login SHALL accept personal Microsoft accounts (Outlook, Hotmail, Live, Microsoft 365 Personal and Family). A work or school account SHALL be refused with an explanation that it is not supported yet.

#### Scenario: Personal account
- **WHEN** the user logs in with an outlook.com account
- **THEN** the OneDrive account is connected

#### Scenario: Work account
- **WHEN** the user tries to log in with a work or school account
- **THEN** no account is created and the app explains that only personal Microsoft accounts are supported

### Requirement: Experimental MEGA accounts
MEGA accounts SHALL be connected with email and password, stored only in the app's config directory with user-only access and never logged. Before connecting, the app SHALL warn that MEGA support is experimental and that an account with two-step verification cannot sync unattended.

#### Scenario: Warning before connecting
- **WHEN** the user selects MEGA
- **THEN** the form shows the "Experimental" warning about two-step verification before the email and password fields

#### Scenario: Two-step verification enabled
- **GIVEN** a MEGA account with two-step verification
- **WHEN** a background sync needs to log in
- **THEN** the sync ends in an authentication error that explains that two-step verification blocks unattended sync

### Requirement: Account connection checks
Connecting or re-checking an account SHALL run the step-by-step validation against the account's vault root, creating the root if it is missing, instead of against a folder typed by the user.

#### Scenario: New Dropbox account checked
- **GIVEN** a Dropbox login just completed
- **WHEN** the account is saved
- **THEN** validation runs against `/Obsidian` (created if missing) and the account is marked validated when every step passes
