# app-identity Specification

## Purpose

Defines how the app presents itself (name, unofficial status, logo) and how an installation of the earlier "Obsidian GDrive Launcher" becomes "Obsidian Manager" without losing settings or sync state.

## Requirements

### Requirement: Product name and unofficial notice
The application SHALL be named "Obsidian Manager". The About screen, the first-run screen, the installers' description and the README SHALL state "Unofficial — not affiliated with Obsidian". The app SHALL use its own logo and SHALL NOT use Obsidian's logo or icon.

#### Scenario: About screen
- **WHEN** the user opens About
- **THEN** it shows "Obsidian Manager", the version, and "Unofficial — not affiliated with Obsidian"

#### Scenario: First run
- **WHEN** the app starts for the first time
- **THEN** the welcome screen shows the unofficial notice

### Requirement: Import of a v0.1 installation
On its first start, if no Obsidian Manager configuration exists but an "Obsidian GDrive Launcher" configuration does, the system SHALL import it: the bound vault becomes the first library vault with its account, remote folder, local folder, interval and exclusions, and its sync baseline is kept so no resync is required. The old files SHALL be left in place.

#### Scenario: Upgrade from v0.1.0
- **GIVEN** v0.1.0 synced `~/Notes` with a Dropbox folder `/Obsidian/Notes`
- **WHEN** Obsidian Manager starts for the first time
- **THEN** the library contains `Notes` linked to that Dropbox folder, and the next sync runs without a resync

#### Scenario: Corrupt old configuration
- **GIVEN** the old configuration cannot be read
- **WHEN** Obsidian Manager starts
- **THEN** nothing is imported, the user is told why, and the normal first-run flow starts

#### Scenario: Fresh install
- **GIVEN** neither configuration exists
- **WHEN** the app starts
- **THEN** the first-run flow starts and nothing is imported

### Requirement: Imported Google login keeps working
A Google Drive account imported from v0.1 SHALL keep its stored token and the user's own OAuth client, so that syncing continues without a new login.

#### Scenario: Google account imported
- **GIVEN** v0.1.0 used Google Drive with the user's own client
- **WHEN** the configuration is imported
- **THEN** the Google account is listed as "advanced" and the first sync succeeds without logging in again
