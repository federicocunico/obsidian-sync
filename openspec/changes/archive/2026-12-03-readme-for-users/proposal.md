# Proposal

## Why

The README is 377 lines. Most of it is for developers and maintainers (build, CI, app
registrations, releases), so someone who just wants to sync their Obsidian vaults has to dig
for what matters: what the app does, how to install it, how to use it. It also has no
screenshots, so you cannot see the app before installing it. The vault library work
(deletion, groups, grid/list) makes the README out of date as well ("Remove from library").

## What Changes

- **README restructured, same file, in English:**
  - **Top, for users:** what Obsidian Manager is (2–3 lines), a screenshot, install (Windows,
    macOS, the "unsigned" warning), a short "How it works" (connect an account → pick or
    create a vault → open in Obsidian → it syncs by itself), the everyday tasks (library,
    groups and sorting, deleting a vault, conflicts, "Needs attention"), privacy and
    troubleshooting. Short sentences, no build or CI terms.
  - **Bottom, "For developers":** prerequisites, `make` targets, `make check`, layout and
    architecture (rclone sidecar, coordinator, monitor), tests, end-to-end without a cloud
    account, releases and tags, app registrations, bumping rclone. The current content moves
    here, tidied, nothing lost.
  - Advanced account setups (Google Drive OAuth client, Service Account, MEGA) stay in the user
    part but folded under `<details>` so they do not dominate the page.
- **Screenshots** in `docs/screenshots/*.png`, embedded in the README: library (grid), library
  (list with groups), vault browser, vault page, delete dialog, welcome/connect.
- **Demo mode for the dev server only:** opening the Vite dev server with `?demo` mocks the
  Tauri backend with fictional data (vaults, accounts, runs), so the UI renders in a normal
  browser with no account, no rclone and no personal data. It is never part of a release build.
- **Screenshot script** (`npm run screenshots` / `make screenshots`): starts the dev server,
  captures each screen with the installed Edge or Chrome in headless mode at a fixed size, and
  writes the PNGs. No new npm dependency.
- **After the change is applied and checked:** merge `vault-library-improvements` (which carries
  this change) into `main` once CI is green, then tag the next release, `v0.3.0` (new features
  since `v0.2.3`).

## Capabilities

### New Capabilities

- `project-docs`: what the README must contain and for whom (user part first, developer part
  last), the screenshots it shows and how they are produced (dev-only demo mode, capture
  script), and keeping them current.

### Modified Capabilities

None. The app's behavior does not change; demo mode exists only in the dev server.

## Impact

- `README.md` rewritten (content kept, reordered, user part simplified).
- New `docs/screenshots/` (PNG files, roughly 100–300 KB each).
- New `src/demo/` (fixture data and the mock IPC handler), loaded by `src/main.ts` only when
  `import.meta.env.DEV` and `?demo` are both set, so Vite drops it from production builds.
- New `scripts/screenshots.mjs`, a `screenshots` npm script and a `make screenshots` target.
- No Rust changes, no new dependencies, no change to CI or the release workflow.
- Git: merge to `main` and the `v0.3.0` tag, which starts the release workflow.
