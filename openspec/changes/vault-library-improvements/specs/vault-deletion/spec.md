# Spec Delta

## Purpose

Lets the user delete a vault from one dialog: remove it from the library only, or also delete its local folder and/or its remote folder. Typed-name confirmation, safety gates and recovery through the trash guard against data loss.

## ADDED Requirements

### Requirement: Delete dialog with scopes
A "Delete vault…" action in the vault's "⋯" menu and in its Settings SHALL open one dialog with three scopes:
- **library only**: the default;
- **library and this computer**: also deletes the local folder;
- **everywhere**: also deletes the local folder and the remote folder.

The dialog SHALL show the local path, the provider and account, and the remote path that each scope would delete.

#### Scenario: Open the dialog
- **GIVEN** the vault `Lavoro` is in the library, local folder `C:\Users\me\Documents\Lavoro`, Dropbox remote `Obsidian/Lavoro`
- **WHEN** the user picks "Delete vault…" from its menu
- **THEN** the dialog shows the three scopes with "library only" selected, both paths, and the provider "Dropbox"

### Requirement: Typed-name confirmation
Any scope that deletes files SHALL keep the delete button disabled until the user types the vault's exact name. The match is case-sensitive, after trimming spaces at both ends. The "library only" scope SHALL need only a click.

#### Scenario: Name mismatch
- **GIVEN** the user chose "everywhere" for the vault `Lavoro`
- **WHEN** the user types `lavoro`
- **THEN** the delete button stays disabled

#### Scenario: Name matches
- **GIVEN** the user chose "library and this computer" for the vault `Lavoro`
- **WHEN** the user types `Lavoro`
- **THEN** the delete button is enabled and reads "Delete Lavoro from this computer"

### Requirement: Library only keeps files
The "library only" scope SHALL behave as removing the vault from the library: syncing stops, its settings and sync state are forgotten, and no file is deleted, locally or remotely.

#### Scenario: Library only
- **GIVEN** the vault `Personale` is in the library
- **WHEN** the user deletes it with "library only"
- **THEN** it disappears from the library, and its local and remote folders still contain all files

### Requirement: Recoverable deletion
A deleted local folder SHALL go to the system Trash (macOS) or Recycle Bin (Windows), never be erased outright. A deleted remote folder SHALL use the provider's trash or deleted-files area where the provider has one.

If the local folder cannot be moved to the trash, it SHALL NOT be deleted, and the user SHALL be told why.

#### Scenario: Restore from the Recycle Bin
- **GIVEN** the user deleted `Lavoro` with "library and this computer" on Windows
- **WHEN** the user opens the Recycle Bin
- **THEN** the folder `Lavoro` is there and can be restored

#### Scenario: Trash unavailable
- **GIVEN** the local folder is on a drive without a Recycle Bin
- **WHEN** the user confirms "library and this computer"
- **THEN** nothing is deleted, the vault stays in the library, and the dialog says the folder could not be moved to the Recycle Bin

### Requirement: Safety gates
Deleting files SHALL be refused while Obsidian has the vault open, or while a sync or another job for that vault is running or queued. The dialog SHALL say which condition blocks it and allow retrying once it clears.

Deleting the remote folder SHALL be refused unless the remote path is inside the account's vault folder and is not the vault folder itself.

#### Scenario: Vault open in Obsidian
- **GIVEN** Obsidian is running with `Lavoro` open
- **WHEN** the user confirms "everywhere" for `Lavoro`
- **THEN** nothing is deleted and the dialog says "Close Lavoro in Obsidian first"

#### Scenario: Sync running
- **GIVEN** a sync of `Lavoro` is running
- **WHEN** the user confirms a scope that deletes files
- **THEN** nothing is deleted until the sync has ended. The dialog shows "Waiting for the current sync…" and lets the user cancel.

### Requirement: Order and partial failure
For "everywhere", the system SHALL stop syncing the vault before deleting anything. It SHALL delete the remote folder first, then the local folder, then remove the vault from the library.

If a step fails, the steps already done SHALL stay done. The vault SHALL stay in the library with syncing paused, and the user SHALL be told exactly which parts were deleted and which were not.

#### Scenario: Remote deletion fails offline
- **GIVEN** the machine is offline
- **WHEN** the user confirms "everywhere" for `Lavoro`
- **THEN** no local file is deleted, `Lavoro` stays in the library with syncing paused, and the dialog says the remote folder could not be deleted: "Network unreachable"

#### Scenario: Everything deleted
- **GIVEN** the machine is online and `Lavoro` is closed in Obsidian
- **WHEN** the user confirms "everywhere"
- **THEN** the remote folder is in the provider's trash, the local folder is in the system trash, and `Lavoro` is no longer in the library
