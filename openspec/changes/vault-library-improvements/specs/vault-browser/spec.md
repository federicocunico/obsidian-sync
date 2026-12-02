# Spec Delta

## MODIFIED Requirements

### Requirement: Listing folders and files
The browser SHALL list the folders and files of the current folder under the root, with name, kind, size and modification time, and SHALL let the user enter subfolders and go back up to the root. Listing SHALL show progress while loading and a mapped cause when it fails.

A folder's modification time SHALL be the newest of its own time and the times of the contents that were listed with it. A time at or before 1 January 2000 00:00 UTC is a placeholder and SHALL count as unknown. A folder with no known time SHALL show a dash, never a placeholder date.

#### Scenario: Browse into a folder
- **GIVEN** the root contains the folder `Archivio` with two PDFs
- **WHEN** the user opens `Archivio`
- **THEN** both PDFs are listed with their sizes and dates, and a breadcrumb leads back to the root

#### Scenario: Listing offline
- **GIVEN** the machine is offline
- **WHEN** the browser loads
- **THEN** it shows "Network unreachable" with a Retry action

#### Scenario: Folder without its own time
- **GIVEN** on Dropbox the vault folder `Lavoro` reports no time, and its note `Inbox.md` was modified on 28 November
- **WHEN** the root is listed
- **THEN** `Lavoro` shows 28 November as its modification time, not 1 January 2000

#### Scenario: Empty folder without a time
- **GIVEN** the folder `Vuota` is empty and its backend reports no folder time
- **WHEN** the root is listed
- **THEN** `Vuota` shows "—" as its modification time
