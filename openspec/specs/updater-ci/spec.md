# updater-ci Specification

## Purpose

Tells users when a newer launcher version is published on GitHub Releases, so they can download and run the new installer themselves; the launcher never installs updates on its own. It also defines the CI pipelines that build and publish the Windows and macOS installers together with their bundled sync engine.

## Requirements

### Requirement: New version notification
At startup and then once a day while running, the system SHALL ask GitHub Releases for the latest published (non-draft, non-pre-release) version. When it is newer than the installed version, the system SHALL show a banner in the status window, with a button that opens the installer for the current OS and CPU (or the release page when no matching installer exists) in the browser, and SHALL show one notification per new version.

#### Scenario: Newer version published
- **GIVEN** version 1.2.0 is installed and 1.3.0 is the latest release
- **WHEN** the check completes
- **THEN** the status window shows "Version 1.3.0 is available" with a "Download installer" button linking to the 1.3.0 installer for this platform, and nothing is installed automatically

#### Scenario: No update available
- **GIVEN** the installed version equals the latest published version
- **WHEN** the check completes
- **THEN** no banner or notification is shown

### Requirement: Non-blocking version check
The version check SHALL time out after 10 seconds, SHALL run in the background without delaying the pre-launch sync, and any failure SHALL only be logged.

#### Scenario: GitHub unreachable
- **GIVEN** GitHub is unreachable
- **WHEN** the check times out after 10 seconds
- **THEN** the failure is logged and the launch flow is not affected

#### Scenario: Only project links are opened
- **GIVEN** a release response whose download link is not a release URL of this repository
- **WHEN** the user clicks the banner button
- **THEN** the link is not opened

### Requirement: Release pipeline on version tag
Pushing a git tag matching `v*` SHALL trigger a CI pipeline that releases the version named by the tag, writing it into the manifests before building. It SHALL build installers for Windows x64 (`.msi` and NSIS `.exe`) and macOS Apple Silicon (`.dmg`) and publish a GitHub Release only after every build succeeded. macOS Intel is not built.

#### Scenario: Tag push
- **GIVEN** a commit is tagged `v1.3.0` and the tag is pushed
- **WHEN** the release pipeline completes
- **THEN** a GitHub Release `v1.3.0` exists with the Windows `.msi` and `.exe` and one macOS `.dmg` file (Apple Silicon)

#### Scenario: Version mismatch
- **GIVEN** the tag is `v1.3.0` but the application version in the project manifest is `1.2.9`
- **WHEN** the pipeline runs
- **THEN** the installers are built as version `1.3.0` and the release `v1.3.0` is published

#### Scenario: Tag that is not a version
- **GIVEN** the tag is `v1.3` or `v1.3.0-rc.1`
- **WHEN** the pipeline runs
- **THEN** it fails before building, explaining that tags must be `vX.Y.Z` or `vX.Y.Z-N`

#### Scenario: No secrets required
- **GIVEN** the repository has no secrets besides the automatic GitHub token
- **WHEN** the pipeline runs
- **THEN** the installers are built and published, and they contain no OAuth secret or signing key

#### Scenario: Intel Mac sees the release page
- **GIVEN** an installed app on an Intel Mac finds a newer release
- **WHEN** the update banner is shown
- **THEN** it links to the release page instead of a download, since no Intel installer exists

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
Because v1 installers are not code-signed or notarized, the README SHALL document how to install on macOS (including the `xattr -cr` command for the installed app) and how to get past Windows SmartScreen. It SHALL also explain how each user creates their own Google OAuth client (and optionally a Dropbox app) for browser login.

#### Scenario: macOS first install
- **GIVEN** a user downloads the `.dmg` and macOS reports the app as damaged or from an unidentified developer
- **WHEN** they follow the README's macOS section
- **THEN** the documented `xattr -cr "/Applications/<App Name>.app"` step lets the app launch
