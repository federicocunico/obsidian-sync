# Spec Delta

## Purpose

Connects the phone app to the user's Dropbox without any setup or server, limits what the login may
touch, and lets the user remove it from the phone.

## ADDED Requirements

### Requirement: Dropbox login on the phone
The phone app SHALL connect one Dropbox account through Dropbox's own login page. It SHALL need no
key, ID or secret from the user, and SHALL stay logged in until the user logs out or the access is
revoked. No other provider SHALL be offered.

#### Scenario: First login
- **GIVEN** the installed app with no account
- **WHEN** the user taps "Connect Dropbox" and allows access on Dropbox's page
- **THEN** the app shows the connected account and the vaults in its vault folder

#### Scenario: Days later
- **GIVEN** the user logged in a week ago
- **WHEN** they open the app
- **THEN** it syncs without asking to log in again

#### Scenario: Access denied
- **WHEN** the user taps "Cancel" on Dropbox's page
- **THEN** the app returns to the welcome screen and says that access was not granted

### Requirement: Login with a code
The app SHALL offer a second way to log in, in which Dropbox shows a code that the user pastes into
the app, for phones on which the login page does not return to the app.

#### Scenario: Pasting the code
- **GIVEN** the user chose "Log in with a code" and allowed access
- **WHEN** they paste the code shown by Dropbox
- **THEN** the account is connected as with the normal login

#### Scenario: Wrong or expired code
- **WHEN** the user pastes a code that Dropbox refuses
- **THEN** no account is connected, and the app says to get a new code

### Requirement: Only the permissions it needs
The login SHALL ask only to see the account's name and to read and write files. The app SHALL NOT
read, create, change or delete anything outside the vault folder, except listing folders while the
user chooses another vault folder.

#### Scenario: Other folders untouched
- **GIVEN** the Dropbox account also contains `/Photos`
- **WHEN** the user browses, edits and syncs vaults
- **THEN** no file in `/Photos` is read or changed

### Requirement: Vault folder
The app SHALL look for vaults in `/Obsidian` by default and SHALL let the user choose another folder.
A folder directly inside it SHALL be listed as a vault when it contains an `.obsidian` folder.

#### Scenario: Default folder
- **GIVEN** `/Obsidian` contains `Work/.obsidian/` and `Old/` without `.obsidian`
- **WHEN** the vaults are listed
- **THEN** `Work` is listed as a vault and `Old` is not

#### Scenario: The folder does not exist
- **GIVEN** the Dropbox account has no `/Obsidian` folder
- **WHEN** the vaults are listed
- **THEN** the app says so and offers "Choose another folder", and creates nothing

### Requirement: Access revoked
When Dropbox refuses the login, the app SHALL ask the user to log in again. The vaults on the phone
and the edits not uploaded yet SHALL be kept and stay usable.

#### Scenario: Revoked from Dropbox's settings
- **GIVEN** two edits wait to be uploaded and the user revoked the app in Dropbox's settings
- **WHEN** the app tries to sync
- **THEN** it shows "Log in again", the notes still open, and after the login both edits are uploaded

#### Scenario: A different account
- **GIVEN** the phone holds vaults of one Dropbox account
- **WHEN** the user logs in again with another Dropbox account
- **THEN** the login is refused with an explanation, and nothing is uploaded to the other account

### Requirement: Log out
"Log out" SHALL end this phone's access at Dropbox and delete the login and every vault copy from the
phone, without changing anything in Dropbox. When edits have not been uploaded, the app SHALL name
them and ask for confirmation first.

#### Scenario: Log out with everything uploaded
- **WHEN** the user confirms "Log out"
- **THEN** the phone holds no login and no notes, and the vaults in Dropbox are unchanged

#### Scenario: Edits waiting
- **GIVEN** `Ideas.md` has an edit that was not uploaded
- **WHEN** the user taps "Log out"
- **THEN** the app warns that the edit to `Ideas.md` will be lost and logs out only after a confirmation
