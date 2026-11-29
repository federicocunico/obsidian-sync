# Spec Delta

## Purpose

Keeps installed launchers current through signed in-app updates from GitHub Releases. It also defines the CI pipelines that build, sign and publish the Windows and macOS installers together with their bundled sync engine.

## ADDED Requirements

### Requirement: Update check at startup
On every startup, before the pre-launch sync, the system SHALL check the GitHub Releases update feed (`latest.json`) for a newer version for the current OS and CPU architecture. The check SHALL time out after 10 seconds. Any check failure SHALL be logged and SHALL NOT block the launch flow.

#### Scenario: No update available
- **GIVEN** the installed version equals the latest published version
- **WHEN** the check completes
- **THEN** the launch flow continues to the pre-launch sync without user interaction

#### Scenario: Feed unreachable
- **GIVEN** GitHub is unreachable
- **WHEN** the check times out after 10 seconds
- **THEN** the failure is logged and the launch flow continues

### Requirement: Signed update installation
When a newer version is available, the system SHALL download it with visible progress and verify its signature against the public key embedded in the app. It SHALL install the update and restart only if verification succeeds. An update that fails verification SHALL be discarded and the current version SHALL keep running.

#### Scenario: Valid update
- **GIVEN** version 1.2.0 is installed and 1.3.0 is published with a valid signature
- **WHEN** the check finds 1.3.0
- **THEN** the status window shows the download progress, the update installs, and the launcher restarts as 1.3.0

#### Scenario: Tampered update
- **GIVEN** the downloaded artifact's signature does not match the embedded public key
- **WHEN** verification runs
- **THEN** the update is not installed, the reason is logged, the user sees "Update could not be verified", and the launch flow continues on the current version

### Requirement: No update during active sync or open Obsidian session
The system SHALL check for updates only at startup, before any sync starts. An update SHALL never restart the application while a sync is running.

#### Scenario: Startup ordering
- **GIVEN** the launcher starts with an update available
- **WHEN** the update installs and the app restarts
- **THEN** no rclone process was running at the moment of restart

### Requirement: Release pipeline on version tag
Pushing a git tag matching `v*` SHALL trigger a CI pipeline. It SHALL build installers for Windows x64 (`.msi` and NSIS `.exe`) and macOS Apple Silicon and Intel (`.dmg`), create updater artifacts signed with the project's updater private key, and publish a GitHub Release. The release SHALL contain all installers and a `latest.json` covering every platform.

#### Scenario: Tag push
- **GIVEN** a commit is tagged `v1.3.0` and the tag is pushed
- **WHEN** the release pipeline completes
- **THEN** a GitHub Release `v1.3.0` exists with the Windows `.msi` and `.exe`, two macOS `.dmg` files, signed updater bundles, and a `latest.json` listing `windows-x86_64`, `darwin-aarch64` and `darwin-x86_64`

#### Scenario: Version mismatch
- **GIVEN** the tag is `v1.3.0` but the application version in the project manifest is `1.2.9`
- **WHEN** the pipeline runs
- **THEN** the pipeline fails before building, with an error describing the mismatch

#### Scenario: Missing signing secret
- **GIVEN** the updater private key secret is not configured
- **WHEN** the pipeline runs
- **THEN** the pipeline fails and no Release is published

### Requirement: Pinned and verified sync engine provisioning
The build SHALL bundle a specific pinned rclone version for each target platform. The pinned version is recorded in the repository. The build SHALL verify the downloaded rclone archive's SHA-256 checksum against the official published checksums, and SHALL fail on any mismatch.

#### Scenario: Checksum mismatch
- **GIVEN** the downloaded rclone archive does not match the official checksum
- **WHEN** provisioning runs
- **THEN** the build fails and no installer is produced

#### Scenario: Bundled version visible
- **GIVEN** an installed launcher
- **WHEN** the user opens Settings
- **THEN** the bundled rclone version shown equals the pinned version in the repository

### Requirement: Pull-request validation pipeline
Every pull request and push to the default branch SHALL run formatting checks, lint and the automated test suite on both Windows and macOS. A failing check SHALL mark the run as failed.

#### Scenario: Test failure on Windows only
- **GIVEN** a change breaks path normalization on Windows
- **WHEN** the PR pipeline runs
- **THEN** the Windows job fails and the PR shows a failed check

### Requirement: Unsigned distribution documentation
Because v1 installers are not code-signed or notarized, the README SHALL document how to install on macOS (including the `xattr -cr` command for the installed app) and how to get past Windows SmartScreen. It SHALL also explain how to set up the updater key and repository secrets for maintainers.

#### Scenario: macOS first install
- **GIVEN** a user downloads the `.dmg` and macOS reports the app as damaged or from an unidentified developer
- **WHEN** they follow the README's macOS section
- **THEN** the documented `xattr -cr "/Applications/<App Name>.app"` step lets the app launch
