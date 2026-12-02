# Spec Delta

## Purpose

Lets the user arrange the vault library to fit many vaults: choose a grid or list layout, sort the vaults, and group them into named, collapsible groups. All of this is display only and persists across restarts.

## ADDED Requirements

### Requirement: Layout choice
The library SHALL offer two layouts, chosen with a toggle in the library header:
- **grid**: one card per vault, as today;
- **list**: one compact row per vault with name, provider and account, state, last successful sync, and the same actions.

Both layouts SHALL offer the same actions and drop targets.

#### Scenario: Switch to list
- **GIVEN** the library shows 8 vaults as cards
- **WHEN** the user selects the list layout
- **THEN** the same 8 vaults are shown as rows with their state and the actions "Open in Obsidian", "Sync now" and the "⋯" menu

#### Scenario: Drop onto a row
- **GIVEN** the list layout is active
- **WHEN** the user drops a file onto the row of `Lavoro`
- **THEN** the file is copied into `Lavoro` exactly as when dropped onto its card

### Requirement: Sort order
The library SHALL sort vaults by one key, ascending or descending, chosen by the user. The keys are name, date added, last successful sync and provider.

Name sorting SHALL be case-insensitive and follow the system locale. Vaults with no value for the key SHALL come last in either direction, ordered by name.

#### Scenario: Sort by last successful sync
- **GIVEN** `Lavoro` last synced successfully at 14:32, `Personale` at 09:10, and `Nuovo` never
- **WHEN** the user sorts by last successful sync, newest first
- **THEN** the order is `Lavoro`, `Personale`, `Nuovo`

#### Scenario: Default order
- **GIVEN** the user has never chosen a sort order
- **WHEN** the library opens
- **THEN** vaults are sorted by name, A to Z

### Requirement: Display-only groups
The user SHALL be able to create, rename and delete groups, and to move a vault into a group or back to "Ungrouped", from the vault's "⋯" menu or by dragging the vault onto a group header.

Groups are one level deep. A vault belongs to at most one group. Groups SHALL NOT move, rename or otherwise touch any file, locally or remotely.

#### Scenario: Group vaults
- **GIVEN** the vaults `Lavoro`, `Clienti` and `Personale` are ungrouped
- **WHEN** the user creates the group "Work" and moves `Lavoro` and `Clienti` into it
- **THEN** the library shows a "Work" section with those two vaults and an "Ungrouped" section with `Personale`, and no file or remote folder changes

#### Scenario: Delete a group
- **GIVEN** the group "Work" contains `Lavoro`
- **WHEN** the user deletes the group "Work"
- **THEN** `Lavoro` moves to "Ungrouped" and stays in the library

#### Scenario: Duplicate group name
- **GIVEN** a group "Work" exists
- **WHEN** the user creates or renames another group to "work"
- **THEN** the name is refused with "A group with this name already exists"

### Requirement: Group sections
When at least one group exists, the library SHALL show one section per group, with its name, vault count and a collapse control, followed by an "Ungrouped" section when any vault is ungrouped.

Groups SHALL appear in the order the user arranged them. Vaults inside each section SHALL follow the chosen sort order. A collapsed section SHALL show only its header.

#### Scenario: Collapse a group
- **GIVEN** the group "Archive" contains 5 vaults
- **WHEN** the user collapses "Archive"
- **THEN** only the header "Archive · 5" is shown, and the vaults still sync on schedule

#### Scenario: No groups
- **GIVEN** no group exists
- **WHEN** the library opens
- **THEN** vaults are shown without section headers, as today

### Requirement: Persistent library view
The layout, the sort key and direction, the groups with their order and collapsed state, and each vault's group SHALL persist across restarts.

Removing or deleting a vault SHALL drop it from its group. A group or vault reference that no longer exists SHALL be ignored, never shown as an error.

#### Scenario: Restart keeps the arrangement
- **GIVEN** the user chose the list layout, sorted by date added, and collapsed the group "Archive"
- **WHEN** the app restarts
- **THEN** the library opens in the list layout, sorted by date added, with "Archive" collapsed

### Requirement: Date added
Every vault SHALL have a date added: the moment it entered the library. Vaults added before this change SHALL get the best available estimate, from when their sync state was first created on this computer.

#### Scenario: Existing vault after update
- **GIVEN** `Lavoro` was added before this change, and its sync state folder was created on 3 March
- **WHEN** the user sorts by date added
- **THEN** `Lavoro` is placed as added on 3 March
