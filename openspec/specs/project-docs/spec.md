# project-docs Specification

## Purpose
Defines what the project's README tells users and developers, the screenshots it shows, and
how those screenshots are produced from the real UI with fictional data.

## Requirements

### Requirement: README puts users first

The README SHALL open with the part for people who use the app: what it is, a screenshot,
install, how it works, everyday tasks, privacy and troubleshooting. Build, CI, release and
app-registration content SHALL appear only in a "For developers" section at the end.

#### Scenario: A user reads from the top

- **GIVEN** someone who has never built software opens the README
- **WHEN** they read down to the "For developers" heading
- **THEN** they have seen how to install and use the app on Windows and macOS
- **AND** they have not met `make`, `cargo`, `npm`, CI or tag instructions

#### Scenario: A developer jumps to their part

- **WHEN** a developer follows the "For developers" link in the README's contents
- **THEN** they find prerequisites, `make` targets, `make check`, the code layout, tests,
  end-to-end testing without a cloud account, releases, app registrations and bumping rclone

### Requirement: No existing information is lost

Every instruction in the previous README SHALL still be present after the rewrite, in the user
or the developer part, possibly shortened or folded, unless it is no longer true.

#### Scenario: An advanced setup is still documented

- **WHEN** a user needs the Google Drive OAuth client, Service Account or MEGA setup
- **THEN** the README still has the full steps, folded under an expandable block in the user part

#### Scenario: Outdated text is corrected

- **GIVEN** the previous README describes behavior that changed (for example "Remove from
  library" instead of "Delete vault…")
- **WHEN** the README is rewritten
- **THEN** it describes the current behavior

### Requirement: README states only supported platforms

The README SHALL name Windows 10/11 x64 and macOS on Apple Silicon as the supported systems
and SHALL say that Intel Macs are not supported.

#### Scenario: An Intel Mac user checks the install section

- **WHEN** someone with an Intel Mac reads the install section
- **THEN** it tells them there is no build for their machine

### Requirement: README shows screenshots of the current UI

The README SHALL embed screenshots of at least the vault library (grid), the library as a list
with groups, the vault browser, a vault's page, the delete dialog and the welcome screen,
stored in the repository under `docs/screenshots/`.

#### Scenario: Screenshots render on GitHub

- **WHEN** the README is viewed on GitHub
- **THEN** each screenshot loads from `docs/screenshots/` with alt text describing it

### Requirement: Screenshots contain no personal data

Screenshots SHALL show only fictional vaults, accounts, emails, paths and file names.

#### Scenario: Inspecting a screenshot

- **WHEN** anyone looks at a screenshot in the README
- **THEN** every name, email and path in it is fictional demo data

### Requirement: Demo mode exists only in the dev server

Running the frontend dev server with `?demo` in the URL SHALL render the UI in a normal
browser with fictional data and no backend. A release build SHALL contain no demo data or
demo code path.

#### Scenario: Opening the demo

- **GIVEN** the frontend dev server is running
- **WHEN** a browser opens it with `?demo`
- **THEN** the library shows the demo vaults and every screen used for screenshots renders
  without errors, with no account, rclone or Tauri runtime

#### Scenario: A release build ignores the flag

- **GIVEN** a production build of the app
- **WHEN** its page is loaded with `?demo`
- **THEN** the app behaves exactly as without it
- **AND** the built files contain none of the demo data

### Requirement: Screenshots are regenerated with one command

A single command SHALL regenerate every README screenshot from the demo mode at fixed window
sizes, overwriting the files in `docs/screenshots/`, using a browser already installed on the
machine. It SHALL fail with a clear message when no supported browser is found.

#### Scenario: Regenerating after a UI change

- **GIVEN** Edge or Chrome is installed
- **WHEN** a developer runs the screenshot command
- **THEN** every README screenshot is rewritten with the current UI and the same file names

#### Scenario: No browser available

- **GIVEN** neither Edge nor Chrome can be found
- **WHEN** a developer runs the screenshot command
- **THEN** it exits with an error that names the browsers it looked for and how to point it
  to one
