# Spec Delta

## Purpose

Keeps complete copies of the chosen vaults on the phone and sends the user's edits back to Dropbox,
so that notes work without a connection and no version of a note is ever lost.

## ADDED Requirements

### Requirement: Choose the vaults to keep
The user SHALL choose which vaults to keep on the phone. Before a download starts, the app SHALL show
the number of files and their total size, and SHALL refuse a vault that does not fit in the space
available.

#### Scenario: Adding a vault
- **GIVEN** the vault `Work` has 420 files, 310 MB in total
- **WHEN** the user taps "Add to this phone" on `Work`
- **THEN** the app shows "420 files, 310 MB" and starts the download only after the user confirms

#### Scenario: Not enough space
- **GIVEN** the phone lets the app store 200 MB more
- **WHEN** the user adds a vault of 310 MB
- **THEN** the app says how much space is missing and downloads nothing

### Requirement: Whole vault available offline
The app SHALL download every note and every attachment of a kept vault, notes first. Once the
download is complete, every file SHALL open without a connection.

#### Scenario: Notes before attachments
- **GIVEN** a vault with 400 notes and a 200 MB video
- **WHEN** the first download is running and the notes have arrived
- **THEN** the notes can be read and searched while the video is still downloading

#### Scenario: Photo without a connection
- **GIVEN** the vault is complete and the phone is offline
- **WHEN** the user opens a note with an embedded photo they never opened before
- **THEN** the photo is shown

### Requirement: Downloads continue where they stopped
The app SHALL show the progress of a download and say that it runs only while the app is open. After
an interruption, the download SHALL continue with what is missing, also inside a large file.

#### Scenario: Phone locked during a large download
- **GIVEN** 150 MB of a 200 MB video were downloaded when the phone was locked
- **WHEN** the user opens the app again
- **THEN** the download continues, and at most the last 8 MB are downloaded again

### Requirement: Files left out
The app SHALL NOT download or show `.obsidian/`, `.trash/`, `.DS_Store`, `Thumbs.db`, `desktop.ini`,
names starting with `._` or `~$`, macOS folder-icon files, or the desktop app's temporary test files.

#### Scenario: Obsidian's settings
- **GIVEN** the vault contains `.obsidian/app.json`
- **WHEN** the vault is downloaded
- **THEN** that file is neither stored on the phone nor listed

### Requirement: Changes from other devices arrive
The app SHALL look for changes when it opens, when the user returns to it, every minute while it is
on screen, and on "Sync now". It SHALL download only the files that changed and remove those deleted
in Dropbox.

#### Scenario: Edited on the computer
- **GIVEN** `Plan.md` was edited on a computer and synced to Dropbox
- **WHEN** the user returns to the phone app
- **THEN** `Plan.md` shows the new text, and no unchanged file is downloaded

#### Scenario: Note open while it changes
- **GIVEN** the user is reading `Plan.md` and has no unsent edit in it
- **WHEN** a new version arrives
- **THEN** the note is updated in place, at the same scroll position

#### Scenario: Change list no longer valid
- **GIVEN** Dropbox reports that the app's position in the list of changes is no longer valid
- **WHEN** the app syncs
- **THEN** it reads the whole list again, downloads only what differs, and keeps the edits not uploaded yet

### Requirement: Edits are safe before they are uploaded
Every edit SHALL be saved on the phone within one second of the user's last keystroke and uploaded
when there is a connection. The app SHALL show which notes wait to be uploaded.

#### Scenario: Editing offline
- **GIVEN** the phone is offline
- **WHEN** the user edits `Plan.md`, closes the app and opens it again
- **THEN** the edit is there, and `Plan.md` is marked "Not uploaded yet"

#### Scenario: Back online
- **GIVEN** three notes wait to be uploaded
- **WHEN** the connection returns while the app is open
- **THEN** all three are uploaded and the marks disappear

#### Scenario: Interrupted upload
- **GIVEN** Dropbox stored an upload but its answer never reached the phone
- **WHEN** the app tries again
- **THEN** the note counts as uploaded and no conflict copy is created

### Requirement: Notes are never overwritten silently
An upload SHALL replace a note in Dropbox only if the note is still the version the edit started
from. Otherwise the phone's version SHALL be uploaded next to it as `<name>.conflict<N>.<ext>`, with
the first free number, and the note SHALL keep the other version. The user SHALL be told.

#### Scenario: Same note edited on phone and computer
- **GIVEN** `Plan.md` was edited on the phone offline and on a computer that already synced
- **WHEN** the phone uploads its edit
- **THEN** `Plan.md` holds the computer's text, `Plan.conflict1.md` holds the phone's, and the app lists the conflict

#### Scenario: Conflict while the editor is open
- **GIVEN** the user is still typing in `Plan.md` when its upload finds a conflict
- **WHEN** the conflict copy is created
- **THEN** the editor keeps the user's text and continues on `Plan.conflict1.md`, and a notice says so

#### Scenario: Same change on both sides
- **GIVEN** the phone's version and the one in Dropbox have the same content
- **WHEN** the phone uploads its edit
- **THEN** no conflict copy is created

#### Scenario: Seen from the desktop app
- **GIVEN** the phone created `Plan.conflict1.md`
- **WHEN** the desktop app syncs that vault
- **THEN** it lists `Plan.md` as a conflict, as it does for its own

### Requirement: An edit wins over a deletion
When a note was edited on one side and deleted on the other, the edited note SHALL be kept.

#### Scenario: Edited on the phone, deleted elsewhere
- **GIVEN** the user edited `Plan.md` offline and it was deleted in Dropbox meanwhile
- **WHEN** the phone uploads the edit
- **THEN** `Plan.md` exists again in Dropbox with the phone's text

#### Scenario: Deleted on the phone, edited elsewhere
- **GIVEN** the user deleted `Plan.md` offline and it was edited on a computer meanwhile
- **WHEN** the phone sends the deletion
- **THEN** `Plan.md` is not deleted in Dropbox, it appears again on the phone, and the app says why

### Requirement: Resolve a conflict on the phone
The app SHALL list the conflict copies in each vault, whichever device created them. For each, it
SHALL show the note and the copy with their differences marked, and offer to keep the note, keep the
copy, or keep both.

#### Scenario: Keep the copy
- **GIVEN** `Plan.md` and `Plan.conflict1.md`
- **WHEN** the user chooses "Keep the copy"
- **THEN** `Plan.md` gets the copy's text, `Plan.conflict1.md` is deleted, and the conflict leaves the list

#### Scenario: Two copies made by the desktop app
- **GIVEN** the desktop app left `Plan.conflict1.md` and `Plan.conflict2.md`, and there is no `Plan.md`
- **WHEN** the user opens the conflict
- **THEN** the two copies are compared, and the one they keep becomes `Plan.md`

### Requirement: One sync at a time
The app SHALL run at most one sync at a time on a phone, also when it is open in more than one tab or
window.

#### Scenario: Two tabs
- **GIVEN** the app is open in two tabs on Android
- **WHEN** both start a sync
- **THEN** one waits for the other, and no file is uploaded twice

### Requirement: Failed syncs explain themselves
When a sync fails, the app SHALL say why in plain words and try again by itself when that can help. A
file that cannot be downloaded or uploaded SHALL be listed with its reason and SHALL NOT stop the
others.

#### Scenario: Dropbox is full
- **GIVEN** the user's Dropbox has no space left
- **WHEN** the phone uploads an edit
- **THEN** the app says that Dropbox is full, keeps the edit marked "Not uploaded yet", and still downloads changes

#### Scenario: Too many requests
- **WHEN** Dropbox asks the app to slow down
- **THEN** the app waits as long as Dropbox says and continues, without an error message

### Requirement: Remove a vault from the phone
"Remove from this phone" SHALL delete the phone's copy of a vault and SHALL NOT change Dropbox. If
the vault has edits not uploaded yet, the app SHALL name them and ask for confirmation.

#### Scenario: Freeing space
- **WHEN** the user removes `Archive` from the phone
- **THEN** its files leave the phone, its space is free, and `Archive` is still complete in Dropbox
