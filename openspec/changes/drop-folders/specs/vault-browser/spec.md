# Spec Delta

## MODIFIED Requirements

### Requirement: Drop files into a vault
Files and folders dropped onto an opened vault SHALL be copied into that vault's local folder, with visible progress, and then uploaded by a sync of that vault. A dropped folder SHALL be copied with its name and its whole content, keeping the inner structure. Files of any size up to the provider's limit SHALL be accepted. A name collision SHALL keep both files.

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

#### Scenario: Note dropped with its attachments folder
- **GIVEN** the vault `DnD` is opened and does not contain `assets`
- **WHEN** the user drops `Campagna.md` and the folder `assets`, which holds `mappa.png` and the empty folder `bozze`
- **THEN** the vault contains `Campagna.md`, `assets/mappa.png` and the empty folder `assets/bozze`, and the next sync of `DnD` uploads them

#### Scenario: Dropped folder already exists
- **GIVEN** the vault `DnD` already contains `assets/mappa.png`
- **WHEN** the user drops a folder `assets` holding `mappa.png` and `stemma.png`
- **THEN** both go into the existing `assets` folder, the new map is kept as `assets/mappa (2).png`, and nothing is overwritten

#### Scenario: Confirmation counts the copied files
- **GIVEN** the vault `DnD` is opened
- **WHEN** the user drops one folder holding 12 files in subfolders
- **THEN** the confirmation says 12 files were copied, and the progress bar covers the bytes of all 12

### Requirement: A drop is checked whole before copying
Before copying anything, the app SHALL check every dropped item and every file inside dropped folders. If any check fails, the app SHALL copy nothing and SHALL show which item caused the refusal. A drop SHALL be refused when an item cannot be read, when a file exceeds the provider's size limit, or when a dropped folder is the destination or contains it.

#### Scenario: One file inside a folder is over the limit
- **GIVEN** a OneDrive vault
- **WHEN** the user drops `notes.md` and a folder `video` holding a 300 GB file
- **THEN** the drop is refused with a message naming that file and the 250 GB limit, and `notes.md` is not copied

#### Scenario: Vault folder dropped onto itself
- **GIVEN** the vault `DnD` is opened
- **WHEN** the user drops the local folder of `DnD`, or a folder that contains it, onto `DnD`
- **THEN** the drop is refused with a message that a folder cannot be copied into itself, and nothing is copied

#### Scenario: Item disappears before the drop
- **GIVEN** the user drags `a.md` and `b.md`
- **WHEN** `b.md` is deleted before the drop completes
- **THEN** the drop is refused with a message naming `b.md`, and `a.md` is not copied

### Requirement: Links inside dropped folders are not followed
Symbolic links and other entries that are neither files nor folders, found inside a dropped folder, SHALL be skipped and not copied. The confirmation SHALL say how many were skipped.

#### Scenario: Folder with a link
- **GIVEN** a folder `progetti` holding `piano.md` and a symbolic link `archivio` to another folder
- **WHEN** the user drops `progetti` onto a vault
- **THEN** only `progetti/piano.md` is copied, and the confirmation says 1 item was skipped
