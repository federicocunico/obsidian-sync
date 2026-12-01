# Design

## Context

v0.1.0 (change `obsidian-gdrive-launcher`, see its `design.md`) has a single vault and a single bound profile. Around them it has:
- one `state.json`, one bisync workdir and one `filters.txt`;
- a coordinator actor whose jobs carry no vault;
- profile kinds limited to Drive SA, Drive OAuth and Dropbox;
- OAuth done by `rclone authorize` with a client the user brings (Google) or rclone's own (Dropbox).

The sidecar runner keeps all its guarantees: engine lock, JSON-log parsing, redaction, classification, stall watchdog, removal of stale locks and termination. Motivation and scope are in `proposal.md`; behaviour is in `specs/`.

## Goals / Non-Goals

**Goals:**
- Every behaviour is per vault (state, baseline, filters, pause), while all rclone processes still go through one queue and one engine lock.
- The provider login is behind one small interface, so adding a provider means adding a login method plus an rclone section template.
- The v0.1 import keeps the bisync baseline, so upgrading never forces a resync.

**Non-Goals:**
- Parallel transfers across vaults: one rclone process at a time remains a hard rule.
- Watching files in real time: syncs still run on an interval and when Obsidian exits.
- Knowing which vault Obsidian has open: the app still watches only whether Obsidian is running.

## Decisions

### D1. Configuration model v2

`config.json`, `schema_version: 2`:

```
{ schema_version: 2,
  accounts: [ { id, label, kind, root_path, identity?, validated_at?, kind-specific non-secret fields } ],
  vaults:   [ { id, name, account_id, remote_path, local_path, interval_min, extra_excludes[] } ],
  last_used_vault?: id }
```

- `kind` is one of `dropbox`, `onedrive_personal`, `drive_oauth`, `drive_sa`, `mega`.
- Per-vault files:
  - `data/vaults/<vault_id>/state.json`: the v0.1 State, unchanged in shape;
  - `data/vaults/<vault_id>/bisync/`: the `--workdir`;
  - `config/filters/<vault_id>.txt`.
- The baseline fingerprint stays as before: hash of local path, account id, remote path and filters, now computed per vault.

*Alternative considered:* a single `state.json` holding a map. Rejected, because every state write would rewrite the state of every vault, and corruption would hit all of them.

### D2. Coordinator: jobs keyed by vault

- Each `Job` gains a `vault_id`, except `Validate`, `ListRemote` and `Login`, which are account jobs.
- The single `pending` slot becomes a map `vault_id → pending kind` (Final outranks Manual). A periodic job for a vault already queued or running is dropped. Interactive jobs stay FIFO.
- The pause gate reads the state of that vault only.
- The scheduler keeps one deadline per vault, from that vault's last run end and interval. On a tick it enqueues every overdue vault, in order of deadline.
- Final syncs on Obsidian exit are enqueued for every opened, non-paused vault, last used first.
- The engine lock and the stale-lock removal are unchanged. Removal now targets the workdir of the vault being run, which is safe because each vault has its own workdir.

### D3. Provider logins

All browser logins share one mechanism: a loopback listener on `127.0.0.1:53682`, the system browser, a 5-minute timeout and cancellation. The resulting token is written into the account's rclone section in rclone's token JSON format.

- **Dropbox.** The project's public app key is compiled in as a constant (it is not a secret). The app requests the scopes `files.metadata.read`, `files.metadata.write`, `files.content.read`, `files.content.write` and `account_info.read`, uses PKCE (S256) and `token_access_type=offline`, and accesses the full Dropbox.
- **OneDrive (personal).** The project's public client ID is compiled in. The app uses the `consumers` authority, PKCE, and the scopes `Files.ReadWrite offline_access User.Read`. A work or school account is refused by the `consumers` endpoint itself, and the app maps that error to the spec's message. After login, the app reads `GET /me/drive` to obtain `drive_id` and `drive_type=personal`, which rclone's onedrive section needs.
- **Google Drive (advanced).** Unchanged from v0.1: the user's own client, `drive.file`, and `rclone authorize` with the base64 blob.
- **MEGA (experimental).** The user enters email and password. The password is stored with `rclone obscure` in the user-only `rclone.conf` and is never logged. The optional 2FA code is passed only for the connection check.

**Spike S1/S2, partial result (no account needed):** the consent URLs that rclone v1.76 `authorize` generates for Dropbox and OneDrive, with a custom `client_id`, contain **no `code_challenge`**. rclone therefore does not use PKCE for these backends. It also requests broad scopes by default: OneDrive `Files.ReadWrite.All Sites.Read.All …`, Dropbox `sharing.write …`. A secret-less app cannot complete the code exchange through rclone, so **the app runs the PKCE flow itself** (the fallback below). Still to verify with real accounts: whether rclone's own refresh works with an empty secret during long runs.

Original plan, kept for reference — spike results decide one implementation detail:
- **S1/S2:** if rclone v1.76 can do the PKCE login and the refresh with an empty client secret for these app IDs, `rclone authorize` is reused.
- Otherwise the app runs the PKCE flow itself. It then refreshes the token under the engine lock before each run, when expiry is within 5 minutes, and writes it back. rclone never needs to refresh it within a run.

*Alternative considered:* rclone's built-in Dropbox and OneDrive clients. Rejected:
- the user would see "rclone" on the consent screen;
- the clients carry secrets;
- the project would depend on rclone's app registrations staying valid.

### D4. Vault root and the vault browser

- Listing a folder is `rclone lsjson <account>:<root>/<path> --max-depth 2 --dirs-only` for vault detection, plus `--max-depth 1` for files. Both are interactive jobs in the queue, so a running sync delays a listing; the UI shows a "Waiting for the current sync…" state.
- A folder is a vault when an entry `<folder>/.obsidian` exists in the depth-2 listing.
- The root is created with `rclone mkdir` on first listing.
- Every remote write the browser causes ("New vault", "Create vault here") is checked to lie under the root before it runs.

### D5. Opening, creating and removing vaults

- **Open:** pick and check the local folder, create the vault entry with `initialized=false`, preview, resync (`--resync-mode newer`, as in v0.1), mark initialized, open Obsidian.
- **New vault:** `mkdir <root>/<name>/.obsidian` remotely, create the local folder with `.obsidian/`, then follow the "Open" path. The preview shows that nothing needs transferring.
- **Remove:** delete the vault entry, its state, workdir and filters file. Files are never deleted, locally or remotely.

### D6. Dropping files into a vault

- The window's native drag-and-drop event delivers file paths.
- Rust copies each file into the local vault folder in 8 MiB chunks, reporting progress, then submits a Manual sync of that vault.
- On a name collision the copy is named `name (2).ext`.
- The provider limit is checked first, as a constant per kind: Dropbox 2 TiB, OneDrive 250 GB, Google Drive 5 TB, MEGA none.
- The sync itself uses rclone's resumable chunked uploads, which are rclone's defaults for each backend.

### D7. Launch and relaunch

- Boot runs the pre-launch sync of `last_used_vault`, opens Obsidian, then enqueues Manual syncs of the other opened vaults.
- A relaunch while resident shows the library if Obsidian is running; otherwise it behaves like boot.
- The pre-launch decision screen (Retry, Open anyway, Log, Recover) now names the vault.

### D8. App identity and import from v0.1

- `productName` becomes "Obsidian Manager" and the `identifier` becomes `io.github.federicocunico.obsidian-manager`, which gives new config, data and log directories.
- On first start without a v2 config, the app looks for the v0.1 directories (old identifier) and imports them:
  1. `config.json` v1: profiles become accounts, the bound profile's target becomes `root_path`, and the vault becomes the first library vault.
  2. `rclone.conf`, keeping section names `p_<id>` and the tokens.
  3. `credentials/` (Google own client, SA keys).
  4. `state.json` to `data/vaults/<id>/state.json`, and the bisync workdir to the vault's workdir.
  5. `filters.txt` together with its `.md5` sidecar, so that bisync's filter-change check passes.
- Listing file names depend only on the local and remote path strings, which stay the same. The import is a copy: the old files stay, so going back to v0.1 keeps working. A failed import changes nothing and falls back to the first-run flow, as the app-identity spec requires.

### D9. UI

Mockups (Artifact "Design" canvas, private to the maintainer): https://claude.ai/artifact/T7qJ2PUmgwsyH5EziMsxHn — welcome and connect account, library, vault browser, open vault, vault settings and recovery, tray menu, app icon.

The library, browser, connect-account, vault-settings and recovery screens follow mockups made with the Artifact "Design" type and approved before the UI tasks start. The frontend stays vanilla TS with the existing typed IPC layer. New commands:
- accounts: `list_accounts`, `connect_account`, `set_account_root`, `disconnect_account`;
- browser and vaults: `list_remote`, `open_vault`, `create_vault`, `remove_vault`, `update_vault`, `drop_files`;
- existing commands that act on one vault gain a `vault_id`.

### D10. Maintainer registrations

The project's public IDs live in one source file with a comment linking to the registration guide in the README.
- **Dropbox:** a scoped app with Full Dropbox access, redirect `http://localhost:53682/`, the scopes of D3, and the privacy policy URL.
- **Microsoft Entra:** "Personal Microsoft accounts only", platform "Mobile and desktop applications", redirect `http://localhost`, "Allow public client flows" enabled, and no secret.
- **Privacy policy:** `PRIVACY.md` in the repository, linked from the README and from both registrations.

## Risks / Trade-offs

- **[rclone cannot use a secret-less app for Dropbox or OneDrive]** → Spike S1/S2 first. The fallback is in-app PKCE with the app refreshing tokens under the engine lock (D3).
- **[A copied public app ID is used by a malicious program]** → Only loopback redirects are registered, so tokens can only reach the local machine. The maintainer's developer accounts use 2FA.
- **[Dropbox development status freezes new links at 50 users after two weeks]** → The README checklist tells the maintainer to apply for production when the dashboard shows about 40 users.
- **[The app's name is fixed once Dropbox approves production]** → The name is decided here: "Obsidian Manager".
- **[MEGA sessions are not persisted by rclone, so 2FA accounts cannot sync unattended]** → The "Experimental" label, the warning before connecting, and a mapped auth error. Spike S3 checks whether a session can be reused.
- **[MEGA is slow with large files and can retry uploads]** → Experimental label; the stall watchdog and transient classification still apply.
- **[Full Dropbox and OneDrive consent screens ask for access to all files]** → The UI explains that the app only touches the vault root, and the root guard of D4 enforces it.
- **[Many vaults make the queue long]** → One rclone process at a time is kept on purpose. Periodic ticks for vaults already queued are dropped, and the status window shows the queue.
- **[The import misses a file and forces a resync]** → Import tests with a recorded v0.1 directory, including the filters `.md5` and the bisync listings.

## Migration Plan

1. Ship Obsidian Manager v0.2.0 as a new product name in the same repository. The v0.1.0 update banner already points to this repository's latest release.
2. The first start imports v0.1 as in D8. The old app can be uninstalled; its directories are left in place.
3. Rollback: reinstall v0.1.0. Its directories were not modified.

## Open Questions

- Default local parent folder: `Documents/Obsidian` on both OSes, or `~/Obsidian` on macOS? This is a single constant and does not change the specs.
- Spike S4: whether a free Microsoft Entra tenant created from a personal account is enough to register the app. The result only changes the README instructions.
