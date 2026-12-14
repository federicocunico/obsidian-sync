# vault-browser Specification

## Purpose

Lets the user see what is stored under an account's vault root, recognise the Obsidian vaults there, and open or create vaults without leaving the app.

## Requirements

### Requirement: Vault root per account
Each connected account SHALL have a vault root folder, `/Obsidian` by default. The user SHALL be able to change it to any folder the account can access. When the root does not exist, the system SHALL create it the first time the account's vaults are listed.

#### Scenario: Default root created
- **GIVEN** a newly connected Dropbox account with no `/Obsidian` folder
- **WHEN** the browser opens for that account
- **THEN** `/Obsidian` is created and shown as an empty root with a "New vault" action

#### Scenario: Root moved to an existing folder
- **GIVEN** the user keeps vaults in `/Documenti/Note`
- **WHEN** they set the root to `/Documenti/Note`
- **THEN** the browser lists the contents of `/Documenti/Note`

### Requirement: Nothing outside the root is touched
The system SHALL NOT create, modify or delete anything outside an account's vault root, except creating the root itself.

#### Scenario: Other folders untouched
- **GIVEN** the Dropbox account also contains `/Foto` and `/Lavoro`
- **WHEN** the user browses, opens vaults and syncs
- **THEN** no file outside `/Obsidian` is created, changed or deleted

### Requirement: Listing folders and files
The browser SHALL list the folders and files of the current folder under the root, with name, kind, size and modification time, and SHALL let the user enter subfolders and go back up to the root. Listing SHALL show progress while loading and a mapped cause when it fails.

#### Scenario: Browse into a folder
- **GIVEN** the root contains the folder `Archivio` with two PDFs
- **WHEN** the user opens `Archivio`
- **THEN** both PDFs are listed with their sizes and dates, and a breadcrumb leads back to the root

#### Scenario: Listing offline
- **GIVEN** the machine is offline
- **WHEN** the browser loads
- **THEN** it shows "Network unreachable" with a Retry action

### Requirement: Vault recognition
A folder SHALL be marked as a vault when it directly contains an `.obsidian` folder. A vault already in the library SHALL be marked as opened and show its sync state.

#### Scenario: Vault and plain folder
- **GIVEN** the root contains `Lavoro/.obsidian/` and `Archivio/` without `.obsidian`
- **WHEN** the root is listed
- **THEN** `Lavoro` is marked as a vault with an "Open" action and `Archivio` as a folder with a "Create vault here" action

### Requirement: Open a remote vault
"Open" SHALL add the vault to the library, ask for its local folder, preview and run the initial sync, and then open it in Obsidian.

#### Scenario: Open an existing vault
- **GIVEN** the remote vault `Lavoro` is not in the library
- **WHEN** the user clicks "Open" and accepts the proposed local folder
- **THEN** the files are downloaded after a preview, the vault appears in the library, and Obsidian opens on it

### Requirement: Create a vault
"New vault" SHALL create a named folder under the current folder together with a local folder and an empty `.obsidian` folder, then sync and open it. "Create vault here" SHALL turn an existing plain folder into a vault in the same way, keeping its files.

#### Scenario: New empty vault
- **WHEN** the user creates the vault `Diario` in the root
- **THEN** `/Obsidian/Diario/.obsidian` exists remotely, a local folder is created and synced, and Obsidian opens on it

#### Scenario: Existing folder becomes a vault
- **GIVEN** the plain folder `Archivio` holds two PDFs
- **WHEN** the user clicks "Create vault here"
- **THEN** the two PDFs are downloaded into the new local vault and remain on the remote

### Requirement: Drop files into a vault
Files dropped onto an opened vault SHALL be copied into that vault's local folder, with visible progress, and then uploaded by a sync of that vault. Files of any size up to the provider's limit SHALL be accepted. A name collision SHALL keep both files.

#### Scenario: Large video dropped
- **GIVEN** the vault `Lavoro` is opened
- **WHEN** the user drops a 4 GB video onto it
- **THEN** the file is copied into the local vault with a progress bar and then uploaded by the next sync of `Lavoro`

#### Scenario: Same name exists
- **GIVEN** `Lavoro` already contains `report.pdf`
- **WHEN** the user drops another `report.pdf`
- **THEN** the new file is kept as `report (2).pdf` and nothing is overwritten

#### Scenario: Over the provider limit
- **GIVEN** a OneDrive vault
- **WHEN** the user drops a 300 GB file
- **THEN** the copy is refused with a message that OneDrive accepts files up to 250 GB
