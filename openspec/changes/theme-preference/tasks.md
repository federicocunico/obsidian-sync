# Tasks

## 1. Theme tokens and legibility

- [x] 1.1 Move every fixed color in `src/styles.css` into tokens:
  - `--danger-solid`, `--on-solid`, `--brand`;
  - the provider colors;
  - `--shadow`, `--backdrop`.

  Give each a light and a dark value, and fix the `danger-solid` and `warn-solid` buttons.
  Verify: in `make dev` with the OS in dark mode, the delete dialog, warning buttons, provider
  icons and dialogs look right.
- [x] 1.2 Restructure the dark tokens into one block that applies under
  `prefers-color-scheme: dark` unless `data-theme="light"`, and also under `data-theme="dark"`.
  Set `color-scheme` per forced theme. Verify: setting the attribute by hand in the devtools
  console switches the theme both ways, whatever the OS setting.
- [x] 1.3 Add `src/contrast.test.ts`, which:
  - reads the light and dark token blocks;
  - checks WCAG contrast for the text and button pairs: 4.5:1 for text, 3:1 for large text and
    UI;
  - fails if a hex or `rgba(` value appears outside the token blocks.

  Verify: `npm test` passes, and fails if `--danger-solid` is set back to a pink value.

## 2. Persisted choice and native frame

- [x] 2.1 In Rust:
  - add `Appearance { theme: Theme }` to `Config`, serde default, with an unknown value
    mapping to System;
  - add the `set_theme` command, which persists and sets the `main` window's theme;
  - register the command, and apply the theme at startup before the window is first shown.

  Verify: unit tests cover a missing field → System, an unknown value → System, a round trip,
  and the command persisting the choice. `cargo test` passes.
- [x] 2.2 In the frontend:
  - add `Theme` and `Config.appearance` to `src/types.ts`, `api.setTheme`, and `applyTheme`
    in `src/state.ts`;
  - apply the theme after the first config load and before the first render.

  Verify: a vitest test checks that `applyTheme("system")` removes the attribute and that
  `"dark"` and `"light"` set it. `npm run typecheck` passes.
- [ ] 2.3 Add the Appearance card in Settings: a System · Light · Dark segmented control with
  `role="radiogroup"` and arrow keys. It applies optimistically, rolls back with a toast on
  error, and updates `ctx.config`. Verify in `make dev`:
  - each option applies immediately, including on an open dialog;
  - the title bar follows the choice;
  - after restarting with Dark, the window opens dark with no light flash;
  - System follows an OS switch live.
- [x] 2.4 Document the theme choice in the README's user part, in Settings / everyday use.
  Verify: the README mentions System, Light and Dark and where to find them.

## 3. Checks

- [ ] 3.1 Run `make check` locally, with the same steps as CI. Verify: it exits 0, or the
  Rust and frontend halves pass separately if memory is short, and that is recorded.
