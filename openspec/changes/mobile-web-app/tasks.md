# Tasks

## 1. Project rules and scaffolding

- [x] 1.1 `openspec/config.yaml` and `AGENTS.md`: replace "Desktop-only … NO mobile" and "strictly desktop" with the two apps and their platforms, and limit the rclone rule to the desktop app; verify that `openspec validate mobile-web-app --strict` passes and no rule still forbids the phone app
- [x] 1.2 Move the color tokens to `src/tokens.css`, used by both apps (D1); verify that `npm test` (contrast tests) and `npm run build` pass, and that the desktop demo looks the same
- [x] 1.3 `mobile/` with its Vite config, npm packages, `npm run dev:mobile` and `build:mobile`, covered by typecheck, ESLint and Vitest; verify that an empty page builds into `dist-mobile/` and that `make check-frontend` includes it
- [x] 1.4 `make check` and `test.yml` build the phone app too (the two stay equal); verify by comparing them and running `make check-frontend`

## 2. Dropbox

- [x] 2.1 Dropbox client (D3, D5): authorized calls, token refresh, errors as types, `Retry-After`, scope guard, content hash; verify with unit tests for a 401 with refresh, `invalid_grant`, 429, conflict, no space, a path outside the vault folder, and content hashes computed independently (also checked once against Dropbox's published example)
- [x] 2.2 `FakeDropbox` with revisions, cursors, `reset`, conditional writes, ranges and injected faults (D10); verify with unit tests of its own
- [x] 2.3 Login with redirect and with a code; verify with unit tests for the request's parameters, a wrong `state`, access denied, a refused code, a different account, and the app key equal to the Rust constant

## 3. Storage and sync

- [x] 3.1 IndexedDB database (D4); verify with unit tests for the case-insensitive keys, removing a vault, and a newer database version
- [x] 3.2 Pull and fetch: excluded files, first list, changes, `reset`, notes first, attachments in resumable pieces, files that fail; verify with unit tests, one for each scenario of "Whole vault available offline", "Downloads continue", "Files left out" and "Changes from other devices arrive"
- [x] 3.3 Push: the table in D5; verify with one unit test for each row, plus a lost answer, typing during an upload, and a taken conflict number
- [x] 3.4 Run lifecycle: one run at a time, triggers, waits and retries, resolving conflicts; verify with unit tests with a fake clock
- [x] 3.5 Randomized test with two devices (D10); verify that 500 random histories lose no text

## 4. Notes

- [x] 4.1 Link lookup, file name rules, search; verify with unit tests for the scenarios in `mobile-notes`
- [x] 4.2 Markdown rendering and sanitizing (D6); verify with unit tests for each kind of content in the spec, embeds that repeat, and a set of script injection attempts
- [x] 4.3 Text handling for edits (D7): line endings, byte order mark, invalid UTF-8, ticking a task; verify with unit tests, including a note with mixed line endings

## 5. Screens

- [x] 5.1 App frame, navigation, welcome screen with install guide, login, vault folder, vault list, adding and removing a vault, settings and log out; verify in demo mode at iPhone size, light and dark
- [x] 5.2 Folder list, recent notes, search and reading view, with images, audio, video, PDFs and other files; verify in demo mode with a note that uses every kind of content
- [x] 5.3 Editor with toolbar, creating and deleting notes; verify in demo mode that an edit is saved, survives a reload and is uploaded
- [x] 5.4 Sync state, waiting edits, failed files, conflict screen; verify in demo mode with a conflict and with the network off

## 6. Installed app

- [x] 6.1 Manifest, icons and service worker (D8); verify with unit tests for the partial responses, and in Chrome that the built app starts offline and plays a video from the vault
- [x] 6.2 Response headers in `vercel.json` (D9); verify that the built app runs with them without any violation in the console, and that a test finds no demo data in `dist-mobile/`

## 7. Publish

- [x] 7.1 README (phone section, developer section, lost phone, risk of simultaneous edits) and PRIVACY.md; verify that names and steps match the app
- [x] 7.2 `make deploy-mobile` and a new Vercel project; verify that the public address answers without a Vercel login, with the headers of D9
- [x] 7.3 Verify on the public address that Dropbox accepts the login request, and that the app starts offline after the first visit
- [x] 7.4 `make check` passes and `openspec validate mobile-web-app --strict` reports no error

## 8. Checks that need the user

- [ ] 8.1 Add the app's address to the Dropbox app's redirect URIs; verify that "Connect Dropbox" returns to the app
- [ ] 8.2 On an iPhone: install, log in, download a real vault, read it in airplane mode, edit offline, come back online, and play a video; verify that the edit reaches a computer
- [ ] 8.3 Edit the same note on the iPhone (offline) and on a computer; verify that both texts exist and that the desktop app lists the conflict
