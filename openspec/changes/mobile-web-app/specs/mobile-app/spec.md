# Spec Delta

## Purpose

Defines the phone web app as a product: how it is installed, starts without a connection, updates,
and keeps the user's notes private while being served from a public address.

## ADDED Requirements

### Requirement: Installable phone web app
The phone app SHALL be a web app that can be added to the Home Screen on iPhone and iPad (iOS 17 or
later) and on Android (current Chrome). Once installed it SHALL open full screen, with its own icon
and name and without the browser's address bar.

#### Scenario: Opened from the Home Screen
- **GIVEN** the user added the app to the iPhone's Home Screen
- **WHEN** they tap its icon
- **THEN** it opens full screen, without Safari's address bar, and no content is hidden by the notch or the home indicator

#### Scenario: Obsidian is not installed
- **GIVEN** a phone without Obsidian
- **WHEN** the user opens a vault in the phone app
- **THEN** they can read and edit its notes

### Requirement: Install guide on iPhone
On iPhone and iPad, when the app is open in a browser tab, it SHALL explain how to add it to the Home
Screen and SHALL NOT offer the login there, because the browser may delete the data of a site that is
not installed.

#### Scenario: First visit with Safari
- **WHEN** the user opens the app's address in Safari on an iPhone
- **THEN** the app shows the steps "Share" and "Add to Home Screen", and no login button

#### Scenario: Android
- **WHEN** the user opens the app's address in Chrome on Android
- **THEN** the login is available, and an "Install" button is shown when the browser supports it

### Requirement: Starts without a connection
After its first complete load, the app SHALL start and show the vaults kept on the phone without a
connection.

#### Scenario: Airplane mode
- **GIVEN** a vault is kept on the phone and the phone is in airplane mode
- **WHEN** the user opens the app
- **THEN** the vault's folders and notes open, and the app says that it is offline

### Requirement: New versions wait for the user
When a new version of the app is available, the app SHALL tell the user and SHALL switch to it only
when the user accepts or at a later start. Switching SHALL NOT lose an edit.

#### Scenario: Update while writing
- **GIVEN** the user is editing a note and a new version was downloaded
- **WHEN** the update notice appears
- **THEN** the editor stays as it is, and after the user taps "Update" the note contains everything they typed

### Requirement: Name and unofficial notice
The phone app SHALL be named "Obsidian Manager", SHALL use the project's own logo, and SHALL show
"Unofficial — not affiliated with Obsidian" on the welcome screen and in Settings.

#### Scenario: Welcome screen
- **WHEN** the app starts with no account connected
- **THEN** it shows the name, the logo and the unofficial notice

### Requirement: No server receives the user's data
Notes, attachments, file names and the login SHALL travel only between the phone and Dropbox. The
site that hosts the app SHALL only serve the app's own files. The app SHALL NOT include analytics or
load code from any other site.

#### Scenario: Inspecting the traffic
- **WHEN** the user logs in, syncs a vault and edits a note
- **THEN** every request goes to the app's own address, for its own files, or to Dropbox, except for remote images that a note itself links to

### Requirement: Notes cannot run code
The content of a note or an attachment SHALL NOT run scripts or change the app outside the note's own
area, whatever HTML it contains.

#### Scenario: Script inside a note
- **GIVEN** a note contains a `<script>` element and an image with an `onerror` attribute
- **WHEN** the note is shown
- **THEN** no script runs, and the rest of the note is shown

#### Scenario: HTML attachment
- **GIVEN** a vault contains `page.html`
- **WHEN** the user opens it
- **THEN** the app offers to share or save the file, and does not open it as a page of the app

### Requirement: Light and dark
The app SHALL follow the phone's light or dark setting. In both, text SHALL have at least 4.5:1
contrast with its background.

#### Scenario: Phone switches to dark
- **GIVEN** the app is open in light mode
- **WHEN** the phone switches to dark mode
- **THEN** the app turns dark without a restart
