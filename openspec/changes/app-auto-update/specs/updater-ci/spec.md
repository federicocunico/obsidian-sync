# Spec Delta

## MODIFIED Requirements

### Requirement: New version notification
At startup and then once a day while running, the system SHALL ask GitHub Releases for the latest published (non-draft, non-pre-release) version. When it is newer than the installed version, the system SHALL show an update banner in the Library and in Settings that reflects the update state: available, downloading (with progress), ready to install, or failed. The banner SHALL offer "Release notes", which opens the release page in the browser.

The banner SHALL be dismissible: once dismissed it SHALL stay hidden until the app restarts or the user checks for updates manually, while any download continues. The system SHALL show at most one system notification per new version: when the update is ready to install, or, when automatic download is off, when it is found.

#### Scenario: Newer version published
- **GIVEN** version 1.2.0 is installed, automatic download is on, and 1.3.0 is the latest release
- **WHEN** the check completes
- **THEN** the banner shows "Version 1.3.0 is available" and the download starts, and nothing is installed until the user confirms

#### Scenario: Newer version with automatic download off
- **GIVEN** version 1.2.0 is installed, automatic download is off, and 1.3.0 is the latest release
- **WHEN** the check completes
- **THEN** the banner shows "Version 1.3.0 is available" with "Download" and "Release notes", one notification says 1.3.0 is available, and nothing is downloaded

#### Scenario: No update available
- **GIVEN** the installed version equals the latest published version
- **WHEN** the check completes
- **THEN** no banner or notification is shown

#### Scenario: Banner dismissed
- **GIVEN** the banner for 1.3.0 is shown and its download is running
- **WHEN** the user dismisses the banner
- **THEN** the banner stays hidden for the rest of the session, even after the daily check finds 1.3.0 again, and the download continues

#### Scenario: Platform without an installer in the release
- **GIVEN** the release has no installer for this computer (for example, no macOS build was available for 1.3.0)
- **WHEN** the check completes
- **THEN** the banner shows "Version 1.3.0 is available" with only "Release notes", and nothing is downloaded

### Requirement: Release pipeline on version tag
Pushing a git tag matching `v*` SHALL trigger a CI pipeline that releases the version named by the tag, writing it into the manifests before building. It SHALL build installers for Windows x64 (`.msi` and NSIS `.exe`) and macOS Apple Silicon (`.dmg`). macOS Intel is not built.

The release SHALL be published when the Windows build succeeded and the macOS build either succeeded or never got a runner; a macOS build that ran and failed SHALL block publication. A release without the macOS build SHALL say so in its notes. Every published installer SHALL have a `<installer name>.sha256` file in the release with its SHA-256.

#### Scenario: Tag push
- **GIVEN** a commit is tagged `v1.3.0` and the tag is pushed
- **WHEN** the release pipeline completes
- **THEN** a GitHub Release `v1.3.0` exists with the Windows `.msi` and `.exe` and one macOS `.dmg` file (Apple Silicon), each with its `.sha256` file

#### Scenario: Manifests behind the tag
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
- **THEN** the installers and their checksums are built and published, and they contain no OAuth secret or signing key

#### Scenario: No macOS runner available
- **GIVEN** the Windows build succeeded and the macOS job was cancelled before it ran any step
- **WHEN** the publish step runs
- **THEN** the release is published with the Windows installers and their checksums, and its notes say there is no macOS build in this release

#### Scenario: macOS build ran and failed
- **GIVEN** the Windows build succeeded and the macOS build ran and failed
- **WHEN** the publish step runs
- **THEN** the release stays a draft and the run fails

#### Scenario: Installer without checksum
- **GIVEN** a draft release whose installer has no `.sha256` file after the checksum step
- **WHEN** the publish step runs
- **THEN** the release stays a draft and the run fails, naming the installer

#### Scenario: Intel Mac sees the release page
- **GIVEN** an installed app on an Intel Mac finds a newer release
- **WHEN** the update banner is shown
- **THEN** it offers only the release page, since no Intel installer exists, and nothing is downloaded

## ADDED Requirements

### Requirement: Background update download
The system SHALL download the installer for this computer from the newer release into its own data folder, in the background, while syncing and the UI keep working. Progress SHALL be shown in the banner as a percentage and megabytes. The download SHALL resume after a dropped connection and SHALL be cancellable, keeping the partial file for a later resume. Only one download SHALL run at a time.

#### Scenario: Download with progress
- **GIVEN** an update to 1.3.0 is being downloaded
- **WHEN** 12 of 30 MB have arrived
- **THEN** the banner shows "Downloading 1.3.0… 40% · 12 of 30 MB" with "Cancel", and vaults keep syncing on schedule

#### Scenario: Connection drops
- **GIVEN** the download of 1.3.0 stopped at 12 MB because the network dropped
- **WHEN** the download is retried
- **THEN** it continues from 12 MB instead of starting over

#### Scenario: Download cancelled
- **GIVEN** the download of 1.3.0 is running
- **WHEN** the user chooses "Cancel"
- **THEN** the download stops, the banner offers "Download" again, and a later download resumes from the partial file

### Requirement: Verified update files only
A downloaded installer SHALL be usable only after its SHA-256 matches the checksum published with the release (its `.sha256` file, or the release API's digest). Without a published checksum, the system SHALL NOT download and SHALL offer only the release notes. A file that does not match SHALL be deleted and never run. Downloads SHALL come only from this repository's GitHub releases over HTTPS.

#### Scenario: Checksum mismatch
- **GIVEN** the downloaded installer's SHA-256 differs from the release's
- **WHEN** the download finishes
- **THEN** the file is deleted and the banner says the download was not valid, with "Retry"

#### Scenario: Release without checksums
- **GIVEN** the newer release has no `.sha256` file and no digest for this computer's installer
- **WHEN** the check completes
- **THEN** the banner offers only "Release notes" and nothing is downloaded

#### Scenario: Link outside the project's releases
- **GIVEN** a release response whose installer link points outside this repository's releases
- **WHEN** the check completes
- **THEN** that installer is ignored and nothing is downloaded from it

### Requirement: Installing a downloaded update
When a verified installer is ready, the banner SHALL say "Version X is ready" with "Restart to update" and "Later". "Restart to update" SHALL follow the Quit semantics (running syncs finish, final sync if Obsidian is open), then start the update and exit the app. "Later" SHALL keep the update ready. Configuration, accounts and vault state SHALL be kept.

#### Scenario: Restart to update on Windows
- **GIVEN** the 1.3.0 installer is downloaded and verified on Windows and no sync is running
- **WHEN** the user chooses "Restart to update"
- **THEN** the installer for the way the app was installed (`-setup.exe` or `.msi`) starts, the app exits, and after installation Obsidian Manager 1.3.0 starts with the same vaults and accounts

#### Scenario: Restart to update on macOS
- **GIVEN** the 1.3.0 `.dmg` is downloaded and verified on an Apple Silicon Mac
- **WHEN** the user chooses "Restart to update"
- **THEN** the `.dmg` opens in Finder, ready to drag Obsidian Manager onto Applications, and the app exits

#### Scenario: Sync running
- **GIVEN** a sync of `Lavoro` is running
- **WHEN** the user chooses "Restart to update"
- **THEN** the app shows "Finishing sync…", waits for the sync as on Quit, and only then starts the installer

#### Scenario: Later
- **GIVEN** the 1.3.0 update is ready
- **WHEN** the user chooses "Later"
- **THEN** the banner is hidden for this session, the update stays ready (a manual check shows "Restart to update" again), and the next app start shows the update as ready without downloading it again

#### Scenario: File changed before install
- **GIVEN** the downloaded installer no longer matches its checksum when "Restart to update" is chosen
- **WHEN** the system checks it before starting it
- **THEN** the installer is not started, the file is deleted, the app keeps running, and the banner offers "Download" again

### Requirement: Update preferences and manual check
Settings SHALL offer "Download updates automatically" (on by default, saved with the app's settings) and "Check for updates". A manual check SHALL always say its result: up to date, a newer version (shown again in the banner even if dismissed), or why the check failed. Automatic checks SHALL only log failures.

#### Scenario: Up to date
- **GIVEN** version 1.3.0 is installed and is the latest release
- **WHEN** the user chooses "Check for updates"
- **THEN** Settings says "Obsidian Manager 1.3.0 is the latest version"

#### Scenario: Manual check offline
- **GIVEN** GitHub is unreachable
- **WHEN** the user chooses "Check for updates"
- **THEN** Settings says the check failed because GitHub could not be reached, and the app keeps working

#### Scenario: Automatic download turned off
- **GIVEN** the user turns off "Download updates automatically"
- **WHEN** the app restarts and a newer release is found
- **THEN** nothing is downloaded until the user chooses "Download"

### Requirement: Cleanup of downloaded installers
At startup the system SHALL delete from its update folder the installers and partial downloads of versions equal to or older than the installed one. Files of newer versions SHALL be kept.

#### Scenario: After updating
- **GIVEN** Obsidian Manager 1.3.0 starts for the first time after the update
- **WHEN** startup completes
- **THEN** the 1.3.0 installer and any older installer or partial download are deleted from the update folder

### Requirement: Updates disabled in development builds
Development builds SHALL check for updates and show the banner, but SHALL NOT download or start installers.

#### Scenario: Dev build
- **GIVEN** the app runs from `make dev` and a newer release exists
- **WHEN** the check completes
- **THEN** the banner offers only "Release notes"
