# Proposal

## Why

Dropping a note together with its attachment folder (for example `Campagna.md` and `assets/`)
copies the note and refuses the folder with "Only files can be dropped (not folders)". The note
then syncs without its images, and the refusal toast disappears after a few seconds. The check runs
per item while copying, so a drop can also stop halfway with some items copied and others not.

## What Changes

- A dropped folder is copied into the vault recursively, keeping its name and inner structure
  (including empty subfolders), so `![[mappa-isola.png]]` in a note finds `assets/mappa-isola.png`.
- A dropped folder whose name already exists in the destination is merged into it. Files inside it
  keep the existing rule: a name collision keeps both files (`map (2).png`), nothing is overwritten.
- The whole drop is checked before anything is copied: missing or unreadable items, a file over
  the provider's size limit anywhere inside a dropped folder, or a folder dropped into itself
  (the vault or one of its parents) refuse the whole drop, and nothing is copied.
- Progress covers the whole drop (bytes copied of the total), and the confirmation counts the files
  copied, not the dropped items.
- Symbolic links inside a dropped folder are not followed and not copied.

## Capabilities

### New Capabilities

_None._

### Modified Capabilities

- `vault-browser`: the "Drop files into a vault" requirement now accepts folders and checks the
  whole drop before copying.

## Impact

- `src-tauri/src/library.rs`: a drop plan (walk, validate, totals) and a copy step that reuses the
  existing per-file copy (temporary name, never overwrite).
- `src-tauri/src/commands.rs`: `drop_files` validates the plan first, reports cumulative progress
  and returns the destination paths and the file count.
- `src/drop.ts`, `src/api.ts`: hint and toast wording ("items", file count), new return shape.
- No change to the sync engine, the filters file or the vault baselines: no resync is needed.
- Desktop only (Windows and macOS), as the rest of the app.
