# Design

## Context

See proposal.md (Why) and the specs for the required behavior. The relevant current state:

- **rclone lifecycle.** `rclone/runner.rs` spawns the sidecar with `kill_on_drop(true)`.
  - Unix: `process_group(0)`.
  - Windows: `CREATE_NO_WINDOW`.
  - `terminate()` sends SIGINT to the group on Unix and waits for the grace period. On Windows it calls `start_kill()` (TerminateProcess) at once.
  - Every run passes `--resilient --recover --max-lock 2m`. Before each run, `engine.rs` deletes any `.lck` in the vault's workdir, on the assumption that the coordinator's single flight and the single-instance plugin rule out a live owner.
- **Output parsing.** The rclone JSON log is read line by line (`rclone/events.rs`) and redacted before parsing (`rclone/redact.rs`). `sync/accumulator.rs` folds it into conflicts, per-direction counts and error/warning lines, and `sync/classify.rs` maps that to an outcome.
  - Failure rules (`rclone/errors.rs`) are checked only on a non-zero exit, against error, warning and raw lines, which are stored as `"{object}: {msg}"`.
  - Warning rules use the same lines. Notice-level lines are dropped.
- **Conflicts.**
  - Taken from the `New or changed in both paths` and `Renaming PathN copy` notice lines. Each copy attaches to `conflicts.last_mut()`.
  - Fallback: `preflight::new_conflict_files` keeps `*.conflictN*` files with `mtime >= run start`.
  - Conflicts live only in the run's `RunSummary`, so in `last_outcome` and in `runs/index.json`. UI, tray and notifications all read `last`.
- **Coordinator.**
  - Runs one job at a time.
  - Merges repeated requests for the same job and answers the later callers `Rejected(Coalesced)`.
  - Records `baseline_fingerprint` from `hooks.fingerprint(id)` read when the job **ends**.
- **Notification routes.** Stored in `pending_route`, which `route_ready` reads once when the webview loads.

## Goals / Non-Goals

**Goals:**
- Every finding of the review is fixed or covered by a spec scenario and a test.
- Behavior stays delegated to rclone bisync. The app only parses, records and presents.
- Each fix is a vertical slice that can be merged and released on its own.

**Non-Goals:**
- A Linux build, installer or CI job. Linux correctness is covered by unit tests on Unix code paths and case-sensitive path logic.
- Automatic conflict merging, or any change to bisync's conflict flags.
- Non-resync dry-run previews. The app runs none today; parsing `Skipped rename` lines is left until such a preview exists.
- Changing the filters of existing vaults: bisync would require a resync.

## Decisions

### D1. Conflict lines are split on the first " - "
`bisync_item` uses `split_once(" - ")`. bisync prints `- %-9s%-35s - <path>`, and neither the side label nor the action contains " - ", so the path is everything after the first separator.

`copy_path` (v0.4.1) already takes only the last path segment of the copy, so a root containing " - " is harmless.

- *Alternative:* strip the known Path1/Path2 roots from the `Synching Path1 … with Path2 …` line. More state, and it still has to handle Windows forms. Rejected.

### D2. Unresolved conflicts are stored per vault, derived from files
`VaultState` (state.json) gains `unresolved_conflicts: Vec<Conflict>`.

- **When a run ends, whatever its outcome:**
  1. merge the run's conflicts into the list, keyed by the original's path after NFC normalization;
  2. then prune: keep only copies that exist under the local vault folder, and drop conflicts with no copies left.
- **When the vault view is opened:** a `refresh_conflicts(vault_id)` command runs the same prune, without a sync.
- **Who reads the list:** tray, library badge and vault view read `unresolved_conflicts`, not `last.conflicts`. The run history still records each run's own conflicts.

Alternatives:
- Re-scan the whole vault for `*.conflictN*` names on every view. A user's own file named like a copy would then show as a conflict with no original, and the original path could not be recovered. Rejected.
- Keep showing `last` only. That is the bug. Rejected.

### D3. The conflict fallback uses a before/after snapshot, not mtimes
Before the run, the engine takes a snapshot of the conflict-named files in the vault, using the same walk and exclusions as today. After the run it takes a second one.

`new = after − before`. Each new copy whose original is not already listed is attributed to an original by stripping the `.conflictN` part (`a/Note.conflict1.md` → `a/Note.md`). This replaces `mtime >= since`, which fixes both the missed copies and the false positive on an edited old copy.

- *Cost:* one extra walk per run, which is already done for the hazard scan. The pre-run snapshot can reuse the hazard walk.

### D4. Conflicts of a failed run are recorded and notified
`classify` still returns the failure outcome, and the `RunSummary` keeps `conflicts`, which it does today. D2 merges them whatever the outcome.

`notify::for_run` returns a `Vec<Notification>`. When the outcome is a failure and `conflicts` is not empty, it adds a "Sync conflicts" notification, also for TransientError, which is otherwise silent until the third failure.

### D5. Notification routes reach an existing window
Desktop notification clicks are not delivered to the app as events (tauri-plugin-notification): a click activates the app instead, as a second launch on Windows or a reopen on macOS. So:
- A notification records its route (`routes::Routes::notified`). It does not show the window.
- A reopen (macOS `RunEvent::Reopen`, a second launch while resident) shows the latest notification's route once, else the library.
- Any explicit `show_route` (tray actions, flows) shows its own route and drops the notification's, so an old notification cannot win over a later tray action.
- `show_route` and reopens emit `ui://navigate`, which an already loaded window follows; a window created later reads the route once through `route_ready`.
- Conflict notifications use `#/vault?vault=<vault_id>`.

Whether a click really reopens the app is checked by hand on both platforms (task 10.2).

### D6. All-files-changed abort → SafetyStop
- **Classification:**
  - new failure rule `all_files_changed` in `errors.rs`, matching `Safety abort: all files were changed` / `Failed to bisync: all files were changed`, mapped to SafetyStop;
  - its cause and fix texts are written for this case;
  - `blocked` (deletion counts) stays empty for it.
- **Recovery screen:**
  - switches on `rule_id`;
  - for this rule it shows "Sync anyway", which runs the existing `Job::ForceDeletions`, i.e. `--force`, after a confirmation that explains it.
- **Fixture:** a captured fixture `allchanged.log` (exit 1), taken from the reviewer's local↔local experiment.

### D7. Rules match messages; notices feed warning rules
The accumulator stores, for each kept line, both the display line (`"{object}: {msg}"`) and the bare `msg`.

- Failure rules match bare messages only. The stats `last_error` and raw lines are unchanged.
- A bounded `notices` list (same bound as `warnings`) keeps notice-level messages. Bisync item lines (conflict, rename, queue) are excluded, because they carry paths.
- `match_warnings` gets warnings and notices. `match_lines`, the failure rules, does not get notices: a notice must never turn a success into a failure.

### D8. JSON-safe redaction
`KV_SECRET` currently ends at `\S+`. Its value part becomes `[^\s"\\,}]+`, so it stops at the end of a JSON string.

A test feeds a JSON line whose `object` is `token=abc.md`. It checks that the line still parses and that a real `--dropbox-token=…` argument line is still redacted.

- *Alternative:* parse first, then redact the fields. The stored log is the raw line, so it would have to be serialized again. Rejected as more change for the same result.

### D9. Filter matcher follows rclone's glob rules
`glob_to_regex` is rewritten after rclone's `filter/glob.go`:
- `,` is an alternative only inside `{}`;
- a trailing `/` makes a directory-only rule;
- `**` crosses `/`;
- `*` and `?` do not cross `/`;
- a leading `/` anchors the pattern at the root, and without it the pattern matches the end of the path.

The matcher takes `is_dir`. A directory rule prunes the walk. A file rule never prunes a directory, so `Archive` no longer hides `Archive/`.

`config/filters.rs::validate_pattern` keeps rejecting what rclone rejects.

A parity test (`--features integration`, bundled rclone) builds a small tree, runs `rclone lsf -R --filters-file`, and compares its output with the matcher for a table of patterns:
- commas, braces, `[]`;
- trailing `/`, `/**`, leading `/`;
- non-ASCII names.

### D10. Remote collisions come from bisync's Path2 listing
After a successful run, the engine reads `<workdir>/*.path2.lst`. These are rclone's own listing of the remote, so no extra API call is needed. It groups paths by (parent, NFC(lowercase(name))), and reports groups of more than one name as `CaseCollision` or `NormalizationCollision` hazards with `side: remote`.

The listing format is internal to rclone. The parser therefore:
- reads only the quoted path column;
- is tolerant, skipping lines it cannot read;
- is pinned by a fixture captured from rclone v1.76;
- is re-recorded with the other fixtures whenever `rclone.version` changes (fixtures README).

Alternative: run `rclone lsf -R` on the remote after each sync. That is a second full listing per run on slow providers. Rejected.

### D11. Other hazard rules
- `FORBIDDEN` gains `\`. It is checked only on non-Windows, where `\` is a name character.
- `decode_fullwidth` gains `＼`.
- New `LongPath` hazard: the vault-relative path is longer than 200 UTF-16 units. Windows MAX_PATH is 260, minus about 60 for a typical `C:\Users\<name>\Documents\Obsidian\<vault>\` prefix.
- `EncodedName` becomes a "may have been renamed" hint, with severity info, not warning.

### D12. Defaults for new vaults only
- The default exclusions gain `desktop.ini`, `._*`, `Icon\r`, versioned as defaults v2.
- Each vault stores the defaults version it was created with. Missing means v1.
- The filters file is generated from that version, so the md5 of existing vaults' filters, and so their bisync baselines, do not change.

### D13. Library checks for remote folders
`add_vault` compares the new `remote_path` with each vault of the same account, and also of any account on the same cloud storage (see below). Both sides are normalized: trimmed of `/`, NFC, lowercased. The vault is refused when the paths are equal, or when one is a `/`-prefix of the other.

- **Lowercasing on every provider, Drive included.** Drive is case-sensitive, so two folders differing only by case would be refused there too. This is an accepted false refusal: such vault pairs are rare and would collide on Windows and macOS anyway.
- **Same cloud account:** decided from what login already stores, no extra call: the same account, the same OneDrive `drive_id`, or the same Dropbox `identity` (the account email, compared ignoring case). Google Drive and MEGA report no identity at login, so for them the cross-account check is skipped.

`check_local_folder` refuses:
- the home folder (`dirs::home_dir`);
- any path whose parent is `None` (a drive root);
- `/Volumes/<name>` on macOS.

### D14. Process lifecycle: pid file, job object, graceful stop on Windows
- **Pid file.** `runner.rs` writes each spawned rclone's pid and start time to `<data_dir>/rclone.pids`, and removes it on exit. On startup, before the first job, each live pid still in the file is stopped, with the usual grace period. The process's executable must also match the bundled rclone path, so a reused pid is never killed. The file then lets locks be removed safely, as today.
- **Why a pid file.** It does not depend on the format of rclone's lock file. The alternative, reading the pid from the `.lck`, is undocumented and changed between rclone versions.
- **Job object (Windows).** Each child is assigned to a job with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`, so rclone dies with the app even on a crash. On macOS a crash still leaves rclone running: the pid file covers it. Linux could also use `PR_SET_PDEATHSIG`, a cheap addition behind `cfg(target_os = "linux")`.
- **Graceful stop (Windows).**
  1. Spawn with `CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW`; a console exists, without a window.
  2. To stop: the app itself calls `FreeConsole`, `AttachConsole(pid)`, `SetConsoleCtrlHandler(None, TRUE)` and `GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, pid)`, then `FreeConsole` again, under a mutex (a process can be attached to one console at a time). The event targets rclone's own process group only, so the app never receives it. This replaced the planned helper mode (`--send-ctrl-break <pid>`): the same code then also runs in the integration tests, which have no app binary to start.
  3. rclone (Go) maps CTRL_BREAK to `os.Interrupt` and stops cleanly.
  4. `terminate` then waits for `grace` before falling back to TerminateProcess.

  The approach is checked by the graceful-cancel integration test, which now also runs on the Windows CI runner and asserts that bisync leaves no lock. If the interrupt cannot be sent, or rclone ignores it for `grace`, `terminate` falls back to TerminateProcess (today's behavior).

### D15. Merged requests share one result
The coordinator's pending-job entry holds `Vec<oneshot::Sender<JobResult>>`. A merged request adds its sender, and all senders get the job's result. `Rejection::Coalesced` is removed. `prelaunch_and_open` then naturally waits; a second launch of a vault whose pre-launch sync is already in progress returns at once (an in-flight set in `AppCore`), so Obsidian is opened once.

### D16. Baseline fingerprint taken at start
The coordinator stores `fp_at_start` with the running job, from `hooks.fingerprint(id)` at dispatch. On success it records that value. If the vault's current fingerprint differs from `fp_at_start` when the job ends, the vault is paused with `BaselineChanged` (settings changed, guided resync), the same pause a settings change outside a run gives, as the existing "Filter change requires resync" requirement says.

### D17. Run index cap and safe reads
- `retain()` keeps the newest 50 per vault plus everything newer than 14 days, then drops the oldest entries beyond 2,000 that are not among a vault's newest 50. Logs of dropped runs are deleted as today.
- `list()` returns a `Result`:
  - missing file: empty list;
  - unreadable file (I/O error): `append` fails without writing; the run log keeps the summary in memory (still listed) and writes it with the next append that succeeds;
  - unparseable file: renamed to `index.json.corrupt-<timestamp>` (the existing `load_json` rule for every JSON file), and a new index is started.
- Runs record their vault (`RunSummary.vault`, absent for account validation and older runs, which count as one group).

### D18. Registry comparison
`registry::same()`:
1. canonicalizes each side when the path exists (`dunce::canonicalize` on Windows to avoid `\\?\`, `fs::canonicalize` elsewhere), otherwise uses `normalize_lexical` as today;
2. applies NFC;
3. lowercases only when the filesystem is case-insensitive, as decided today per platform.

`is_open_in`, `check` and `without_vault` all go through `same()`.

## Risks / Trade-offs

- **[Risk] The Windows ctrl-break helper fails in some environments** (console handle inheritance, antivirus). → A spike task proves it on the CI Windows runner and on a real machine. If it fails, keep TerminateProcess, rely on `--recover`, and record the gap in the spec as a known limitation.
- **[Risk] rclone's listing file format (D10) changes in a future rclone.** → A tolerant parser and a pinned fixture, and the fixtures README makes re-recording part of every rclone bump.
- **[Risk] The pid file says a process is ours when it is not.** → The pid, its start time and its executable path must all match before stopping it.
- **[Trade-off] Lowercase comparison refuses case-only-different folders on Drive.** → Accepted. Documented in the refusal message.
- **[Risk] Unresolved conflicts grow when users never clean up.** → The list is bounded by the copies on disk. The UI groups them and links each copy so it can be opened in Obsidian.
- **[Risk] The changed glob semantics change existing previews.** → This is intended: previews now match what rclone does. The filters file passed to rclone is unchanged, so sync behavior does not change.

## Migration Plan

- `state.json`: `unresolved_conflicts` defaults to empty. On first start after the update, each vault's list is seeded from its last run's conflicts, after the prune of D2, so a conflict reported just before the update is not lost.
- `vaults[*].defaults_version`: missing means v1, so filters are unchanged.
- `runs/index.json`: read as before; the cap applies at the next append.
- Old run entries with copy paths from before v0.4.1 are shown as stored. The D2 prune drops them from the unresolved list when they do not exist on disk.
- Rollback: older versions ignore the new state fields (serde defaults), so downgrading is safe.
