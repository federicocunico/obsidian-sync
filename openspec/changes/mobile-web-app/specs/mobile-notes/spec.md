# Spec Delta

## Purpose

Lets the user find, read and edit their notes on a phone, formatted as Obsidian users expect, with
every change limited to what the user typed.

## ADDED Requirements

### Requirement: Browse a vault
The app SHALL show a vault's folders, notes and other files by name, with folders first, and a list
of the notes opened or changed most recently. Notes SHALL be shown without the `.md` extension.

#### Scenario: Open a folder
- **GIVEN** `Work` contains the folder `Clients` and the note `Plan.md`
- **WHEN** the user opens `Work`
- **THEN** `Clients` is listed before `Plan`, and tapping `Clients` shows what is in it with a way back

### Requirement: Search offline
The app SHALL search the names and the text of all notes on the phone in the open vault, ignoring
upper and lower case and accents, and SHALL show the matching passage. It SHALL work offline.

#### Scenario: Word inside a note
- **GIVEN** the phone is offline and `Trip.md` contains "Caffè Florian"
- **WHEN** the user searches "caffe florian"
- **THEN** `Trip` is found, with that passage highlighted

### Requirement: Formatted reading view
A note SHALL open formatted: headings, lists, tasks, tables, quotes, callouts, code with colors, math,
footnotes, highlights, tags and its properties. A single line break SHALL be shown as a line break, as
Obsidian does by default. Obsidian comments SHALL be hidden.

#### Scenario: Callout
- **GIVEN** a note contains `> [!warning] Deadline` followed by `> Friday`
- **WHEN** the note is shown
- **THEN** a colored box titled "Deadline" contains "Friday"

#### Scenario: Properties
- **GIVEN** a note starts with YAML properties `status: draft` and `tags: [work]`
- **WHEN** the note is shown
- **THEN** the properties appear as a table above the text, not as raw YAML

#### Scenario: Wide table
- **WHEN** a table is wider than the screen
- **THEN** only the table scrolls sideways, not the page

### Requirement: Links between notes
`[[Note]]`, `[[Note|text]]`, `[[Note#Heading]]` and Markdown links to files in the vault SHALL open
their target, found as Obsidian does: by path, or by name anywhere in the vault. A link with no target
SHALL look different and offer to create the note.

#### Scenario: Note in another folder
- **GIVEN** `Plan.md` contains `[[Rossi#Contacts]]` and the vault has `Clients/Rossi.md`
- **WHEN** the user taps the link
- **THEN** `Clients/Rossi` opens at the heading "Contacts", and Back returns to `Plan`

#### Scenario: Missing note
- **WHEN** the user taps a link to a note that does not exist
- **THEN** the app offers to create it

#### Scenario: Web link
- **WHEN** the user taps a link to a website
- **THEN** it opens in the browser, and the app stays where it was

### Requirement: Embedded files
`![[file]]` and Markdown images SHALL show images, audio, video and PDFs from the vault inside the
app, and other notes in place. A size given in the embed SHALL be respected. Other file types SHALL be
offered to the phone's share menu.

#### Scenario: Image with a width
- **GIVEN** a note contains `![[map.png|200]]`
- **WHEN** the note is shown
- **THEN** the image is 200 pixels wide

#### Scenario: Notes that embed each other
- **GIVEN** `A.md` embeds `B.md` and `B.md` embeds `A.md`
- **WHEN** `A` is shown
- **THEN** the repeated embed is shown as a link, and the app keeps working

#### Scenario: File not on the phone yet
- **GIVEN** the vault is still downloading
- **WHEN** a note embeds a photo that has not arrived
- **THEN** a placeholder with the file's name is shown, and replaced by the photo when it arrives

### Requirement: Edit a note
The user SHALL be able to edit a note as Markdown text, with buttons above the keyboard for headings,
bold, italic, lists, tasks, links, indentation and undo. The line being written SHALL stay visible
above the keyboard.

#### Scenario: Add a task
- **WHEN** the user taps the task button on an empty line and types "Call Anna"
- **THEN** the note contains the line `- [ ] Call Anna`, shown as a checkbox in the reading view

### Requirement: An edit changes only what was typed
Saving SHALL keep everything the user did not change exactly as it was, including line endings and the
file's encoding mark. A file that is not valid UTF-8 text SHALL open read-only.

#### Scenario: Windows line endings
- **GIVEN** a note with Windows line endings
- **WHEN** the user changes one word and the note is uploaded
- **THEN** the uploaded file differs from the previous one only in that word

#### Scenario: Opened and closed
- **WHEN** the user opens the editor and closes it without typing
- **THEN** nothing is uploaded

### Requirement: Tick tasks while reading
Tapping a checkbox in the reading view SHALL change that task in the note, and nothing else.

#### Scenario: Tick a task
- **GIVEN** a note with the tasks `- [ ] Milk` and `- [ ] Bread`
- **WHEN** the user taps the checkbox of "Bread"
- **THEN** the note contains `- [x] Bread`, and `- [ ] Milk` is unchanged

### Requirement: Create a note
The user SHALL be able to create a note in any folder of a vault. The app SHALL refuse a name that
already exists there, ignoring upper and lower case, or that Windows, macOS or Obsidian cannot use,
and SHALL say why.

#### Scenario: Name not allowed
- **WHEN** the user names a note `Costs: 2027`
- **THEN** the app says that `:` cannot be used, and nothing is created

#### Scenario: Created offline
- **GIVEN** the phone is offline
- **WHEN** the user creates `Ideas` in `Work`
- **THEN** the note can be written at once, and is uploaded as `Work/Ideas.md` when the connection returns

### Requirement: Delete a note
The user SHALL be able to delete a note after a confirmation that names it and says that Dropbox keeps
deleted files for a while. The app SHALL NOT offer to delete folders or vaults in Dropbox.

#### Scenario: Delete
- **WHEN** the user confirms the deletion of `Old draft`
- **THEN** it leaves the vault, is deleted in Dropbox at the next sync, and can be restored from Dropbox's deleted files

### Requirement: Unsupported content stays readable
Content the app cannot draw (Mermaid diagrams, Dataview queries, plugin blocks) SHALL be shown as its
source text. Canvas and Bases files SHALL be listed as files. None of it SHALL be changed.

#### Scenario: Mermaid diagram
- **GIVEN** a note contains a `mermaid` code block
- **WHEN** the note is shown
- **THEN** the block's text is shown as code, labelled "mermaid"
