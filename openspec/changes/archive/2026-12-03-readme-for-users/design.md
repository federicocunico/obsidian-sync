# Design

## Context

- The README (377 lines) mixes user and developer content. See proposal.md, "Why".
- The UI is vanilla TypeScript served by Vite (`npm run dev`, port 1420). It talks to the
  backend only through `@tauri-apps/api`:
  - `invoke` in `src/api.ts`, about 45 commands;
  - `listen` for 12 event channels;
  - `getCurrentWebview()` in `src/drop.ts`.

  Outside the Tauri window these calls throw, so the UI cannot render in a plain browser today.
- `@tauri-apps/api` 2.12.5, already a dependency, ships `@tauri-apps/api/mocks`:
  - `mockIPC(handler, { shouldMockEvents: true })` stands in for `invoke` and the event
    plugin;
  - `mockWindows()` stands in for the current window and webview.
- The developer machine has Edge at its standard path. Chromium-based browsers support
  `--headless --screenshot=<file> --window-size=W,H <url>`.
- The tray menu and native dialogs are drawn by the OS. They cannot be captured from the web
  UI, so the README describes them in text.

## Goals / Non-Goals

**Goals:**
- Screenshots that can be reproduced, with no personal data and no extra dependencies.
- A README a non-developer can follow from top to bottom.

**Non-Goals:**
- Screenshots of the tray menu, OS dialogs or Obsidian itself.
- Translating the README. It stays in English.
- A demo that works for every flow. It covers only the screens the README shows, and other
  commands return harmless defaults.
- Any change to the Rust backend, CI or the release workflow.

## Decisions

### D1. README layout: user part first, developer part last, same file

The order is:

1. Title and one-line pitch
2. Hero screenshot
3. Contents
4. Install
5. How it works, as 4 numbered steps with screenshots
6. Everyday use, covering:
   - the library: grid/list, sort, groups;
   - opening and syncing;
   - adding files;
   - deleting a vault;
   - conflicts and "Needs attention";
   - updates.
7. Accounts: Dropbox and OneDrive in plain text; Google Drive OAuth, Service Account and MEGA
   each under `<details>`
8. Where things are stored
9. Privacy
10. Troubleshooting
11. Upgrading from 0.1, short and under `<details>`
12. **For developers**: setup, `make` targets, checks, tests, end-to-end without a cloud, demo
    mode and screenshots, code layout and architecture, releases, app registrations, bumping
    rclone

The user chose this layout over a separate DEVELOPMENT.md.

The user part avoids jargon: "two-way sync" rather than "bisync", and rclone is mentioned once.
Every factual claim is checked against the current code or strings, not copied from the old
README:
- intervals and their defaults;
- the 2 s close detection;
- provider size limits;
- paths;
- the mass-deletion threshold.

### D2. Demo mode: mocked IPC, loaded only in dev and only with `?demo`

`src/main.ts` checks the flag before the first IPC call, like this:

```ts
if (import.meta.env.DEV && new URLSearchParams(location.search).has("demo")) {
  await (await import("./demo")).installDemo();
}
```

- `import.meta.env.DEV` is a compile-time constant, so Vite removes the branch and the dynamic
  chunk from `vite build`. A test checks this by grepping `dist/` for a demo-only marker.
- `src/demo/fixtures.ts` holds the fictional data:
  - **Vaults:** 5, for example "Personal", "Work notes", "Thesis", "Recipes", "Archive 2024".
    They sit in 2 groups plus ungrouped. Their states cover synced, syncing with progress,
    "Needs attention" and conflicts.
  - **Accounts:** 2, `alex@example.com` on Dropbox and a OneDrive account.
  - **Remote listing:** for the browser.
  - **Runs:** for the vault page and logs.

  All data uses `example.com` and neutral names. Dates are computed relative to "now", so
  labels like "Synced 14:32" stay realistic.
- `src/demo/index.ts` calls `mockWindows("main")` and
  `mockIPC(handler, { shouldMockEvents: true })`:
  - the handler answers the commands the README screens need from the fixtures;
  - `set_library_view` and `set_vault_group` update the in-memory config, so the UI can be
    clicked around;
  - every other command returns `null`.
- **Alternatives considered:**
  - **Static HTML mockups:** they drift from the real UI.
  - **Screenshots of the real app with a throwaway account:** these are manual, depend on the
    OS theme and risk personal data.
  - **A Rust-side fake backend:** too heavy for screenshots.

### D3. Capture: `scripts/screenshots.mjs` with headless Edge or Chrome

1. The script starts Vite programmatically, using `createServer` from the existing `vite`
   dependency, on a free port.
2. For each shot it runs the browser with:
   - `--headless=new`;
   - `--hide-scrollbars`;
   - `--force-device-scale-factor=2`, for sharp images on retina displays and GitHub;
   - `--window-size`;
   - `--screenshot=docs/screenshots/<name>.png`;
   - a URL such as `http://localhost:<port>/?demo&shot=delete#/vault?vault=work`.
3. It stops the server and exits non-zero if any shot failed.

**Finding the browser:**
1. the `OM_BROWSER` environment variable;
2. Edge's standard Windows paths, then Chrome's;
3. on macOS, `/Applications/Google Chrome.app` and `/Applications/Microsoft Edge.app`.

If none is found, the error lists the paths it tried and mentions `OM_BROWSER`.

**Dialogs and other states** that need a click, such as the delete dialog, are reached through
a `shot=<name>` parameter read by the demo, which opens the dialog after render. This avoids
browser automation, which would need Playwright as a new dependency.

**Light theme only.** The demo sets `data-theme="light"` when the app supports it; otherwise it
emulates the media query with `--force-prefers-color-scheme` / `--blink-settings`.

**Shot list:**

| File | Screen | Size (CSS px) |
|---|---|---|
| `library-grid.png` | library in grid layout, used as the hero image | 1100×720 |
| `library-list.png` | list layout with groups | 1100×720 |
| `browser.png` | vault browser | 1100×720 |
| `vault.png` | vault page with status and settings | 1100×800 |
| `delete.png` | delete dialog, "Everywhere" scope | 1100×720 |
| `welcome.png` | welcome/connect | 1100×820 |
| `library-dark.png` | library in the dark theme (added with `theme-preference`) | 1100×720 |

Implementation notes:
- The browser runs through async `execFile`, because a blocking call stops the dev server that
  runs in the same process.
- Vite binds to `127.0.0.1`.
- The theme is forced with `theme=light|dark` through the app's own `data-theme`.
- The first screenshots showed the list layout overflowing at the default window width of
  1120 px. The list columns were fixed in `styles.css` (fixed state, date and action columns,
  `nowrap` actions).

- **Entry points:** `npm run screenshots` and `make screenshots`, which shows up in
  `make help`.
- **Size:** the PNGs are optimized only by the browser, with no extra tool. If one goes over
  400 KB, the window is shrunk or the scale factor lowered to 1.5.

### D4. Merge and release

After `apply`, the steps are:
1. `make check` locally.
2. Push the branch and open a PR from `vault-library-improvements` to `main`. Opening the PR is
   what starts CI on the branch.
3. Wait for a green run, meaning the run's conclusion is success (AGENTS.md).
4. Merge with a merge commit, which keeps the two features' commits.
5. Run `make release VERSION=0.3.0`, which pushes the `v0.3.0` tag.
6. Watch `make release-status` until the release is published.

At each step, stop and report instead of forcing it, when any of these happens:
- CI fails;
- the merge conflicts;
- the release workflow fails.

## Risks / Trade-offs

- **The demo drifts from the backend's DTOs.** → Fixtures are typed with `src/types.ts`, so
  `npm run typecheck` fails when a type changes.
- **The `?demo` code leaks into production.** → The `import.meta.env.DEV` guard plus a check
  that `dist/` has no demo marker after `npm run build`, run as part of the screenshot task's
  verification.
- **Headless screenshots fire before the async render finishes.** → Use
  `--virtual-time-budget=3000` so the page settles. If that is not enough, the demo sets
  `document.title = "ready"` and the script waits a fixed delay.
- **Headless flags differ across browser versions.** → `--headless=new` is supported since
  Chrome/Edge 109, and the script prints the browser version it used.
- **Screenshots go stale after UI changes.** → One command regenerates them, and the
  developer section says when to run it.
- **The release tag ships code whose end-to-end tests are incomplete** (tasks 8.1/8.2 of
  `vault-library-improvements` with real accounts). → The tag is cut only after `make check`
  and CI are green. The user asked for the release, and the remaining manual checks are listed
  in the report before tagging.

## Open Questions

- Exact window sizes may be tuned once the first screenshots are seen. This does not change
  the approach.
