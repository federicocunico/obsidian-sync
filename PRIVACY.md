# Privacy policy — Obsidian Manager

Obsidian Manager is an unofficial desktop app, not affiliated with Obsidian. It syncs your
Obsidian vaults between your computer and cloud storage accounts that you connect
(Dropbox, Microsoft OneDrive, Google Drive, MEGA).

**What the app accesses.** Only the files inside the folder it uses for vaults in each connected
account (by default `/Obsidian`, or another folder you choose), and the local folders of the
vaults you open. It never reads, changes or deletes anything else in your cloud storage.

**Where your data goes.** Files travel directly between your computer and your cloud provider.
Nothing passes through servers run by the authors of this app; there are none.

**What is stored, and where.** Login tokens (and, for MEGA, your email and password) are stored
only on your computer, in the app's configuration folder, readable only by your user account.
They are never sent anywhere except to the provider they belong to, and never written to logs.
Sync logs stay on your computer.

**What is collected.** Nothing. The app has no analytics, telemetry or crash reporting. The only
other network request it makes is a daily check of this project's public GitHub Releases page to
tell you when a new version exists.

**Removing access.** Disconnect the account in the app, and revoke the app's access from your
provider's security settings (Dropbox: Settings → Connected apps; Microsoft: account.microsoft.com
→ Privacy → Apps and services; Google: myaccount.google.com → Security → Third-party access).

**Contact.** Open an issue at https://github.com/federicocunico/obsidian-sync/issues.

Last updated: 2026-12-01.
