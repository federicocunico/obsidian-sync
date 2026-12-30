# Design

## Context

See `proposal.md` for the motivation and `specs/` for the behavior. Facts that shape the approach:

- The desktop app syncs with `rclone bisync`. rclone needs processes, sockets and a file system, so
  it cannot run in a phone browser. A web page can call Dropbox's HTTP API directly: checked on
  2026-12-30, `oauth2/token`, `files/list_folder` and `files/download` accept cross-origin calls,
  including the `Range` header.
- The project's Dropbox app is a public PKCE client (`src-tauri/src/accounts/public_apps.rs`): no
  secret, and refreshing a login needs only the app key. If the authorize request has no redirect
  URI, Dropbox shows the code for the user to paste.
- Dropbox can upload "only if the file is still revision X" (`mode: update` with `strict_conflict`)
  and delete with the same condition (`parent_rev`). `list_folder` returns a cursor that later gives
  only what changed.
- On iOS a web app added to the Home Screen has its own storage, which is not deleted after 7 days
  without use as Safari's is, may use up to 60% of the disk, and can ask for persistence. It cannot
  sync or download while it is closed.
- The desktop finds conflict copies by name (`Note.conflict1.md`), also when they arrive from another
  device: after every run, `sync/conflicts.rs::from_new_copies` lists the copies that were not there.
- The desktop UI is TypeScript without a framework: `h()` in `src/dom.ts`, color tokens in
  `src/styles.css`, and a demo mode with fictional data.

## Goals / Non-Goals

**Goals:**

- No version of a note is lost, whatever the order of edits, disconnections and crashes.
- The sync logic can be tested in Node without a browser or a Dropbox account.
- The desktop app is not affected: no change to Rust, rclone arguments, filters or baselines.

**Non-Goals:**

- A second provider. Only the Dropbox client module knows about Dropbox, but no provider interface is
  built before there is a second one.
- Reusing the desktop's configuration. The phone does not know the desktop's extra exclusions.
- Keeping the exact look of a desktop Obsidian theme or CSS snippet.

## Decisions

### D1. Same repository and npm package, separate app

`mobile/` holds the app, with `mobile/vite.config.ts` building into `dist-mobile/`. It uses the same
`package.json`, TypeScript, ESLint and Vitest as the desktop UI, and imports `src/dom.ts`. The color
tokens move from `src/styles.css` to `src/tokens.css`, imported by both apps, and `contrast.test.ts`
reads them there.

*Alternatives:* a separate npm package (two lockfiles and two sets of tool versions for one person to
maintain); React or Svelte (a second way to build UI in the same repository).

### D2. Static files on Vercel, deployed from the command line

`vercel.json` sets the build command, the output folder and the response headers (D9). There are no
functions. `make deploy-mobile` runs the frontend checks, builds, and uploads only the built files
(`vercel build --prod`, then `vercel deploy --prebuilt --prod`).

A push does not deploy: the repository's CI does not decide what Vercel publishes, so an automatic
deploy could publish a commit whose tests failed. `.vercel/` (the link to the user's project) is
git-ignored.

*Alternative:* Vercel's GitHub integration. It can be turned on later without changing the code.

### D3. Dropbox login in the browser

- Authorization code with PKCE (S256), `token_access_type=offline`, a random `state`, and
  `scope=account_info.read files.metadata.read files.content.read files.content.write`. This is a
  subset of the app's permissions: the phone does not ask for `files.metadata.write`.
- The redirect URI is the app's own address, `<origin>/`. The verifier and `state` are in
  `localStorage` before leaving the page. On return the app checks `state`, exchanges the code, and
  removes the query from the address.
- **Login with a code**: the same request without a redirect URI. It is offered next to the normal
  login because iOS has a history of not returning to an installed web app from a login page, and it
  also works before the address is registered with Dropbox.
- The app key is a constant in `mobile/src/config.ts`; a test checks that it equals the Rust one.
  `VITE_DROPBOX_APP_KEY` overrides it at build time.
- The account id is stored with the vaults. A new login with another account is refused while vaults
  of the first are on the phone.
- Access tokens are refreshed 5 minutes before they expire, and once after a 401. `invalid_grant`
  means "log in again".

*Alternative:* a separate Dropbox app for the phone. Revoking a lost phone in Dropbox's settings
would then not disconnect the computers. Rejected for now: a second registration and a second user
limit to manage. The build variable leaves it open.

### D4. Storage: one IndexedDB database

| Store | Key | Content |
|---|---|---|
| `kv` | name | login, account, vault folder, app settings |
| `vaults` | vault id | name, Dropbox path, cursor, last sync, last error |
| `files` | vault id, lower-case path | shown path, Dropbox id, `rev`, `content_hash`, size, times, download state, error |
| `texts` | vault id, lower-case path | the note's bytes as last seen in Dropbox |
| `edits` | vault id, lower-case path | pending operation (D5) |
| `chunks` | vault id, content hash, index | 8 MiB pieces of attachments |

Dropbox paths ignore upper and lower case, so the lower-case path is the key and the shown path is
data. Names are compared in Unicode NFC. Pieces of 8 MiB make a download resumable, keep memory use
low, and let the service worker answer the partial requests that iOS needs to play video.

`navigator.storage.persist()` is requested after the login.

*Alternatives:* the Cache API (no shared transaction with the metadata, and no partial responses);
the origin private file system (writing from a page needs recent Safari versions).

### D5. Sync: optimistic writes, one file at a time

This is the exception to "delegate all sync to rclone". It stays small because it never compares two
folder trees: Dropbox says what changed, the app says what the user edited, and Dropbox checks every
write.

**A run**, for one vault:

1. *Pull*: `list_folder` (recursive) the first time, then `list_folder/continue` from the cursor. The
   entries of a page and its cursor are saved in one transaction. A `reset` answer means a new full
   list: files not in it are removed, and files with the same `rev` are not downloaded again.
2. *Push*: each pending operation in the order it was made.
3. *Fetch*: missing notes, 4 at a time, then missing attachments, smallest first, 2 at a time.

Push comes after pull so that a conflict is usually known before the upload, but correctness does
not depend on it: the server's check decides.

**Pending operations** hold everything needed to finish after a crash:

- `write`: new bytes, `baseRev` (absent for a new note), time of the edit;
- `delete`: `baseRev`.

| On the phone | In Dropbox | Result |
|---|---|---|
| no edit | changed or deleted | take Dropbox's version |
| edited | still `baseRev` | upload replaces the note |
| edited | changed, same content hash | adopt Dropbox's `rev`, nothing uploaded |
| edited | changed | upload as `Name.conflictN.ext`, take Dropbox's version of the note |
| edited | deleted | upload as a new file at the same path |
| created | another file has that path | as "changed" |
| deleted | still `baseRev` | delete |
| deleted | changed | drop the deletion, download the note, tell the user |

- Every upload is `autorename: false`, `strict_conflict: true`, `mute: true`, with `client_modified`
  set to the time of the edit: the desktop compares size and modification time.
- Any conflict answer leads to `get_metadata` and the table above. The content hash comparison is
  what makes a retry safe after a lost answer.
- A conflict copy is uploaded with `mode: add`, trying the next number if the name is taken. Only
  after that upload succeeds is the pending operation removed, in the transaction that records both
  files.
- If the user typed during the upload, the operation is newer than what was sent: it stays, with
  `baseRev` set to the new `rev` (or moves to the conflict copy).
- The note keeps Dropbox's version and the phone's becomes the copy, rather than renaming both as
  bisync does. Other devices then see one new file instead of a note that disappears.

**Run lifecycle** (the counterpart of the desktop's sidecar, lock and `--resync` rules):

- *One at a time*: a run holds `navigator.locks` lock `sync`; a second request while one runs asks
  for one more run afterwards.
- *Triggers*: app start, `visibilitychange` to visible, `online`, every 60 s while visible, 3 s after
  an edit, "Sync now".
- *Errors*: a 429 or a "too many write operations" answer waits for `Retry-After`; network errors and
  5xx retry with growing delays up to 60 s; 401 is D3; "no space" stops the push but not the rest;
  any other error is recorded on its file and the run goes on.
- *Interruption*: iOS may stop the app at any point. Every step is one transaction, so the next run
  continues from what is stored; there is nothing to repair.
- *Scope guard*: the Dropbox client refuses any read or write whose path is not inside the vault
  folder. Listing folders for the folder picker is the only exception.

### D6. Reading view

`markdown-it` with `breaks: true` and small rules of our own for wikilinks, embeds, callouts,
highlights, tags, comments, block ids and tasks; `markdown-it-footnote`; YAML properties with `yaml`.
Math (`katex`, MathML output, so no fonts) and code colors (`highlight.js`, common languages) load
only when a note needs them. The result goes through DOMPurify and is then connected to the app: links,
embeds and checkboxes are `data-` attributes handled by one listener, never inline handlers.

- *Link lookup*: exact path, then relative to the note, then by name in the whole vault, preferring
  the shortest path, without regard to case.
- *Note embeds*: at most 3 levels, and never a note already being shown.
- *Tasks*: the parser keeps the source line of each task, and ticking replaces one character there.

### D7. Editor

CodeMirror 6 on the note's Markdown source, with syntax styling and a toolbar kept above the keyboard
with `visualViewport`. Edits are saved to `edits` 400 ms after the last keystroke, and at once when
the app is hidden or the note is closed.

CodeMirror normalizes line endings, so the app remembers the file's line ending and byte order mark
and writes them back. When a note mixes line endings, unchanged lines keep their own: the new text is
matched with the original lines at its start and end.

*Alternative:* a Notion-like block editor. Converting blocks back to Markdown rewrites parts of the
file the user did not touch, and every such change would reach the other devices.

### D8. Service worker

Written by hand, about 150 lines. A small Vite plugin gives it the list of built files and a version.

- *App files*: all stored at install, served from the cache; navigation always gets `index.html`.
  Only the 168 character maps for Asian PDFs are stored later, when a PDF asks for them.
- *Vault files*: `/_vault/<vault id>/<content hash>/<name>` is answered from `chunks`, with
  `206 Partial Content` when a range is asked. It answers only images, audio, video and `fetch`,
  never a navigation, so an HTML or SVG attachment is never opened as a page of the app.
- *Updates*: a new worker waits; "Update" saves the open edit, activates it and reloads.

*Alternative:* `vite-plugin-pwa` with Workbox. It covers the first point only, and brings many
packages for it.

### D9. Protecting the login and the notes

The login can read and write the user's Dropbox, and lives in the browser's storage, so no foreign
code may run on this address:

- `Content-Security-Policy`: `default-src 'none'`; scripts, workers and the manifest from `'self'`
  only; `connect-src 'self' https://api.dropboxapi.com https://content.dropboxapi.com`; images from
  `'self' blob: data: https:`; media from `'self' blob: https:`; `style-src 'self' 'unsafe-inline'`
  (CodeMirror adds style elements); fonts from `'self' data:` (fonts inside a PDF); `base-uri`, `form-action` and `frame-ancestors` `'none'`.
- DOMPurify removes scripts, handlers, styles, forms and frames from notes.
- `Referrer-Policy: no-referrer`, `X-Content-Type-Options: nosniff`, and a `Permissions-Policy` that
  turns off the camera, microphone and location.
- PDFs are drawn by `pdfjs-dist`, loaded only when needed, a page at a time. Its decoders for scanned
  pages are the plain JavaScript ones, so the policy does not have to allow WebAssembly.
- Logs and error messages never contain tokens or note text.

### D10. Tests and demo

- `FakeDropbox`, an in-memory Dropbox with revisions, cursors, conflicts, ranges and injected faults,
  serves the sync tests (with `fake-indexeddb`) and the demo mode (`?demo`, dev server only).
- A randomized test runs edits, deletions, disconnections and crashes on two simulated devices, and
  checks that every text a user wrote still exists somewhere afterwards.
- As for the desktop, a test checks that the production build has no demo data.

## Risks / Trade-offs

- [iOS does not return from Dropbox's page to the installed app] → "Log in with a code" needs no
  return. To be tried on a real iPhone.
- [The desktop overwrites an edit uploaded by the phone in the seconds between bisync's listing and
  its copy] → This risk exists today between two computers. Dropbox keeps the overwritten version in
  its version history. Documented in the README.
- [The phone's data is deleted before an edit was uploaded, for example by removing the app] → Edits
  are uploaded within seconds when online, waiting edits are always visible, and persistence is
  requested.
- [A lost phone still has access] → Disconnecting "Obsidian Manager" in Dropbox's settings ends it,
  and the computers must log in again. Documented in the README.
- [Whoever controls the Vercel project can change the app's code] → Two-step verification on that
  account, as for the Dropbox developer account.
- [Very large vaults: long first download, only while the app is on screen] → Notes first, resumable
  pieces, and the screen kept on while downloading, where the browser allows it.
- [Vercel's free plan is for personal, non-commercial use] → This project is both. The app is static,
  so it can move to any static host.

## Migration Plan

1. Merge and deploy with `make deploy-mobile`. Nothing changes for desktop users.
2. The user adds the address to the Dropbox app's redirect URIs. Until then, only "Log in with a
   code" works.
3. Rollback: `vercel rollback` returns to the previous deployment. The database has a version number,
   and an older app refuses a newer database instead of changing it.

No version tag: a tag publishes desktop installers, and the desktop app does not change.
