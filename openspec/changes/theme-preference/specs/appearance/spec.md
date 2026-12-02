# Spec Delta

## Purpose

Lets users choose between a light and a dark theme, or follow the system. Both themes stay
legible, and the window frame matches the content.

## ADDED Requirements

### Requirement: Theme follows the system by default

With no choice saved, the app SHALL use the operating system's light or dark setting and
SHALL switch when that setting changes while the app runs.

#### Scenario: First start on a dark system

- **GIVEN** a new installation and the OS set to dark mode
- **WHEN** the app window opens
- **THEN** it uses the dark theme

#### Scenario: The system switches while the app is open

- **GIVEN** the theme choice is System and the window is open in light mode
- **WHEN** the user switches the OS to dark mode
- **THEN** the window switches to the dark theme without a restart

### Requirement: User chooses the theme in Settings

Settings SHALL offer System, Light and Dark. Choosing one SHALL apply it at once to the whole
window, overriding the OS setting for Light and Dark.

#### Scenario: Forcing light on a dark system

- **GIVEN** the OS is in dark mode
- **WHEN** the user chooses Light in Settings
- **THEN** the window turns light immediately, including any open dialog

#### Scenario: Back to System

- **GIVEN** the choice is Dark and the OS is in light mode
- **WHEN** the user chooses System
- **THEN** the window turns light

### Requirement: Theme choice persists

The choice SHALL be saved in the app's settings and applied at the next start before the
window is shown. Settings saved without a choice, or with an unknown value, SHALL behave as
System.

#### Scenario: Restart keeps the choice

- **GIVEN** the user chose Dark
- **WHEN** the app is quit and started again
- **THEN** the window opens dark, with no light flash

#### Scenario: Settings from an older version

- **GIVEN** a settings file written before this feature
- **WHEN** the app starts
- **THEN** it follows the system and the file loads without error

### Requirement: Window frame matches the theme

The native window frame and title bar SHALL use the same light or dark appearance as the
content, on Windows and macOS.

#### Scenario: Dark choice on a light system

- **GIVEN** the OS is in light mode and the user chose Dark
- **WHEN** the window is shown
- **THEN** its title bar is dark as well

### Requirement: Both themes are legible

In each theme, text SHALL have at least 4.5:1 contrast with its background, and large text
and button labels SHALL have at least 3:1 contrast with theirs. No element SHALL keep a
light-only color in the dark theme.

#### Scenario: Delete button in dark mode

- **GIVEN** the dark theme
- **WHEN** the delete dialog shows its red delete button
- **THEN** the button label has at least 4.5:1 contrast with the button

#### Scenario: Provider icons in dark mode

- **GIVEN** the dark theme
- **WHEN** the accounts or connect screen shows the Dropbox and OneDrive icons
- **THEN** their tiles use dark-theme colors, not light tiles on a dark page
