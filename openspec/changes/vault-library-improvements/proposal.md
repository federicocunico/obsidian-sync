# Proposal

## Why

Using the vault library day to day showed four gaps:

- In the vault browser, every folder shows **Modified: 1 Jan 2000**. rclone uses that placeholder for folders whose backend has no folder time (Dropbox, OneDrive, MEGA).
- There is no way to **delete** a vault. The only option is "Remove from library", hidden in Settings, which keeps every file.
- The final sync after Obsidian closes is **slow to start**: two absent polls at 5 s intervals means up to about 10 s. It also runs only when the whole Obsidian app quits. Closing one vault's window while others stay open syncs nothing until the next interval, and a full quit syncs every vault, even ones that were never open.
- With more than a few vaults, the library has **no list view, no sort order and no grouping**. Cards are shown in insertion order, with the last-used vault first.

## What Changes

- **Folder modification time in the browser**: rclone's year-2000 placeholder is treated as "unknown". A folder's time becomes the newest time found in its listed contents, and a dash is shown when no time is known.
- **Delete a vault**: a "Delete vault…" action in the card menu and in Settings opens one dialog with three scopes:
  - remove from the library only (today's behaviour);
  - also delete the local folder (to the system Trash or Recycle Bin);
  - also delete the remote folder (to the provider's trash where it has one).
  
  Any scope that deletes files requires typing the vault's full name. Deleting files is refused while Obsidian has that vault open or while a sync of it is running.
- **Faster, per-vault close detection**:
  - The process monitor polls every 2 s and confirms a close after two absent polls, so detection takes at most about 4 s.
  - The app also watches the per-vault `open` flags in Obsidian's `obsidian.json`. When a vault's window closes while Obsidian keeps running, a final sync of that vault starts.
  - When Obsidian quits, final syncs run only for the vaults that were open in that session (fallback: every vault, when the open set is unknown).
- **Library layout, sorting and groups**:
  - Grid or list layout, chosen with a toggle.
  - Sort by name, date added, last successful sync or provider, ascending or descending.
  - User-defined groups (one level, display only: no file moves) that can be collapsed and renamed, with vaults moved between them from the card menu or by drag and drop.
  - Layout, sort, groups and their collapsed state persist in `config.json`.
- New per-vault data:
  - `added_at` on the vault, backfilled for existing vaults from the creation time of their state folder;
  - `last_success_at` in the per-vault sync state.
- UI changes follow mockups made with the Artifact "Design" type and approved before the UI tasks start.

## Capabilities

### New Capabilities
- `library-organization`: library layout (grid or list), sort order, display-only groups, and how they persist.
- `vault-deletion`: deleting a vault's files locally and/or remotely, with name confirmation, safety gates and recovery through the trash.

### Modified Capabilities
These capabilities are introduced by the in-flight change `obsidian-manager-multicloud`, which must be archived before this one.
- `vault-browser`: "Listing folders and files": a folder's modification time is derived from its contents, and rclone's placeholder is never shown.
- `vault-library`: "Remove a vault from the library" becomes the "library only" scope of the delete dialog, and the vault gains its date added.
- `obsidian-launcher`: "Final sync on Obsidian exit": faster detection, per-vault window close, and finals limited to the vaults that were open.

## Impact

- **Rust**:
  - `obsidian/monitor.rs` (poll interval, open-vault watcher);
  - `obsidian/registry.rs` (read the `open` flags);
  - `startup_flow.rs` (per-vault finals);
  - `sync/engine.rs` `parse_listing` (folder times);
  - `library.rs` and `app_state.rs` (delete scopes, `added_at`);
  - `sync/coordinator.rs` (a new `DeleteRemote` job under the engine lock, and `last_success_at`);
  - `config/model.rs` (a `library_view` config block, new fields with serde defaults, no schema bump);
  - `commands.rs` (`delete_vault`, `set_library_view`).
- **rclone**: `purge` on the vault's remote folder, using each backend's trash defaults (Drive `use_trash`, OneDrive and MEGA without `hard_delete`; Dropbox keeps deleted files recoverable).
- **New dependency**: the `trash` crate (Windows Recycle Bin, macOS Trash).
- **Frontend**:
  - `views/library.ts` (layout, sort, groups, delete entry);
  - `views/vault.ts` (the "Remove from library" button becomes "Delete vault…");
  - a new `views/deletedialog.ts`;
  - `views/browser.ts` and `format.ts` (unknown dates);
  - `styles.css`, `types.ts` and `api.ts`.
- **Platforms**: Windows x64 and macOS Apple Silicon only.
