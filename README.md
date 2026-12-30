# Obsidian Manager

**Unofficial — not affiliated with Obsidian.** Obsidian Manager is an independent, open-source
companion app for [Obsidian](https://obsidian.md). Obsidian is a trademark of Dynalist Inc.

Keep your Obsidian vaults in **your own cloud** (Dropbox, OneDrive, Google Drive or MEGA) and
open them in Obsidian, always in sync. For **Windows 10/11** and **Macs with Apple Silicon**
(M1 and later). Vaults kept in Dropbox also open [on your phone](#on-your-phone), without
Obsidian.

![The vault library: your vaults in groups, each with its sync state](docs/screenshots/library-grid.png)

- [Install](#install)
- [How it works](#how-it-works)
- [Everyday use](#everyday-use)
- [On your phone](#on-your-phone)
- [Accounts](#accounts)
- [Privacy](#privacy)
- [Troubleshooting](#troubleshooting)
- [For developers](#for-developers)

## Install

Download the installer for your computer from the
[latest release](https://github.com/federicocunico/obsidian-sync/releases/latest):

| Your computer | File |
|---|---|
| Windows 10/11 | `…_x64-setup.exe` (or `…_x64_en-US.msi`) |
| Mac with Apple Silicon (M1 and later) | `…_aarch64.dmg` |

There is no version for Intel Macs.

The installers are not signed, so your computer warns you the first time:

- **Windows:** run the installer. If "Windows protected your PC" appears, click **More info**
  → **Run anyway**.
- **Mac:** open the `.dmg` and drag **Obsidian Manager** to **Applications**. If macOS says the
  app "is damaged" or "from an unidentified developer", open **Terminal**, paste this line and
  press Enter (again after each update):

  ```bash
  xattr -cr "/Applications/Obsidian Manager.app"
  ```

The app then lives next to the clock: in the Windows notification area (click `^` if you don't
see it) or in the Mac menu bar.

## How it works

**1. Connect your cloud account.** Click Dropbox or OneDrive and log in in your browser. Your
password is never typed into the app.

![Welcome screen with Dropbox and OneDrive](docs/screenshots/welcome.png)

**2. Pick a vault.** The app shows your vault folder in the cloud (`/Obsidian` by default).
Open an existing vault, create a new one, or turn a folder into a vault.

![The vault folder in Dropbox, with vaults and plain folders](docs/screenshots/browser.png)

**3. Open it in Obsidian.** The vault is copied to your computer (`Documents/Obsidian/<vault
name>` by default) and Obsidian opens it.

**4. That's it: it stays in sync.** The app syncs before Obsidian opens, every few minutes
while you work (5 by default), a few seconds after you close Obsidian, and every few minutes
while Obsidian is closed. Your other vaults keep syncing in the background.

**Tip:** pin Obsidian Manager to your taskbar or Dock and use it instead of the Obsidian
shortcut. It syncs your last vault, then opens Obsidian on it.

## Everyday use

### Your vault library

Click the app's icon next to the clock, then **Open Obsidian Manager**.

- **Grid or list:** switch with the buttons above the vaults. Sort by name, date added, last
  sync or account.
- **Groups:** click **+ New group** to sort vaults into groups such as "Work" or "Home". Move a
  vault with its **⋯** menu (**Move to group**) or by dragging its **⠿** handle onto a group.
  Groups only change how the library looks: your files are not moved.
- **Each vault** shows its state: *Synced*, *Syncing…*, *conflicts* or *Needs attention*.

![The library as a list, in groups](docs/screenshots/library-list.png)

The icon next to the clock gives you the same at a glance: each vault's state, **Open in
Obsidian**, **Sync now**, **Sync all**, **Logs** and **Quit**.

### A vault's page

Open a vault's **⋯** menu → **Settings** (or **Review** when it needs attention) to see its last
sync and change its settings: how often it syncs while
Obsidian is open and while it is closed, files you don't want synced, and where it is on your
computer.

![A vault's page: last sync, conflicts and settings](docs/screenshots/vault.png)

Not synced, ever: Obsidian's window layout (`.obsidian/workspace.json`,
`workspace-mobile.json`), the vault's `.trash/` folder, `.DS_Store` and `Thumbs.db`.

### Adding files

Drag files and folders from your computer onto a vault in the library to copy them in. They
upload with the next sync, up to your provider's size limit (Dropbox 2 TB, OneDrive 250 GB,
Google Drive 5 TB, MEGA no limit). A folder keeps its content and subfolders, so a note and its
`assets` folder of images arrive together. Nothing is ever overwritten: a folder that already
exists in the vault receives the new files, and a file whose name is taken is kept as
`name (2).ext`. The whole drop is checked first: if one file is too large or cannot be read,
nothing is copied and the message names that file. Links inside a folder are not copied.

### Deleting a vault

Open the vault's **⋯** menu → **Delete vault…** and choose:

- **Remove from library only:** stops syncing. Your files stay on your computer and in the
  cloud.
- **Also delete it from this computer:** moves the local folder to the Recycle Bin (Mac:
  Trash).
- **Delete everywhere:** also moves the cloud folder to your provider's deleted files, where
  you can restore it for a while. Other computers syncing this vault lose it at their next
  sync.

To delete files you must type the vault's name. The app refuses while the vault is open in
Obsidian.

![The delete dialog, asking to type the vault's name](docs/screenshots/delete.png)

### Light or dark

**Settings → Appearance:** **System** (follows your computer), **Light** or **Dark**.

![The library in the dark theme](docs/screenshots/library-dark.png)

### When the same note changes on two computers

Nothing is overwritten. Both versions are kept, as `note.conflict1.md` and
`note.conflict2.md`. Open both in Obsidian, keep what you want, and delete the extra copy.

### Safety stop

If more than half of a vault's files disappear at once (for example, a folder deleted by
mistake), that vault stops syncing and nothing is deleted in the cloud. Its card says **Needs
attention**: click **Review** to restore the files or confirm the deletion. Your other vaults
keep syncing.

### Updates

The app checks for a new version at start and once a day, and downloads it in the background.
The download is checked against the fingerprint (SHA-256) published with the release; a file
that does not match is deleted and never run. When it is ready, a banner says **Version X is
ready** and you get one notification. Nothing is installed without you:

- Click **Restart to update**. The app first finishes a running sync ("Finishing sync…"), then
  installs the new version. Your settings, accounts and vaults are kept.
  - **Windows:** the installer runs on its own and starts the app again. If you installed the
    `.msi`, Windows asks for permission first.
  - **Mac:** the new `.dmg` opens: drag **Obsidian Manager** to **Applications** and replace the
    old one, then start it.
- **Later** hides the banner until the next start. **Release notes** opens what changed.
- To download only when you choose, open **Settings → Updates** and turn off **Download
  updates automatically**: the banner then has a **Download** button. **Check for updates**
  checks now.

### Quitting

Use **Quit** from the icon next to the clock. If Obsidian is open, the app syncs it one last
time first (up to a minute: "Finishing sync…"). Closing the window only hides it.

## On your phone

The phone app reads and edits the notes of your vaults on **iPhone and iPad (iOS 17 or later)** and
**Android**. Obsidian does not have to be installed. It works with **Dropbox** only: a vault kept in
OneDrive, Google Drive or MEGA does not open there.

It is a web app that you add to the Home Screen:

- **iPhone and iPad:** open **https://obsidian-manager-kappa.vercel.app** in Safari, tap **Share**, then **Add to Home Screen**. Open
  Obsidian Manager from the Home Screen: the login appears only there, because Safari may delete
  what a website stores.
- **Android:** open the same address in Chrome, and tap **Install the app**.

Then:

1. Tap **Connect Dropbox** and log in. If the phone does not come back to the app after the login,
   use **Log in with a code**: Dropbox shows a code that you paste in the app.
2. Tap **Add a vault** and choose one. The app shows how many files it has and how large it is, then
   downloads all of it, attachments included. Notes come first. Keep the app open during the first
   download: it stops when you leave the app, and continues when you return.

From then on the vault opens without a connection too. The app shows links between notes, images,
audio, video, PDFs, tables, tasks, callouts, math and properties. It does not run Obsidian plugins,
and shows no canvas, Bases or graph.

- **Editing:** open a note and tap **Edit**. What you type is saved on the phone at once and
  uploaded within seconds. Without a connection the note says *Not uploaded yet*, and is uploaded the
  next time the app is open and online.
- **When it syncs:** when you open the app, after each edit, and every minute while it is open. A
  phone does not let a web app sync in the background, so open the app before you go offline.
- **When a note changed in two places:** both versions are kept, as on the computer. The phone's
  version becomes `note.conflict1.md`. The app shows the differences and lets you choose, and the
  computer lists the conflict too.
- **Do not edit the same note on the phone and on a computer in the same moments.** A computer that
  is syncing exactly while the phone uploads can overwrite the phone's version. Dropbox keeps it: on
  dropbox.com open the file's **Version history**.
- **Removing the app** from the phone deletes its copy of the notes, and any edit not uploaded yet.
  Check in **Sync** that nothing is waiting.
- **If you lose the phone:** on dropbox.com open **Settings → Connected apps** and disconnect
  Obsidian Manager. The phone can no longer read or change your Dropbox, but the notes already on it
  stay there, protected by the phone's lock. Your computers must log in again too.

## Accounts

You can connect several accounts and open several vaults from each. The app checks every
account before using it, and only ever looks inside its vault folder (`/Obsidian` by default,
**Change vault folder…** to pick another), never the rest of your cloud.

**Dropbox and OneDrive (recommended):** click, log in in your browser, allow access. Nothing
else to set up. OneDrive works with personal Microsoft accounts (Outlook, Hotmail, Live,
Microsoft 365 Personal or Family), not work or school accounts.

<details>
<summary><b>Google Drive</b> (advanced: about 10 minutes, once)</summary>

Google login uses **your own** Google "OAuth client": nothing is shared between users and no
secret is built into the app. You create it once, free, then log in with your browser.

1. Open [Google Cloud Console](https://console.cloud.google.com/) with your Google account and
   create a project (any name, e.g. `obsidian-manager`).
2. **APIs & Services → Library**: enable **Google Drive API**.
3. **Google Auth Platform → Branding** (OAuth consent screen): app name, your email as support
   and developer contact. Audience: **External**.
4. **Google Auth Platform → Data access**: add only the scope
   `https://www.googleapis.com/auth/drive.file`. It is a non-sensitive scope, so Google requires
   no verification.
5. **Google Auth Platform → Audience**: click **Publish app** so the status is **In
   production**. Do not leave it in *Testing*: in Testing, Google ends the login after 7 days.
6. **Google Auth Platform → Clients → Create client**, type **Desktop app**. Copy the **client
   ID** and **client secret**.

Then in the app: **Accounts → Connect an account → More providers → Google Drive → Set up**,
paste the client ID and secret, and click **Log in with browser**.

The app can see **only the files it created itself**, never the rest of your Drive. So a vault
uploaded to Drive by another tool (e.g. Google Drive for desktop) is not visible: keep it in a
local folder and create a new vault from it, or use Dropbox or OneDrive. Log in with the same
Google account on every computer.

</details>

<details>
<summary><b>Google Drive with a Service Account and a Shared Drive</b> (Google Workspace teams)</summary>

Service accounts created after 15 April 2025 have no storage of their own: they cannot save
files into a personal "My Drive", even one shared with them. Use them only with a **Shared
Drive**:

1. In Google Cloud Console: create a project, enable the **Google Drive API**, create a
   **Service Account**, and under **Keys → Add key → JSON** download its key.
2. In Google Drive create a **Shared Drive** (Workspace accounts only) and a folder in it for
   your vaults.
3. Share the Shared Drive (or the folder) with the Service Account's email
   (`…@….iam.gserviceaccount.com`) as **Content manager**.
4. In the app open **Google Drive → Set up → Use a Service Account key**, pick the JSON key and
   paste the folder link (`https://drive.google.com/drive/folders/<id>`) or ID. That folder
   becomes the account's vault folder.

The key is copied into the app's settings folder, readable only by you, so you can delete the
downloaded file.

</details>

<details>
<summary><b>MEGA</b> (experimental)</summary>

Enter your MEGA email and password. The password is stored only on your computer, in a file
readable only by you, and never written to logs. **An account with two-step verification cannot
sync in the background:** turn two-step verification off for that account, or use Dropbox or
OneDrive.

</details>

An account that vaults still use cannot be disconnected: the app tells you which vaults.

## Privacy

Obsidian Manager collects no data. Your logins stay on your computer, and your files go
straight from your computer or phone to your cloud provider. See [PRIVACY.md](PRIVACY.md).

## Troubleshooting

- **A vault says "Needs attention":** click **Review**. Depending on the cause, the vault's page
  offers *Try again*, *Preview resync*, *Restore*, *Confirm deletions* or *Log in again*. Only that vault is
  paused.
- **"1 file not synced":** one file could not be synced, for example because another program keeps
  it locked. Everything else goes on syncing. The vault's page lists the file and the reason under
  *File warnings*. It syncs by itself once it can be read, or after you rename it if your cloud
  provider refuses its name.
- **"Could not sync …" or "The sync baseline is missing or out of date":** a sync stopped half
  way and the automatic attempts that followed failed too. The app tries again every hour and when
  it starts; **Try again** does it now. It runs a normal sync, which keeps both versions of a note
  changed on both sides. Use **Preview resync** only if that does not help: a resync keeps just the
  newer copy of files that differ, and a file deleted on one side only may come back.
- **Word, Excel or PowerPoint files in a vault:** the temporary `~$…` file that Office keeps next
  to an open document is never synced.
- **A new vault does not open in Obsidian:** Obsidian only opens folders it already knows. When
  Obsidian is closed the app adds the vault to Obsidian's list for you (the previous list is
  kept as `obsidian.json.bak`). When Obsidian is running, quit it and
  choose **Open in Obsidian** again, or in Obsidian choose **Open folder as vault** and pick the
  same folder.
- **Warnings about file names:** names with `: * ? " < > |`, trailing dots or spaces, names
  Windows reserves (`CON`, `NUL`, …) or names that differ only in upper/lower case are listed in
  the vault's warnings. They still sync, but you may want to rename them.
- **Duplicate names on Google Drive:** Drive allows two files with the same name in one folder,
  which the sync cannot handle. Clean them up with rclone, for example
  `rclone dedupe --dedupe-mode interactive <remote>:<folder>`. The app never removes
  duplicates on its own.
- **Login fails because port 53682 is in use:** close other logins (or rclone) and try again.
- **Dropbox says "This app has reached its user limit":** the Dropbox app behind this build does
  not accept more users yet. Tell whoever gave you the app; the fix is on their side (see
  *Dropbox app setup* under "For developers"), and nothing needs reinstalling.
- **On the phone, Dropbox shows "Invalid redirect_uri":** use **Log in with a code**.
- **Logs:** **Activity & logs** in the app, or the folders below.

<details>
<summary>Where things are stored</summary>

- **Settings, accounts, keys:** Mac
  `~/Library/Application Support/io.github.federicocunico.obsidian-manager/`, Windows
  `%APPDATA%\io.github.federicocunico.obsidian-manager\`
- **Sync state of each vault:** same folder, under `vaults/`
- **Logs:** Mac `~/Library/Logs/io.github.federicocunico.obsidian-manager/`, Windows
  `%LOCALAPPDATA%\io.github.federicocunico.obsidian-manager\logs\`

The app uses its own rclone settings and never reads or changes yours. Tokens, keys and
passwords are never written to logs.

</details>

<details>
<summary>Upgrading from Obsidian GDrive Launcher 0.1</summary>

Version 0.2 is the same project under a new name. On its first start, Obsidian Manager imports
the 0.1 settings: your account, your vault (as the first vault of the library), its sync
interval, exclusions and sync state. The next sync continues where 0.1 left off, without a
resync. The old files are only read, never changed. Once Obsidian Manager works, you can
uninstall Obsidian GDrive Launcher.

</details>

---

## For developers

### Setup

Prerequisites: [Rust](https://rustup.rs) (stable, ≥ 1.85), Node.js 22, and the
[Tauri v2 system prerequisites](https://v2.tauri.app/start/prerequisites/) for your OS. On
Windows run `make` from Git Bash.

The `Makefile` wraps everything; `make help` lists the targets:

| Target | What it does |
|---|---|
| `make dev` | Run the app with hot reload |
| `make build` | Release build for this machine, no installer |
| `make installer` | `.dmg` (macOS) or `.exe`/`.msi` (Windows) into `installers/` (git-ignored, emptied first), then deletes the Rust build outputs in `src-tauri/target` (several GB; `KEEP_TARGET=1` keeps them) |
| `make check` | The CI checks |
| `make dev-mobile` | Run the phone web app at `http://localhost:1421` |
| `make deploy-mobile` | Check the phone web app and publish it to Vercel |
| `make screenshots` | Regenerate the README screenshots |
| `make ci-status`, `ci-watch`, `ci-logs`, `release-status` | GitHub runs and releases |
| `make release VERSION=X.Y.Z` | Tag and push a release |

Local builds take the app version from the latest `vX.Y.Z` tag, not from the manifests;
override with `APP_VERSION=…`.

By hand, the same steps are:

```bash
npm ci
node scripts/fetch-rclone.mjs
npm run tauri dev
```

`fetch-rclone.mjs` downloads the rclone version pinned in `rclone.version` for your machine,
verifies it against the official `SHA256SUMS` and installs it as
`src-tauri/binaries/rclone-<triple>` (git-ignored). Pass `--target <triple>` for another target.
Without `ONEDRIVE_CLIENT_ID` in the build environment, OneDrive is not offered.

### Checks and tests

`make check` is exactly what CI runs (`.github/workflows/test.yml`; keep the two equal):

```bash
npm run build
(cd src-tauri && cargo fmt --check && cargo clippy --all-targets --features integration -- -D warnings && cargo test --features integration)
npm run build:mobile
npm run typecheck && npm run lint && npm test
```

- `--features integration` runs real local-to-local `rclone bisync` scenarios: conflicts,
  safety stop, resync, interrupted runs, two vaults on one remote, the vault browser, dropped
  files, vault deletion and the import from 0.1.
- Classifier tests use rclone output captured from the pinned version in
  `src-tauri/tests/fixtures/rclone/`.
- `src/contrast.test.ts` checks WCAG contrast of both themes and that every color of both apps is a
  token of `src/tokens.css`.
- The phone app's sync is tested against a simulated Dropbox (`mobile/src/demo/fakedropbox.ts`),
  including 500 random histories of two devices in which no text may be lost.
- End-to-end without a cloud account: in debug builds, `OM_E2E_REMOTE_ROOT=<folder>` turns every
  account into an rclone alias onto that local folder.

### Demo mode and screenshots

`npm run dev` and open `http://localhost:1420/?demo` to run the UI in a normal browser with
fictional data and no backend (`src/demo/`, mocked Tauri IPC). It exists only in the dev server:
the production build drops it, and a test checks `dist/` for it. Query options: `theme=light|dark`,
`layout=list`, `shot=delete` (opens the delete dialog on a vault page).

`make screenshots` regenerates every image in `docs/screenshots/` from the demo with headless
Edge or Chrome (set `OM_BROWSER` to use another Chromium browser). Run it after a UI change that
shows in the README; the shot list is at the top of `scripts/screenshots.mjs`.

The phone app has its own demo: `make dev-mobile`, then `http://localhost:1421/?demo`
(`demo=welcome`, `demo=offline` and `demo=conflict` start in those states, `theme=light|dark`).

### Architecture

- **`src-tauri/src/`** (Rust backend)
  - `rclone/`: the bundled rclone sidecar, its arguments and output parsing;
  - `sync/`: the coordinator (one sync at a time, FIFO queue, per-vault pause) and run
    classification;
  - `accounts/`: profiles, browser logins and the step-by-step account check;
  - `obsidian/`: launching Obsidian, its vault registry, and the monitor that notices when
    Obsidian or one of its vaults closes (polls every 2 s);
  - `library.rs` (vault rules), `deletion.rs` (vault deletion), `tray.rs`, `update_check.rs`,
    `commands.rs` (IPC).
- **`src/`**: the TypeScript UI (no framework), `src/views/` per screen.
- **`mobile/src/`**: the phone web app, also TypeScript without a framework. `dropbox/` (login and
  API), `store/` (IndexedDB), `sync/`, `notes/` (Markdown, links, search), `ui/`, `sw/` (service
  worker: offline start and vault files).
- **`scripts/`**, **`.github/workflows/`**. The design and specs are in `openspec/`.

On the computer all syncing is done by `rclone bisync`; the desktop app never implements its own
sync algorithm. rclone cannot run in a browser, so the phone app follows Dropbox's change list and
uploads a note only if it still has the revision the edit started from; otherwise it saves a
conflict copy.

### Releases

Releases are built by `.github/workflows/release.yml` when a tag `v*` is pushed:

```bash
make release VERSION=0.3.0    # or: git tag v0.3.0 && git push origin v0.3.0
```

- The workflow writes the tag's version into `package.json`, `src-tauri/Cargo.toml` and
  `src-tauri/tauri.conf.json` before building (`scripts/stamp-version.mjs`), so the files in the
  repository need no bump.
- Tags must be `vX.Y.Z`, or `vX.Y.Z-N` for a pre-release (ignored by the in-app updates);
  other tags fail before anything is built.
- It builds the Windows (`.msi`, `.exe`) and macOS Apple Silicon (`.dmg`) installers into a draft
  release and publishes it when the Windows build succeeded and the macOS build either succeeded
  or never got a runner. GitHub's Apple Silicon runners are often unavailable: the release then
  goes out without the `.dmg`, with a note (cut the next release to ship one). A macOS build
  that ran and failed blocks the release. The macOS build runs in **Release macOS**, which the
  release workflow starts and waits for.
- Before publishing, it adds a `<installer>.sha256` file for every installer; the app downloads
  an update only when its checksum matches. A release where an installer lacks its `.sha256`
  stays a draft.
- In CI the macOS tests are in the best-effort **CI macOS** workflow (cancelled, not failed,
  when no runner shows up within 10 minutes). **CI** runs the Windows tests and waits for CI
  macOS: it fails only when the macOS tests ran and failed.
- **CI macOS** and **Release macOS** are started by `github-actions[bot]`, so a run cancelled for
  lack of a runner sends no email; a real macOS failure fails **CI** or **Release**, which do. A run is
  green only when the run's conclusion is success. Repository rules: [AGENTS.md](AGENTS.md).
- No repository secret is needed (only the automatic `GITHUB_TOKEN`): the app contains no OAuth
  secret and no update-signing key. Installed apps notice the new version within a day and
  download it in the background.

### Publishing the phone web app

The phone app is a static site on Vercel, at https://obsidian-manager-kappa.vercel.app. It has no server code, no secret and no
analytics. Pushes and tags do not publish it. With the [Vercel CLI](https://vercel.com/docs/cli)
logged in:

```bash
vercel link          # once: choose the project obsidian-manager
make deploy-mobile   # checks, builds and publishes
```

Phones download the new version in the background and offer an **Update** button. `vercel.json`
holds the security headers: the page may run only its own scripts and connect only to Dropbox.

To publish it at another address, add that address to the Dropbox app's redirect URIs (see below);
`VITE_DROPBOX_APP_KEY` builds it with another Dropbox app.

### App registrations (Dropbox and Microsoft)

Dropbox and OneDrive login use the project's own app registrations. They contain **no secret**:
the app uses OAuth with PKCE and a loopback redirect, and only the public app/client ID is
compiled in. The Dropbox app key is built in (`src-tauri/src/accounts/public_apps.rs`); the
release workflow can override it, and enables OneDrive, through **repository variables**
(Settings → Secrets and variables → Actions → **Variables**): `DROPBOX_APP_KEY` and
`ONEDRIVE_CLIENT_ID`. OneDrive is not offered while `ONEDRIVE_CLIENT_ID` is unset. To try a
registration locally: `DROPBOX_APP_KEY=… ONEDRIVE_CLIENT_ID=… npm run tauri dev`.

<details>
<summary>Dropbox app setup</summary>

1. Open [dropbox.com/developers/apps/create](https://www.dropbox.com/developers/apps/create).
2. **Scoped access**, access type **Full Dropbox**, name `Obsidian Manager` (the name cannot
   contain "Dropbox" and cannot be changed after production approval).
3. **Settings**: under **OAuth 2 → Redirect URIs** add exactly `http://localhost:53682/`, and for
   the phone app `https://obsidian-manager-kappa.vercel.app/` (with the final slash). If the page shows **Allow public clients (Implicit Grant & PKCE)**, set it to **Allow**.
4. **Permissions**: enable `files.metadata.read`, `files.metadata.write`, `files.content.read`,
   `files.content.write` and `account_info.read`, then **Submit**.
5. Copy the **App key** (not the secret) into `DROPBOX_APP_KEY` in `public_apps.rs` (or the
   repository variable of the same name). Check it with
   `OM_DROPBOX_PROBE_KEY=<app key> cargo test --test dropbox_probe` (no account needed).
6. **Settings → Development users**: click **Enable additional users**. A new app starts in
   *development* status and accepts only your own account; anyone else gets "This app has
   reached its user limit" on the Dropbox login page. After this step it accepts up to 500
   users.
7. When the dashboard shows about 40 linked users, click **Apply for production** (it asks for
   the privacy policy URL: this repository's `PRIVACY.md`): after 50 users Dropbox gives two
   weeks before it blocks new logins until approval.

</details>

<details>
<summary>Microsoft (OneDrive, personal accounts) app setup</summary>

Since June 2024 Microsoft registers apps only inside a directory (an Entra ID tenant); a
personal Microsoft account alone is not enough. If you have none, create a free Azure account at
[azure.microsoft.com/free](https://azure.microsoft.com/free) with your personal account: it
creates a "Default Directory". Microsoft may ask for a card to verify identity; registering an
app is free and does not need a paid subscription.

1. Open [App registrations](https://entra.microsoft.com/#view/Microsoft_AAD_RegisteredApps/ApplicationsListBlade)
   in the Microsoft Entra admin center (or the same page in the
   [Azure portal](https://portal.azure.com/#view/Microsoft_AAD_RegisteredApps/ApplicationsListBlade))
   → **New registration**.
2. Name `Obsidian Manager`; supported account types **Personal Microsoft accounts only**;
   redirect URI platform **Public client/native (mobile & desktop)** with
   `http://localhost:53682/` (exactly what the app sends).
3. Create **no** client secret. Leave **Authentication → Allow public client flows** at its
   default; if a login fails with `AADSTS7000218`, set it to **Yes**.
4. **API permissions → Add a permission → Microsoft Graph → Delegated**: `Files.ReadWrite`,
   `User.Read`, `offline_access`. No admin consent is needed: each user consents at login.
5. **Branding & properties**: privacy statement URL → this repository's `PRIVACY.md`.
6. Copy the **Application (client) ID** from **Overview** into the repository variable
   `ONEDRIVE_CLIENT_ID`.

</details>

Keep both developer accounts, and the Vercel account, protected with two-step verification: whoever
controls them can change the apps' redirect URIs or the phone app's code.

Why Google has no ready-made client: rclone's shared Google client is being retired during 2026,
and a client shared by all users would mean a secret built into the app.

### Bumping rclone

1. Change `rclone.version` and run `node scripts/fetch-rclone.mjs --force`.
2. Re-record the fixtures in `src-tauri/tests/fixtures/rclone/` with the new version (see the
   README there) and run the full test suite: log messages are not a stable API.
