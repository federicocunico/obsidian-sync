# Tasks

## 1. Demo mode (dev server only)

- [x] 1.1 Create `src/demo/fixtures.ts`, typed against `src/types.ts`, with fictional data:
  - 5 vaults: 2 groups plus ungrouped, with synced, syncing, needs-attention and conflicts
    states;
  - 2 accounts on `example.com`;
  - a remote listing and runs, with dates relative to now.

  Verify: `npm run typecheck` passes, and a grep finds no real name, email or local path.
- [x] 1.2 Create `src/demo/index.ts` (`installDemo`):
  - `mockWindows("main")`;
  - `mockIPC(handler, { shouldMockEvents: true })`;
  - answers for the commands the README screens use;
  - in-memory `set_library_view` and `set_vault_group`;
  - `null` for any other command;
  - a `shot=<name>` parameter that opens the delete dialog or sets the list layout after
    render.

  Verify: a vitest test calls the handler for `get_status`, `get_config`, `list_profiles`,
  `list_remote` and `set_vault_group`, and checks their results.
- [x] 1.3 Load the demo from `src/main.ts` only when `import.meta.env.DEV` and `?demo` are both
  set, before the first IPC call. Verify:
  - with `npm run dev`, opening `/?demo#/library` in a browser shows the demo vaults with no
    console errors;
  - after `npm run build`, a grep of `dist/` finds no demo marker string.

## 2. Screenshot script

- [x] 2.1 Write `scripts/screenshots.mjs`:
  - start Vite through its API on a free port;
  - find the browser: `OM_BROWSER`, then Edge and Chrome on Windows and macOS;
  - capture each shot in the design's table with headless Edge/Chrome at scale 2, using
    `--virtual-time-budget`, into `docs/screenshots/`;
  - print the browser version;
  - exit non-zero if any shot fails, or if no browser is found, with a message listing the
    paths tried and `OM_BROWSER`.

  Verify: running it writes all 6 PNGs, and running with `OM_BROWSER=nope` fails with that
  message.
- [x] 2.2 Add the `screenshots` npm script and the `make screenshots` target. Verify:
  `make help` lists it and `make screenshots` regenerates the files.
- [x] 2.3 Generate the screenshots and look at each one. Check:
  - the correct screen, light theme, nothing cut off, no scrollbars;
  - only fictional data;
  - each file is at most about 400 KB (if not, adjust the size or scale).

  Verify: the files are in `docs/screenshots/` and I have looked at each one.

## 3. README rewrite

- [x] 3.1 Write the user part following design D1:
  - pitch and hero image;
  - contents;
  - install (Windows, macOS, unsigned warning, no Intel);
  - "How it works", 4 steps with screenshots;
  - everyday use: library, grid/list, sort, groups, open and sync, adding files, deleting a
    vault, conflicts, "Needs attention", updates;
  - accounts, with Google, Service Account and MEGA under `<details>`;
  - where things are stored, privacy, troubleshooting;
  - upgrading from 0.1 under `<details>`.

  Check every number and behavior against the code and `src/strings.ts`. Verify: none of
  `make`, `cargo`, `npm` or CI appears above the "For developers" heading.
- [x] 3.2 Write "For developers":
  - setup and `make` targets, `make check`, tests;
  - `OM_E2E_REMOTE_ROOT`;
  - demo mode and `make screenshots`, including when to re-run it;
  - code layout and architecture: rclone sidecar, coordinator, Obsidian monitor, deletion;
  - releases, app registrations, bumping rclone.

  Verify: every section of the old README is accounted for, using a checklist made from its
  headings and instructions.
- [x] 3.3 Check the rendering and the links. Verify:
  - every image path exists;
  - every anchor in the contents resolves (`#for-developers` and so on);
  - the relative links `PRIVACY.md` and `AGENTS.md` exist;
  - the README renders correctly in a Markdown preview.

## 4. Checks and integration

- [x] 4.1 Run `make check` locally, with the same steps as CI, and verify it exits 0. If memory
  runs short again, run the Rust and frontend halves separately (`make check-rust`,
  `make check-frontend`) and record that. Result: not completed locally (killed twice for low
  memory); the same steps ran green in CI on the PR and on `main`.
- [x] 4.2 Commit on `vault-library-improvements` and push. Open a PR to `main` with
  `gh pr create`, which starts CI on the branch. Verify: the PR exists and its checks have
  started.
- [x] 4.3 Wait for CI. Verify: the run's conclusion is success (`gh run view <id> --json
  conclusion`), not just the individual jobs. If it fails, fix it and repeat. Never merge on
  red.
- [x] 4.4 Merge the PR into `main` with a merge commit, then update local `main`. Verify:
  `git log origin/main` contains both changes, and CI on `main` is green.
- [x] 4.5 Run `make release VERSION=0.3.0` and follow `make release-status`. Verify: release
  `v0.3.0` is published with the Windows installers, and with the macOS `.dmg` or the note
  that no macOS runner was available.

## Workflow follow-up

- Archive `vault-library-improvements` and `readme-for-users` once their remaining manual
  checks are done (`/opsx:archive`).
