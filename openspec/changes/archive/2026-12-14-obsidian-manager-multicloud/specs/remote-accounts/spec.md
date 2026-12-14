# Spec Delta

## MODIFIED Requirements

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

## REMOVED Requirements

### Requirement: Multiple stored profiles with a single active binding
**Reason**: The app now manages several vaults, each linked to its own account and remote folder (vault-library), so there is no single active binding.
**Migration**: The bound profile and folder of a v0.1 installation become the first vault of the library (app-identity: import of a v0.1 installation). Deleting an account that vaults still use is refused (vault-library: account in use cannot be disconnected).

### Requirement: User-login target selection
**Reason**: Remote folders are no longer typed in per account. Each account has a vault root, and vaults are chosen or created in the vault browser.
**Migration**: The v0.1 remote folder becomes the vault's remote folder on import. New vaults are picked or created under the account's vault root (vault-browser).

## ADDED Requirements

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
