# Proposal

## Why

The UI already has a dark theme, but it only follows the operating system: someone who wants
the app light on a dark system, or the other way round, cannot choose. Some colors are also
fixed for the light theme. The worst case is the red delete button, which uses the error
*text* color as its background: in dark mode that is light pink under white text, nearly
unreadable, on the most dangerous button in the app.

## What Changes

- **Theme choice in Settings:** an "Appearance" card with **System** (default), **Light** and
  **Dark**. The choice applies immediately, is saved in the app's settings, and is used at the
  next start before the window appears.
- **Native window frame follows the choice:** the window's title bar (Windows) and frame
  (macOS) use the same theme as the content, not only the system's.
- **Dark-theme color fixes:** every color in the stylesheet comes from theme tokens with a
  light and a dark value. This covers:
  - the solid buttons (delete, warning) and the text on them;
  - the provider icons;
  - the brand mark;
  - the shadows and the dialog backdrop.

  Text and buttons meet WCAG AA contrast, 4.5:1 for text, in both themes.
- No change to the tray icons. They already have light and dark variants (template images on
  macOS).

## Capabilities

### New Capabilities

- `appearance`: the app's light/dark theme, covering the user's choice, following the system,
  persistence, the native window frame and the legibility of both themes.

### Modified Capabilities

None.

## Impact

- `src/styles.css`:
  - new tokens: `--danger-solid`, `--on-solid`, provider colors, `--shadow`, `--backdrop`;
  - `:root[data-theme="light"|"dark"]` overrides next to the existing media query.
- `src/main.ts` / `src/state.ts` apply `data-theme` from the config. `src/views/appsettings.ts`
  gets the Appearance card.
- Rust:
  - `Config.appearance` with `theme: System|Light|Dark`, serde default, no schema bump;
  - a `set_theme` command that saves the choice and calls the window's `set_theme`;
  - the same call at startup.

  The frontend gets no new window permission: the capability stays "app commands only".
- Types and API: `Theme`, `Config.appearance`, `api.setTheme`.
- Independent of `readme-for-users`. Its screenshots stay light-only. A dark screenshot can be
  added later with the same script.
