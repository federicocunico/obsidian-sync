# rclone output fixtures

Captured from rclone **v1.76.0** (the version pinned in `/rclone.version`) with `--use-json-log`.
Local scratch paths were rewritten to `/tmp/fx`. No real credential appears in any file.

| File | How it was produced | Exit |
|---|---|---|
| `resync-dry.log` | `bisync --resync --resync-mode newer --dry-run`, local→local | 0 |
| `resync.log` | `bisync --resync --resync-mode newer` | 0 |
| `clean.log` | non-overlapping edits on both sides | 0 |
| `conflict.log` | same file edited on both sides | 0 |
| `conflict-dash.log` | three conflicts whose file and folder names contain " - ", local→local | 0 |
| `conflict-remote.log` | same file edited on both sides, local vault ↔ Dropbox, captured by the app; paths rewritten to `/tmp/fx/Vault` and `remote:Obsidian/Vault` | 0 |
| `dry.log` | `bisync --dry-run`, one new file per side | 0 |
| `allchanged.log` | every file of the vault edited on Path1 (`Safety abort: all files were changed`) | 1 |
| `safety.log` | Path1 emptied (`empty current Path1 listing`) | 7 |
| `toomany.log` | 15 of 22 files deleted on Path1 (`--max-delete 50`) | 1 |
| `needsresync.log` | workdir listings deleted | 7 |
| `filt.log` | filters file added after the baseline | 7 |
| `filefail.log` | one new note without read permission (`Daily/locked.md`), local vault ↔ `rclone serve webdav`; ends with "Must run --resync to recover" | 7 |
| `cfgerr.log` | remote section missing from rclone.conf | 1 |
| `off.log` | `lsjson` on an http remote whose host does not resolve | 1 |
| `drvauth.log` | `about` on a Drive remote with a fake refresh token (real Google `invalid_grant`) | 1 |
| `notfound.log` | `lsjson` on a missing folder | 3 |

`dropbox-name.log` comes from a user's run (rclone v1.76.0, Windows, exit 7): Dropbox refuses the
name of an Office lock file (`path/disallowed_name`). Names and paths were replaced, and lines
that do not matter were dropped.

`synthetic-*.log` files could not be captured without real accounts. They reproduce the error
text rclone v1.76.0 emits for these provider responses (from the rclone source and the provider
API error bodies) and must be replaced with captured logs when the manual account checks run.

Re-record every fixture whenever `rclone.version` changes.

`resync-dry-dirs.log` was captured by the launcher itself (end-to-end smoke test, local remote): a
resync dry-run where a new directory produces `make directory` skip lines.

`bisync-listing/v1.path2.lst` is a bisync Path2 listing (`--resync`, local→local) with names
containing `"`, `\`, a tab (stored as `␉` by rclone's encoding) and non-ASCII characters. The app
reads only its quoted path column (design D10); re-record it with the other fixtures whenever
`rclone.version` changes, and check that the format line (`# bisync listing v1`) is unchanged.
