# Design

## Context

`drop_files` (`commands.rs`) receives the dropped paths from the webview's native drop event and
calls `library::copy_into` once per path. `copy_into` refuses anything that is not a file, checks
the provider size limit, writes under `.<name>.om-partial` and renames to a free name
(`free_name`, never overwriting). The only up-front check is the size of each top-level path, and
it treats an unreadable path as size 0. The command then submits a manual sync of the vault.

The rclone side is untouched: no new arguments, filters or baseline fields, so the sidecar
lifecycle, the engine lock and `--resync` recovery behave as today. The dropped files are ordinary
new files under path1 for the next `bisync` run.

## Goals / Non-Goals

**Goals:**
- Folder drops with structure kept, merge into an existing folder of the same name.
- One validation pass over the whole drop before the first byte is written.
- Progress and confirmation that describe the whole drop.

**Non-Goals:**
- Excluding `*.om-partial` from sync. It would change the filters file, whose hash is in every
  vault's baseline fingerprint, and pause every vault for a guided resync. See Risks.
- Undo of a drop that fails during the copy (disk full, file locked): files already copied stay.
- Dropping onto a specific folder of the browser other than the existing `data-drop-sub` target.

## Decisions

**1. Plan first, then copy (`library::plan_drop` + `library::run_drop`).**
`plan_drop(sources, dest, kind)` walks every source with `symlink_metadata` (never following
links) and returns a `DropPlan`: the list of `(src_file, dest_dir)` pairs, the empty folders to
create, the top-level destination paths, the total bytes, and the skipped count. Every check
happens here: unreadable source, size over the limit (message names the file), a folder that is
the destination or one of its ancestors (compared on normalized, canonical paths). `run_drop`
then creates the folders and copies each file with the existing `copy_into`.
*Alternative:* validate inside the copy loop, as today. Rejected: it is what leaves half drops.

**2. Merge into an existing folder, collisions per file.**
A dropped `assets` goes to `<dest>/assets`; when that exists, its files are placed inside it and
each file name collision uses `free_name`. *Alternative:* copy as `assets (2)`. Rejected: the
attachments would no longer sit where the user keeps them, and Obsidian links resolve by name
anyway, so a renamed folder gains nothing.

**3. Reuse `copy_into` per file.**
It already gives the temporary name, the re-check of the free name and the cleanup on error. The
progress callback gets per-file bytes; `drop_files` adds the bytes of the files already done, so
`drop://progress` reports `copied`/`total` for the whole drop and `file` for the current file.

**4. Return shape.** `drop_files` returns
`{ paths: string[], files: number, renamed: number, skipped: number }`. `paths` are the final
top-level destinations. `renamed` is counted in Rust (top-level items that got a free name),
because skipped top-level links make an index match against the dropped paths unreliable.
The confirmation text is built by `dropSummary` in `format.ts`, unit-tested with Vitest.

**5. Entries that are neither file nor folder** (symlinks, junctions, devices) are skipped and
counted. A top-level dropped symlink is skipped the same way. On Windows a junction reports as a
symlink through `symlink_metadata`, which is what keeps the walk from looping.

## Risks / Trade-offs

- [A periodic sync starts while a large folder is being copied] → it can upload an
  `.x.om-partial` temporary file; the next run removes it remotely and uploads the final file.
  This already applies to single-file drops and is not made worse; the manual sync submitted at
  the end of the drop settles it.
- [A failure in the middle of the copy (disk full, file locked)] → the copied files stay, the
  error names the file, and no temporary file is left behind. Validation removes the predictable
  causes; the rest cannot be ruled out without staging a full copy, which doubles disk use.
- [A huge folder dropped by mistake] → the plan is built before copying, so the total is known
  up front; the hint shows the count of dropped items. No confirmation dialog is added (out of
  scope; dialogs are avoided in the drop flow).
- [Comparing the vault with a dropped folder on case-insensitive file systems] → both paths go
  through `paths::normalize` and the comparison is case-insensitive on Windows and macOS.
