# Design

## Context

- `src/styles.css` defines about 25 color tokens on `:root`, with dark values under
  `@media (prefers-color-scheme: dark)`. `color-scheme: light dark` is set.
- Some rules bypass the tokens:
  - `button.danger-solid` uses `--error-fg` as its background with `#fff` text;
  - `button.warn-solid` uses `#fff` text on `--warn-solid`, about 3:1 contrast in dark;
  - `.brand-mark` is fixed `#0f766e`;
  - `.provider-icon.*` uses light tiles;
  - shadows and the `.overlay` backdrop use fixed `rgba`.
- `capabilities/default.json` allows the frontend only `core:event:default` and the app's own
  commands, with no window API. So the frontend cannot call `getCurrentWindow().setTheme()`
  itself.
- The main window starts hidden and is shown by the backend, so the theme can be applied
  before the first visible paint.
- Settings live in `config.json` (`Config`, serde-default fields, as `library` was added in
  `vault-library-improvements`).

## Goals / Non-Goals

**Goals:**
- System, Light and Dark, with the choice persisted.
- The native frame matches the theme.
- Every color is tokenized, with AA contrast in both themes.

**Non-Goals:**
- Custom accent colors or other themes.
- Theming the tray menu, which is native and follows the OS.
- Theming Obsidian itself.

## Decisions

### D1. CSS: `data-theme` overrides on top of the media query

The stylesheet keeps the system-following rules and adds forced themes:

```css
:root { /* light tokens */ color-scheme: light dark; }
@media (prefers-color-scheme: dark) { :root:not([data-theme="light"]) { /* dark tokens */ } }
:root[data-theme="dark"] { /* dark tokens */ color-scheme: dark; }
:root[data-theme="light"] { color-scheme: light; }
```

- "System" means no `data-theme` attribute, so the media query keeps tracking the OS live.
- Plain CSS cannot share one block between a media query and a selector outside it, so the
  dark tokens appear twice: once under the media query and once under `:root[data-theme="dark"]`.
  `src/contrast.test.ts` fails if the two blocks differ. (Implementation note: this replaces
  the "shared selector list" idea, which CSS does not allow. `light-dark()` was not used
  because older macOS WebKit lacks it.)
- **Alternative considered:** JS listening to `matchMedia` and always setting `data-theme`.
  This is more code and loses the zero-JS live tracking.

### D2. Tokens for the remaining colors

| Token | Light | Dark |
|---|---|---|
| `--danger-solid` | `#b42318` | `#e5484d` |
| `--on-solid` | `#ffffff` | `#ffffff` or near-black, per pair |
| `--warn-solid` | stays light | darkened, or given a dark label |
| `--brand` | `#0f766e` | `#0f766e` |
| `--dropbox-bg` / `--dropbox-fg` | light tiles | dark tiles |
| `--onedrive-bg` / `--onedrive-fg` | light tiles | dark tiles |
| `--shadow` | `rgba(0,0,0,.12)` | `rgba(0,0,0,.5)` |
| `--backdrop` | `rgba(15,20,25,.45)` | `rgba(0,0,0,.6)` |

- **Solid buttons:** the label color is chosen per pair so contrast is at least 4.5:1. The
  values are computed by the contrast test (D5), not eyeballed.
- **Brand mark:** the logo color is the same in both themes. It sits on its own tile, which
  meets 3:1 against both page backgrounds.
- **Rule:** after this change, no hex or rgba value appears outside the token blocks. A test
  enforces it.

### D3. Persistence and startup

**Config:**
- `Config.appearance: Appearance { theme: Theme }`, where `Theme` is `System`, `Light` or
  `Dark`, serialized in lowercase with `#[serde(other)]` mapping to `System`.
- The field is serde-default, so there is no schema bump and old files load as System.

**Command:** `set_theme(theme) -> Config`. It persists the config, then calls
`WebviewWindow::set_theme(match theme { System => None, Light => Some(Light), Dark => Some(Dark) })`
on the `main` window. It returns the new config so the frontend updates `ctx.config`.

**Startup:**
1. The Rust setup calls the same window `set_theme` after loading the config and before the
   window is first shown. The native frame is right from the first frame, and the webview's
   `prefers-color-scheme` follows the window theme in Tauri v2 (WebView2 and WKWebView).
2. The frontend sets `document.documentElement.dataset.theme` from `ctx.config.appearance`
   right after the first `getConfig()`, before rendering. A forced theme is correct even if
   the webview did not pick up the window theme.

**Frontend:**
- An `applyTheme(t)` helper in `src/state.ts` removes the attribute for System and sets it
  otherwise.
- It runs on config load and after `setTheme`.

### D4. Settings UI

- A new "Appearance" card in `appsettings.ts`, above "Per-vault settings": a segmented
  control (System · Light · Dark).
- It uses the same segmented component as the library's Grid/List toggle, with
  `role="radiogroup"` and arrow-key navigation.
- **Optimistic update:** `applyTheme` runs immediately, then `api.setTheme`. On error the
  previous theme is restored and the existing toast shows the error.
- No new mockup is needed: the component already exists and was approved with the library
  toolbar.

### D5. Tests

- **Rust:**
  - `Appearance` serde: missing field → System, unknown value → System, round trip;
  - the `set_theme` command persists the choice. The window call is behind a small trait or a
    no-op in tests.
- **Vitest:**
  - a `contrast.test.ts` parses the token blocks of `styles.css` for light and dark, computes
    WCAG contrast for the listed text/background pairs, and asserts at least 4.5 (or 3 for
    large text and UI);
  - the same test asserts that no hex or `rgba(` appears outside the token blocks;
  - `applyTheme` sets or removes the attribute.
- **Manual (`make dev`):**
  - switch each option with the OS in light and in dark;
  - check that the title bar follows;
  - restart with Dark and check there is no light flash.

## Risks / Trade-offs

- **The webview's `prefers-color-scheme` does not follow `window.set_theme` on some OS or
  webview versions.** → Forced themes do not depend on it, because `data-theme` covers them.
  Only System relies on the media query, and System is exactly the OS setting.
- **A light flash at startup with Dark forced.** → The window is hidden until the backend
  shows it, and both the native theme and `data-theme` are set before that. If a flash is
  still seen, the backend also sets the window's background color to the theme's `--bg`.
- **Parsing CSS in a test is fragile.** → The parser only reads `--name: value;` lines inside
  the named token blocks, and the blocks are marked with comments.
- **Changing token values shifts the approved look.** → Light values stay the same except the
  new tokens, so only the dark theme and the solid buttons change visibly.
