# Proposal

## Why

Vaults synced by Obsidian Manager can only be used on a computer. The user wants to read and edit
the same notes on a phone, iPhone first, without installing Obsidian and without an App Store app.

A web app hosted on Vercel and added to the Home Screen can do this. It opens full screen like an
installed app, keeps the vaults on the phone, and talks to the user's Dropbox directly, with no
server of ours in between.

This change **supersedes** the project rule "Desktop-only: NO mobile" (`openspec/config.yaml`,
context and proposal rule). The desktop app stays Windows x64 and macOS Apple Silicon only.

## What Changes

- **A phone web app (PWA)**, a second app in this repository, deployed as static files on Vercel.
  It installs from the browser on iPhone and Android, starts offline, and asks before switching to
  a new version.
- **Dropbox login on the phone**, with the existing public Dropbox app and no secret. The login
  stays on the phone.
- **Whole vaults on the phone.** The user picks which vaults to keep. Notes download first, then
  every attachment, so everything opens without a connection.
- **Notes in the style of Obsidian and Notion**: folders, recent notes, full-text search, and a
  formatted view with links between notes, embedded images, callouts, tasks, tables, code and math.
- **Editing**: change, create and delete notes, and tick tasks. Edits are saved on the phone at
  once and uploaded when there is a connection.
- **No silent overwrite.** If a note also changed elsewhere, the phone's version is kept as
  `Note.conflict1.md`, the name the desktop app already uses and lists. The phone has a screen to
  compare the two versions and choose.
- **A sync written for the phone.** `rclone` cannot run in a phone browser, so the rule "delegate
  all sync to `rclone bisync`" stays for the desktop app only. The phone uses Dropbox's own change
  feed and its "write only if nobody changed the file" check. It never compares or merges folders.
- **Documentation**: README, PRIVACY.md, `AGENTS.md` and `openspec/config.yaml` describe the phone
  app.

**Out of scope for this version:** OneDrive, Google Drive and MEGA on the phone; renaming or moving
notes (links in other notes would have to be rewritten); adding photos or files from the phone;
merging two versions automatically; Obsidian plugins, Canvas, Bases, Mermaid and Dataview (shown as
plain text or as files); backlinks and graph; notifications and syncing while the app is closed,
which iOS does not allow a web app to do.

## Capabilities

### New Capabilities

- `mobile-app`: how the phone web app is installed, starts offline, updates, is hosted, and
  protects the user's data.
- `mobile-account`: logging in to Dropbox on the phone, what the login may touch, and logging out.
- `mobile-sync`: keeping whole vaults on the phone, uploading edits, and handling conflicts.
- `mobile-notes`: browsing, searching, reading and editing notes on the phone.

### Modified Capabilities

- `project-docs`: "README states only supported platforms" now also names the phone web app.

## Impact

- **New code**: `mobile/` (TypeScript, no framework, as the desktop UI) with its own Vite config,
  and `vercel.json`. The desktop's Rust code, rclone arguments, filters and baselines do not change.
- **Desktop UI**: the color tokens move from `src/styles.css` to a shared file; no visual change.
- **New npm packages**: a Markdown parser, an HTML sanitizer, an editor, a PDF viewer, math and code
  highlighting. The desktop build does not include them.
- **CI**: `make check` and `test.yml` also build and test the phone app.
- **Hosting**: a new Vercel project, deployed with the Vercel CLI (`make deploy-mobile`), not on
  every push. No secret is added to the repository.
- **One manual step for the user**: adding the phone app's address as a redirect URI of the Dropbox
  app. Until then the login works by pasting a code.
- **No desktop release**: the desktop app gains nothing, so no version tag is created.
- **Dropbox user limit**: phone users count towards the same limit as desktop users (500 in
  development status), because both use the same Dropbox app.
