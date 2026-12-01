# Proposal

## Why

v0.1.0 syncs exactly one vault with one account, and its most prominent provider (Google Drive) requires every user to create their own OAuth client, which is too hard for users with few technical skills. Users keep vaults on different clouds and want a single, unofficial companion app that connects an account with a browser login, shows the vaults stored there, opens any of them in Obsidian and keeps them synced, without any setup.

## What Changes

- **Rename to "Obsidian Manager"**, marked everywhere as "Unofficial — not affiliated with Obsidian", with its own logo, a new bundle identifier and an automatic one-time import of the v0.1.0 configuration. **BREAKING** for the app's config and log locations (handled by the import).
- **Zero-setup browser login for Dropbox and OneDrive.** The app ships the project's public application IDs (no client secret) and uses OAuth with PKCE and a loopback redirect. Dropbox uses full-Dropbox access; OneDrive is limited to personal Microsoft accounts.
- **Google Drive becomes an "advanced" provider** (unchanged behaviour: the user's own OAuth client with the `drive.file` scope, guided setup).
- **MEGA is added as an "experimental" provider**, using email and password, with an explicit warning that two-step verification prevents unattended sync.
- **Vault root folder per account:** each account has a remote root (default `/Obsidian`, changeable, created automatically). Every subfolder of the root is a candidate vault, and the app never touches anything outside it.
- **Vault browser:** lists the folders and files under the root, recognises vaults (folders containing `.obsidian/`), and offers "Open", "New vault" and "Create vault here". Files dropped onto a vault are copied into its local folder and uploaded by the sync.
- **Multiple vaults across multiple accounts:** each opened vault has its own local folder, filters, baseline and sync state. All vaults share one sync queue (one rclone process at a time). **BREAKING** for the single-vault configuration model (migrated automatically).
- **Launch, tray and onboarding follow the multi-vault model:** the first run becomes "connect an account → pick or create a vault"; the tray and status window show every vault; periodic and final syncs cover all opened vaults.
- Large files keep working through rclone's chunked uploads, up to each provider's limit (about 2 TiB on Dropbox, 250 GB on OneDrive).

## Capabilities

### New Capabilities
- `vault-library`: the set of vaults the user has opened. Covers each vault's remote location, local folder, per-vault settings and sync state, adding and removing vaults, and the shared sync queue across vaults.
- `vault-browser`: browsing an account's vault root. Covers listing folders and files, recognising vaults, opening or creating a vault, changing the root, and copying dropped files into a vault.
- `app-identity`: the product name and unofficial disclaimer, the app identifier, and migration of a v0.1.0 installation to the new configuration.

### Modified Capabilities
These capabilities are introduced by the change `obsidian-gdrive-launcher`, which must be archived before this one.
- `remote-accounts`: supported providers (adds OneDrive personal and MEGA; Google Drive becomes advanced), zero-setup Dropbox and OneDrive login with public application IDs, the vault root folder per account, and replacing "single active binding" with per-vault binding.
- `onboarding`: the first-run flow becomes connecting an account and then picking, creating or importing a vault, instead of configuring one vault folder.
- `sync-engine`: per-vault baselines, workdirs, filters and pause states, and one queue for all vaults.
- `obsidian-launcher`: opening a chosen vault, periodic sync of all opened vaults while Obsidian runs, and a final sync of each when it exits.
- `tray-ui`: the tray and status window show every vault and its state, and Settings manage accounts and vaults.

## Impact

- **Code:**
  - Rust backend: the config model becomes a list of accounts and a list of vaults, with a migration from v0.1.0. Also affected: the profile kinds and the rclone.conf writer, the OAuth login (PKCE for Dropbox and OneDrive), the coordinator (jobs carry a vault id), the scheduler and Obsidian launch (all vaults), the tray, and the IPC commands.
  - Frontend: new accounts, vault-browser and vault screens, replacing the single-vault wizard.
- **External setup by the maintainer (one-time, free):**
  - register a Dropbox app (scoped, Full Dropbox, redirect `http://localhost:53682/`) and request production approval at 50 users;
  - register a Microsoft Entra app ("Personal Microsoft accounts only", public client, redirect `http://localhost`);
  - publish a short privacy policy, which Dropbox requires.
- **Dependencies:** rclone's onedrive and mega backends (already bundled). The login may need to run the PKCE flow in the app itself and hand the token to rclone, if rclone v1.76 cannot use a secret-less app (verified by a spike).
- **Distribution:** new product name, icon and bundle identifier. The in-app update banner of v0.1.0 points users to the renamed installer.
- **Out of scope:** OneDrive work/school accounts, Dropbox "App folder" access, a general remote file manager (rename, delete or move files outside the sync), mobile, Linux.
