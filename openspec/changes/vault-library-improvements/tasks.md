# Tasks

## 1. Spike and design approval

- [ ] 1.1 Spike: with the current Obsidian release on Windows and on macOS, open two vaults, close one window, then quit. Record whether and when `obsidian.json` changes the `open` flags each time. Verify by writing the findings into design.md D3, including whether `VaultClosed` is feasible, and tell the user before task group 4 if it is not.
  - Nota: prova saltata per decisione dell'utente (2026-12-02). VaultClosed è implementato comunque; se Obsidian non aggiorna il flag, non scatta. Vedi design D3.
- [x] 1.2 Get the mockups at https://claude.ai/artifact/8Wp9KQdsS1M4ZkFCG4WqCB approved by the user, with any requested changes applied on the canvas. Verify by recording the approval (date, notes) in design.md before tasks 6.x and 7.x start.

## 2. Folder modification time in the browser

- [x] 2.1 In `sync/engine.rs::parse_listing`, parse `ModTime`, treat times `<= 2000-01-01T00:00:00Z` as unknown, and give each first-level folder the newest valid time among itself and its listed children (design D1). Verify with new unit tests:
  - a Dropbox-style placeholder folder takes its newest child's time;
  - an empty placeholder folder gets `None`;
  - a Drive folder whose own time is newer than its children keeps its own time;
  - the existing `listing_marks_vaults_and_sorts_folders_first` test still passes.
- [ ] 2.2 In `views/browser.ts` and `format.ts`, show "—" for a folder with no time. Verify with a vitest case for the date-cell formatter and by browsing a Dropbox root in `make dev` (no "1 Jan 2000" shown).
  - Nota: formatter e test vitest fatti; manca la verifica manuale in `make dev` con un account Dropbox reale.

## 3. Data model: dates, library view and pause reasons

- [x] 3.1 Add `Vault.added_at` (set in `library::add_vault`) and the load-time backfill from the vault state folder's creation or modification time, persisted once (design D5). Verify with unit tests: a new vault has `added_at`; an old config without it is backfilled from a temp dir's times; a config written by the new version round-trips and still parses as the old struct shape.
- [x] 3.2 Add `State.last_success_at`: set it on successful Sync, Resync and ForceDeletions runs in the coordinator, backfill it from a successful `last_outcome`, and expose it in the status snapshot and `types.ts`. Verify with coordinator tests: a success sets it, a later TransientError keeps it, and backfill works.
- [x] 3.3 Add `Config.library` (`LibraryView`: layout, sort, groups) and `Vault.group_id` with serde defaults, plus the `set_library_view` and `set_vault_group` commands with validation (design D4). Verify with unit tests:
  - names are 1–40 characters and unique case-insensitively;
  - there are at most 50 groups;
  - deleting a group ungroups its vaults in the same write;
  - an unknown `group_id` reads as ungrouped;
  - `remove_vault` drops the membership;
  - defaults are Grid, Name, ascending.
- [x] 3.4 Add `PauseReason::Deleting`, `PauseReason::DeletionIncomplete` and a `#[serde(other)] Unknown`, with UI labels in `strings.ts`. Verify with a deserialization test of an unknown reason, and that `vaultBadge` shows each new reason.

## 4. Faster and per-vault close detection

- [ ] 4.1 Set the monitor `POLL` to 2 s. Measure the monitor thread's CPU before and after on Windows (Task Manager or `Get-Process` over 5 minutes) and record the result in design.md. Verify that the existing monitor tests pass and that a manual quit of Obsidian logs "Obsidian closed" within 5 s.
  - Nota: POLL a 2 s e misura fatta (12 ms per poll, 0,6% di un core; vedi design D3), test del monitor verdi. Manca la prova manuale: chiudere Obsidian e controllare il log entro 5 s.
- [x] 4.2 Add `registry::open_vault_paths` and a `RegistrySource` trait (an mtime-gated read of `obsidian.json`). Verify with unit tests on sample `obsidian.json` documents: `open` true, false or missing; malformed JSON; Windows paths compared case-insensitively.
- [x] 4.3 Extend the monitor with `open_now` and `session_open`, a debounced `Transition::VaultClosed(id)` (absent for 2 polls, process running), and session reset on `Closed` (design D3). Verify with fake-source tests:
  - closing one of two vaults emits `VaultClosed` once;
  - a close and reopen within one poll emits nothing;
  - nothing is emitted while the process is absent;
  - the session set is cleared on `Closed`.
- [x] 4.4 In `startup_flow.rs`, submit `Final` for `VaultClosed(id)` (library vaults only), and on `Closed` submit `Final` for `session_open`, or for all vaults when it is empty. Verify with a test of the consumer function using a fake coordinator handle: only open vaults get a final; the fallback covers all vaults; a vault outside the library is ignored.
- [x] 4.5 Update the README's sync section (when final syncs run). Verify by reading the README against the obsidian-launcher spec delta.

## 5. Delete vault: backend

- [x] 5.1 Add the `trash` dependency, and a `library::trash_local(path)` with the Windows fixed-drive check (`GetDriveTypeW`) and the protected-path refusals (drive root, home, Documents, Desktop). Verify with unit tests for the path refusals, and a Windows-only test that trashes a temp folder and finds it gone from disk.
- [x] 5.2 Add the coordinator messages `Retire` and `Unretire` (drop the vault's queued and pending jobs with `Rejected(Retiring)`, set `PauseReason::Deleting`, reply when no run of it is active). Verify with coordinator tests:
  - a queued Manual sync is rejected;
  - `Retire` during an active run replies only after the run ends;
  - `Unretire` clears the pause;
  - other vaults keep syncing.
- [x] 5.3 Add `Job::DeleteRemote`: run `rclone purge` under the engine lock with a 10-minute deadline, cancellable, with `--drive-use-trash=true` for Drive, errors mapped by `errors::match_lines`, and "directory not found" counted as success. Add the remote-path guard (inside the account root, not the root). Verify with:
  - local-to-local rclone integration tests (purge succeeds; a missing folder is a success; a path outside the root is refused before rclone runs);
  - a test that `rclone_conf.rs` never writes `hard_delete` or `use_trash = false`.
  - Nota: il test Windows di `trash_local` (5.1) sposta davvero una cartellina temporanea `om-trash-test` nel Cestino di chi lancia i test.
- [x] 5.4 Add the `delete_vault(vault_id, scope, confirm_name)` command and the `AppCore` pipeline (design D2):
  - name re-check;
  - Obsidian gate (process plus open flag, failing closed when unreadable);
  - Retire → remote → local → `remove_vault`;
  - unregister from `obsidian.json` when Obsidian is closed;
  - `DeleteReport`, with `DeletionIncomplete` on partial failure.
  
  Verify with `AppCore` tests using fake engine and registry sources:
  - each scope;
  - a wrong name is refused;
  - a vault open in Obsidian is refused;
  - a remote failure leaves the local folder and the library entry untouched, with the vault paused;
  - "library only" deletes no file.
- [ ] 5.5 Expose `deleteVault` and `DeleteReport` in `api.ts` and `types.ts`. Verify that `make check` passes (tsc, eslint, cargo clippy, tests).

## 6. Delete vault: UI

- [ ] 6.1 Add `views/deletedialog.ts`, following mockup 3:
  - three scopes, with the paths and provider shown;
  - a typed-name field only for the file scopes, with an exact, case-sensitive, trimmed match;
  - a per-scope button label;
  - focus trap and Escape to close.
  
  Verify with vitest cases for the enable and label logic, and a keyboard-only walk-through in `make dev`.
  - Nota: implementato (tsc, eslint e vitest verdi); manca la verifica manuale in `make dev` descritta sopra.
- [ ] 6.2 Render the blocked, waiting and partial-failure states from the `DeleteReport` and the coordinator status, following mockup 4. Show "Try again" and "Retry deletion", and send `Unretire` on cancel while waiting. Verify in `make dev`:
  - with Obsidian holding the vault open (blocked message);
  - offline with "everywhere" (partial report, vault paused in the library).
  - Nota: implementato (tsc, eslint e vitest verdi); manca la verifica manuale in `make dev` descritta sopra.
- [ ] 6.3 Add "Delete vault…" to the card or row "⋯" menu, and replace "Remove from library" in `views/vault.ts` with the same dialog. Remove the old `confirm()`. Verify in `make dev` that both entry points open the dialog, and that "library only" removes the vault while its folder stays on disk.
  - Nota: implementato (tsc, eslint e vitest verdi); manca la verifica manuale in `make dev` descritta sopra.

## 7. Library layout, sort and groups: UI

- [x] 7.1 Replace `orderedVaults()` with a pure `sortVaults(vaults, status, view)` in `state.ts`. Verify with vitest cases for each key (name in the locale and case-insensitive; date added; last successful sync; provider), both directions, and missing values last, ordered by name.
- [ ] 7.2 In `views/library.ts` and `styles.css`, add the toolbar (Grid/List segmented control, sort select, direction button, "+ New group") and the list layout, following mockups 1 and 2. Rows must be `data-drop-vault` targets, and layout and sort must persist through `set_library_view`. Verify in `make dev`:
  - switching the layout;
  - each sort;
  - restarting the app keeps both;
  - dropping a file on a row copies it into that vault;
  - the layout works at 760 px width.
  - Nota: implementato (tsc, eslint e vitest verdi); manca la verifica manuale in `make dev` descritta sopra.
- [ ] 7.3 Add group sections: header with name, count, collapse and a "⋯" menu (Rename, Delete group), an "Ungrouped" section, and no headers when there are no groups. The collapsed state persists. Verify in `make dev`:
  - create, rename (the duplicate-name error is shown), collapse, delete (vaults move to Ungrouped);
  - a restart keeps everything.
  - Nota: implementato (tsc, eslint e vitest verdi); manca la verifica manuale in `make dev` descritta sopra.
- [ ] 7.4 Move vaults between groups through "Move to group ›" in the "⋯" menu (including "+ New group…"), and by pointer-event dragging onto a group header, with no HTML5 drag and drop. Verify in `make dev` on Windows that both work and that dropping OS files onto cards still works. Add a vitest for the drop-target hit-testing helper.
  - Nota: implementato (tsc, eslint e vitest verdi); manca la verifica manuale in `make dev` descritta sopra.

## 8. Integration checks

- [ ] 8.1 End-to-end on Windows with a real Dropbox account:
  - browse the root (folder dates shown);
  - group and sort vaults;
  - open a vault in Obsidian, close its window (final sync within 10 s), quit Obsidian (final syncs only for open vaults, within 5 s);
  - delete a test vault "everywhere" (folder in the Recycle Bin and in Dropbox's deleted files).
  
  Verify by recording the results in this task's notes.
- [ ] 8.2 The same checks as 8.1 on macOS Apple Silicon (best effort, as in CI). Verify by recording the results, or "not run: no Mac available".
- [ ] 8.3 Run `make check` and the CI run for the branch. Verify that the run's conclusion is success (`make ci-status`).

## Workflow follow-up

- Archive `obsidian-manager-multicloud` before archiving this change, because the MODIFIED deltas target requirements it introduces.
- Archive this change after review, then verify that `openspec/specs/` contains `library-organization` and `vault-deletion`.
