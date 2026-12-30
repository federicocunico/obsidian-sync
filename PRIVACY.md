# Privacy policy — Obsidian Manager

Obsidian Manager is an unofficial app, not affiliated with Obsidian. The desktop app syncs your
Obsidian vaults between your computer and cloud storage accounts that you connect
(Dropbox, Microsoft OneDrive, Google Drive, MEGA). The phone web app does the same between your
phone and Dropbox.

**What the app accesses.** Only the files inside the folder it uses for vaults in each connected
account (by default `/Obsidian`, or another folder you choose), and the local folders of the
vaults you open. When you choose another folder, it lists folder names so that you can pick one. It
never reads, changes or deletes anything else in your cloud storage.

**Where your data goes.** Files travel directly between your computer or phone and your cloud
provider. Nothing passes through servers run by the authors of this app; there are none. The phone
web app is a static site hosted by Vercel: Vercel serves the app's own files and, like any web host,
sees the network address of who downloads them. Your notes, their names and your login are never sent
to it. An image that a note links to on another website is loaded from that website.

**What is stored, and where.** Login tokens (and, for MEGA, your email and password) are stored
only on your computer, in the app's configuration folder, readable only by your user account.
They are never sent anywhere except to the provider they belong to, and never written to logs.
Sync logs stay on your computer. The phone web app keeps your Dropbox login and a copy of the vaults
you add in the browser's storage on the phone, until you log out or remove the app.

**What is collected.** Nothing. The apps have no analytics, telemetry or crash reporting. The only
other network request the desktop app makes is a daily check of this project's public GitHub Releases
page to tell you when a new version exists. The phone web app checks its own site for a new version.

**Removing access.** Disconnect the account in the desktop app or log out in the phone app, and revoke
the app's access from your provider's security settings (Dropbox: Settings → Connected apps; Microsoft: account.microsoft.com
→ Privacy → Apps and services; Google: myaccount.google.com → Security → Third-party access).

**Contact.** Open an issue at https://github.com/federicocunico/obsidian-sync/issues.

Last updated: 2026-12-30.
