# Design

## Context

See proposal.md (Why) for the motivation. What exists today:

- **Browser listing**: `sync/engine.rs::parse_listing` maps `rclone lsjson -R --max-depth 2` output 1:1. A folder's `ModTime` is passed through unchanged. rclone reports `2000-01-01T00:00:00Z` for folders on backends without folder times.
- **Removal**: `library::remove_vault` and `AppCore::remove_vault` forget a vault and its state and filters. The UI exposes this as "Remove from library" in `views/vault.ts`, behind a `confirm()`.
- **Obsidian monitor**: `obsidian/monitor.rs` polls processes with sysinfo every 5 s and confirms a close after 2 absent polls. In `startup_flow.rs`, `Transition::Closed` submits `Job::Sync(id, Final)` for every vault.
  - `obsidian/registry.rs` already reads `obsidian.json` (paths only) and writes it only while Obsidian is closed.
- **Coordinator** (`sync/coordinator.rs`): the single owner of the engine. One job at a time, a per-vault pending map, `PauseReason` on the vault state, `save_state` hooks.
- **Library UI** (`views/library.ts`): a card grid ordered by `orderedVaults()` (last used first). `drop.ts` uses the native Tauri drag-drop events for OS files, so HTML5 drag and drop inside the webview is not available on Windows.
- **Config**: `Config` and `Vault` are serde structs at schema v2 without `deny_unknown_fields`. New fields with `#[serde(default)]` are backward compatible.

Mockups (Artifact "Design" canvas, private to the maintainer): https://claude.ai/artifact/8Wp9KQdsS1M4ZkFCG4WqCB. Its artboards:
1. library grid with groups, sort and the "Move to group" menu;
2. list layout;
3. delete dialog (interactive);
4. blocked and partial-failure states.

They use the app's own tokens from `styles.css`, not the organization's design system, so they match the screens already approved.

Approved by the user on 2026-12-02, with no changes requested.

## Goals / Non-Goals

**Goals:**
- Every remote deletion runs as a coordinator job under the engine's single-run guarantee, so it never overlaps a bisync of the same (or any) vault.
- Deletion is recoverable by default and fails closed: when the app cannot guarantee a trash, it does not delete.
- Close detection reuses the existing monitor thread. No new OS-specific process APIs.
- The library view state lives in `config.json` with the rest of the library, written through the existing atomic `persist`.

**Non-Goals:**
- Nested groups, manual drag-ordering of vaults inside a group, and per-group sync settings.
- Showing folder times deeper than the listed level. The browser keeps `--max-depth 2`, with no extra rclone calls.
- Emptying trashes, or deleting vaults that are not in the library (for example from the browser).
- Making periodic sync per-vault aware of which vaults are open. The open/closed interval stays global, as today.

## Decisions

### D1. Folder modification time from listed contents

The fix is a change in `parse_listing` only:
1. Parse each `ModTime` with chrono. A time `<= 2000-01-01T00:00:00Z` becomes `None`.
2. For each first-level folder, `modified` is the newest valid time among its own time and its listed children (paths `folder/<x>`, which `--max-depth 2` already returns).
3. Files keep their own time.

The frontend shows "—" for folders with `modified == null`, through a `shortDate` variant for table cells.

*Alternatives:*
- Hide the column for folders: loses useful information that is already in the listing.
- Run `lsjson` deeper or per folder: slower, and adds more engine-lock time.
- Use `--metadata`: not supported by every backend.

### D2. Delete as a three-step pipeline driven by `AppCore`, with the remote step as a coordinator job

New command: `delete_vault(vault_id, scope: "library" | "local" | "everywhere", confirm_name)`.

The backend checks `confirm_name == vault.name` (after trimming) again for the file scopes, and never trusts the UI.

Steps, each stopping the pipeline on failure:

1. **Gates.**
   - *Obsidian*: refuse when Obsidian is running and `obsidian.json` marks the vault's path `open: true`. When the process is running but the file cannot be read, refuse too: fail closed.
   - *Paths*: refuse unless all of these hold:
     - the local path is the vault's normalized `local_path`;
     - it is an existing directory;
     - it is not a drive root, the home folder, Documents or Desktop;
     - the remote path is non-empty, starts with the account root path plus `/`, and is not the root itself.
2. **Freeze.** A new coordinator message `Retire(vault_id, reply)`:
   - drops the vault's queued and pending jobs (their callers get `Rejected(Retiring)`);
   - sets `PauseReason::Deleting` so periodic ticks skip it;
   - replies once the vault has no active run. When a run of it is active, the reply waits for that run to end, and the dialog shows "Waiting for the current sync…".
   
   Cancelling in the dialog sends `Unretire`, which clears the pause.
3. **Remote** (scope "everywhere"): `Job::DeleteRemote(vault_id)` goes through the normal queue. It runs `rclone purge <section>:<remote_path>` through `RcloneRunner` with these settings:
   - the usual `--config`, `--use-json-log` and stats flags;
   - a deadline of 10 minutes, cancellable;
   - for Drive, `--drive-use-trash=true` explicitly.
   
   The other backends' defaults already keep deletions recoverable (OneDrive `hard_delete=false`, MEGA `hard_delete=false`, Dropbox deleted files). `rclone_conf.rs` must never write `hard_delete` or `use_trash=false`; a test asserts this.
   
   stderr JSON lines feed the existing accumulator, and failures map through `rclone::errors::match_lines`, the same as listings. A "directory not found" result counts as success: the folder is already gone.
   
   The job takes the engine lock like every job, so a bisync can never overlap it. No `--resync` is involved: the vault's baseline is being discarded.
4. **Local** (scopes "local" and "everywhere"): `trash::delete(local_path)` on a blocking task.
   - On Windows, the folder must first be on a drive where `GetDriveTypeW == DRIVE_FIXED`. Removable, network and RAM drives have no Recycle Bin, and the shell would delete permanently.
   - On macOS, `trashItemAtURL` fails when there is no Trash, and that error is surfaced as is.
5. **Library**: the existing `AppCore::remove_vault`, which also drops the vault's group membership (see D4). If Obsidian is not running and a file scope was used, also unregister the vault from `obsidian.json` (the existing backup-and-atomic-write path). If Obsidian is running, leave the entry: Obsidian marks it as missing.

On a failure after step 2, the vault stays in the library with `PauseReason::DeletionIncomplete`. The command returns a `DeleteReport { remote: Done|Failed(cause)|Skipped, local: …, library: … }`, which the dialog renders as the step list in the mockup.

"Library only" runs steps 2 and 5, without gates or name confirmation.

*Alternatives:*
- `rclone delete` + `rmdirs`: two runs, and the folders are not trashed as a unit.
- `std::fs::remove_dir_all`: not recoverable.
- Deleting local before remote: an offline failure would leave a remote-only vault that other computers bring back. Remote first matches the spec order.

### D3. Close detection: faster polls plus `obsidian.json` open flags, in the same monitor thread

Spike S1 (task 1.1) was skipped by the user's decision on 2026-12-02. One finding came from this machine's `obsidian.json`: with Obsidian closed, the last vault still has `"open": true`. So the flags are not cleared at quit, which confirms that `session_open` must be built while the process runs. Whether a single window close clears the flag remains unverified: if it does not, `VaultClosed` simply never fires.

Measured on Windows, release build: one process poll takes about 12 ms, which is 0.6% of one core at a 2 s interval (0.25% at the old 5 s). A 3 s interval would bring the worst-case detection to 6 s, past the 5 s spec, so 2 s stays.

- **Process polls**: `POLL` goes from 5 s to 2 s. `Monitor` keeps its two-absent-polls rule, so a close is confirmed after 2–4 s. Each poll is one `refresh_processes_specifics` with `ProcessRefreshKind::nothing()`.
- **Open flags**: `registry::open_vault_paths(json) -> Vec<String>` returns the paths whose entry has `"open": true`.
  - The monitor thread stats `obsidian.json` on each poll. Only when its mtime changes does it re-read the file and map paths to library vault ids with `registry::same`, using the case-insensitive comparison already used on Windows and macOS.
  - The thread keeps `open_now` and `session_open` (the union of every vault seen open since Obsidian started).
- **Monitor events**: the monitor gains a `Transition::VaultClosed(id)`. It is raised when a vault left `open_now` and is still absent on the next poll (a 2-poll debounce, which covers Obsidian reloading a vault). It is raised only while the process is `Running`.
- **Consumer**: in `startup_flow.rs`, `VaultClosed(id)` submits `Final` for that id. `Closed` submits `Final` for `session_open`, or for every vault when `session_open` is empty because the flags were never readable. Both sets are cleared on `Closed`.
- **Testability**: the registry read sits behind a trait (`RegistrySource`) next to `ProcessSource`, so the state machine is unit-tested with fakes, like the existing monitor tests.

*Alternatives:*
- OS process-exit notifications: `WaitForSingleObject` on Windows, `kqueue NOTE_EXIT` on macOS. Instant, but two platform paths for a 2-second gain.
- File-system watcher on `obsidian.json`: a new dependency and editor-style rewrite events. Polling the mtime is enough at 2 s.

### D4. Library view state in `config.json`

The data model changes as follows:
- `Config.library: LibraryView { layout: Grid|List, sort: { key: Name|Added|LastSuccess|Provider, desc: bool }, groups: Vec<Group { id, name, collapsed }> }`, with `#[serde(default)]` everywhere. The defaults are Grid, Name, ascending and no groups.
- Group membership is `Vault.group_id: Option<String>` on the vault itself, so removing a vault drops its membership with no extra bookkeeping, and an unknown id simply reads as ungrouped.

New commands:
- `set_library_view(view)`: layout, sort, and the group list with its order, names and collapsed state;
- `set_vault_group(vault_id, group_id | null)`.

Both validate the input before writing through `AppCore::persist`:
- group names are 1–40 characters, trimmed, and unique case-insensitively;
- there are at most 50 groups;
- ids are UUIDs.

Deleting a group clears `group_id` on its vaults in the same write.

Frontend:
- A pure `sortVaults(vaults, status, view)` in `state.ts` replaces `orderedVaults()`, with vitest cases for every key, both directions and missing values last.
- `views/library.ts` renders sections → grid or list, following the mockups.

Moving a vault to a group works two ways:
- from the card menu ("Move to group ›");
- by pointer-event dragging a card's handle onto a group header (`pointerdown`/`pointermove`/`pointerup` with a floating ghost). HTML5 drag and drop would conflict with Tauri's native file-drop handling on Windows.

Collapsed state and layout persist on each change, debounced at 300 ms.

*Alternatives:*
- `localStorage` in the webview: lost on reinstall, and invisible to the backend.
- A separate `library.json`: one more file to keep consistent with `config.json` on vault removal.

### D5. `added_at` and `last_success_at`

- **`added_at`**: `Vault.added_at: Option<String>` (RFC 3339) is set in `library::add_vault`.
  - At config load, missing values are backfilled from the creation time of `paths.vault_dir(id)`, falling back to its mtime, then left `None`. The result is persisted once.
- **`last_success_at`**: `State.last_success_at: Option<String>` is set by the coordinator's run-completion handler whenever `outcome.is_success()`, for Sync, Resync and ForceDeletions jobs.
  - It is backfilled from `last_outcome` (`started_at + duration_ms`) when that run was a success.
  - It is exposed in the status snapshot so the UI can sort and show it.

## Risks / Trade-offs

- **[Obsidian may not rewrite `obsidian.json` when a single vault window closes]** → Task 1 is a spike on the current Obsidian release on Windows and macOS. If the flag is not updated, `VaultClosed` never fires, and behaviour falls back to the faster whole-app close. The design is unchanged and the spec scenario is marked as dependent on Obsidian. Raise this with the user before implementing D3's per-vault part.
- **[Obsidian leaves `open: true` for every window at quit]** (it reopens them at next start) → `session_open` is built while the process runs, and the flags are ignored after `Closed`.
- **[The Windows shell deletes permanently when there is no Recycle Bin]** → Fixed drives only (D2). Network and removable paths are refused with a clear message: "delete it yourself".
- **[A large remote folder makes `purge` slow, and it holds the engine]** → A 10-minute deadline, cancellable from the dialog. Other vaults' syncs queue behind it, as behind any long run.
- **[Provider trash retention differs]** (Dropbox and OneDrive delete after a period) → The dialog says "can be restored for a limited time" and makes no promise about duration.
- **[Concurrent edit of `config.json` by an older app version]** → New fields are optional, and older versions ignore unknown fields. A downgrade drops groups and dates silently, which is acceptable.
- **[A 2 s process poll on battery]** → Keep `ProcessRefreshKind::nothing()`, and measure the monitor thread's CPU before and after (task 4.1). Fall back to 3 s if the cost is noticeable; that still meets the 5 s spec.

## Migration Plan

- No config schema bump. All new fields are optional.
- First start after the update: backfill `added_at` and `last_success_at`, then persist once.
- Rollback: the previous version reads `config.json` and ignores the new fields. A vault left paused with `Deleting` or `DeletionIncomplete` has a `state.json` the previous version cannot parse. Releasing a downgrade while a deletion is incomplete is accepted as an edge case.
- For future-proofing, this release adds `#[serde(other)] Unknown` to `PauseReason`, so later reasons degrade to a paused vault instead of an unreadable state.
