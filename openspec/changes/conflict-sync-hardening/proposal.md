# Proposal

## Why

A real conflict on 2026-12-14 (one note edited locally and on Dropbox) showed the conflict copies with wrong paths (fixed in v0.4.1). A follow-up review of conflict, duplicate and sync handling then found more bugs of the same family. Some make the app lose track of conflicts (they disappear from view after the next successful run) or report the wrong file. Others can produce duplicates or spurious conflicts: nested vaults on the same remote tree, a leftover rclone process running a second bisync, a hard kill on Windows. These hit ordinary users with ordinary note names ("Meeting - 2026-12-14.md"), so they should be fixed together, before more people rely on the app.

## What Changes

**Conflicts**
- Conflict lines from bisync are parsed on the first " - " separator, so notes and folders whose names contain " - " are reported with their real path and never merged into another conflict.
- **BREAKING (behavior):** conflicts become *unresolved conflicts*: the vault, the tray and the library list them for as long as their `.conflictN` copies exist in the vault, not just until the next run. They clear when the user deletes or renames the copies.
- The post-run conflict check compares the conflict copies present before and after the run instead of filtering by modification time. Copies keep their old mtime, so the time filter missed real copies; it also reported a copy the user edited during a run as a new conflict.
- Conflicts from a run that later failed (for example a network error after the renames) are still recorded and notified.
- Clicking a conflict notification opens the vault's view with the conflict list. Notification routes work even when the window already exists.

**Safety and classification**
- bisync's "all files were changed" safety abort is classified as a SafetyStop with its own explanation and a confirmed "Sync anyway" action (`--force`). Today it shows "Unrecognised error" on every run.
- Notice-level rclone lines feed the warning rules, so Google Drive duplicate-name warnings reach the user.
- Failure rules match the rclone message, not the file name in front of it, so a note named "Error 401.md" cannot turn a network error into an AuthError.
- Secret redaction no longer breaks JSON log lines whose file names look like `token=…`.

**Vault library and paths**
- A vault cannot be added on a remote folder that is inside or above another vault of the same account, or that differs from one only by letter case.
- The app's own filter matcher follows rclone's glob semantics: a comma is literal outside braces, and the trailing `/` and `/**` forms behave as in rclone. Previews, hazard scans and the conflict check therefore see the same files as rclone.
- Comparisons with Obsidian's vault registry resolve symlinks and Unicode normalization. An open vault cannot be mistaken for a closed one, which would allow deleting it while open, and is not registered twice.
- Cross-OS name hazards gain `\` (macOS/Linux names that Windows will rename), paths over 260 characters, and case or Unicode-normalization collisions on the **remote** side (read from bisync's Path2 listing). Full-width characters are reported as "may have been renamed" rather than as an error.
- New vaults also exclude `desktop.ini`, `._*` and `Icon\r` by default. Existing vaults keep their filters: changing them would force a resync.
- The home folder and a drive root are refused as a vault folder.

**Process lifecycle**
- On Windows, Cancel and Quit stop rclone gracefully within the same grace periods as on macOS. rclone is tied to the app with a job object, so it dies with the app.
- Before removing a bisync lock, the app checks whether the lock's process is still alive. A leftover rclone from a crashed session is stopped instead of running beside a new one.
- A pre-launch request merged into an already pending sync waits for that sync's result instead of showing the recovery screen.
- A vault's sync baseline is recorded from the configuration the run started with, not the configuration at the end of the run.

**Run history**
- The run index keeps at least the last 50 runs per vault or 14 days, capped at 2,000 entries in total.
- An unreadable index is never overwritten with a single run.

**Platforms**
- Supported builds stay Windows x64 and macOS Apple Silicon. Path, case and process logic is written and unit-tested to be correct on case-sensitive filesystems and on Unix process semantics (Linux included), because Linux machines and remotes such as Google Drive appear as peers. No Linux build or CI job is added.

## Capabilities

### New Capabilities
- `conflict-tracking`: unresolved conflict copies per vault: how they are detected, persisted, listed, notified and cleared.

### Modified Capabilities
These capabilities are introduced by the in-flight changes `obsidian-gdrive-launcher` and `obsidian-manager-multicloud`, which must be archived before this one.
- `sync-engine`: "Conflicts never overwrite silently" (correct paths, conflicts kept when a run fails), "Outcome classification" (all-files-changed abort, message-only rule matching, notice-level warnings), "Interrupted runs recover automatically" (live-process check before removing a lock, graceful stop on Windows), "Sync run logging" (count cap, index never truncated), "Cross-OS filename hazard report" (remote collisions, `\`, long paths), "Default exclusion filters" (new defaults for new vaults only), plus an added requirement on filter-matcher parity with rclone.
- `tray-ui`: "System notifications" (conflict notifications open the vault view; routes delivered to an existing window) and "Status reflects sync state" (warning state lasts while conflicts are unresolved).
- `vault-library`: "Vault entries" (no nested or case-only-different remote folders on one account), plus added requirements for the same cloud account connected twice and for refusing the home folder or a drive root.
- `obsidian-launcher`: pre-launch coalescing and symlink/Unicode-safe registry comparison.

## Impact

- **Rust:**
  - `sync/accumulator.rs`, `sync/classify.rs`, `sync/engine.rs`, `sync/preflight.rs`, `sync/coordinator.rs`, `sync/runs.rs`
  - `rclone/errors.rs`, `rclone/runner.rs`, `rclone/redact.rs`, `rclone/args.rs`
  - `library.rs`, `config/filters.rs`, `obsidian/registry.rs`, `startup_flow.rs`, `notify.rs`, `tray.rs`, `commands.rs`, `app_state.rs`
- **Frontend:** `src/views/vault.ts`, `src/views/library.ts`, `src/views/status.ts`, `src/format.ts`, `src/strings.ts`. There is a new unresolved-conflicts section, and notification routing changes.
- **State:** per-vault unresolved conflicts are persisted in `state.json`. `runs/index.json` gains a count cap. Old entries stay readable.
- **Dependencies:** Windows job object and console control APIs, through the `windows-sys` crate (already in the tree via Tauri) or an equivalent.
- **Tests:** new captured rclone fixtures for " - " names, the all-files-changed abort and a Drive duplicate notice; filter-matcher parity tests against `rclone lsf`; Windows-only tests run in `ci.yml`.
