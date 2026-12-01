# Tasks

## 1. Spikes and registrations

- [ ] 1.1 Spike S1, Dropbox PKCE with a secret-less app. Register a test Dropbox app (scoped, Full Dropbox, redirect `http://localhost:53682/`) and log in to a real account through `rclone authorize dropbox` with a blob containing only `client_id`; if that fails, through an in-app PKCE prototype. Then run `rclone lsjson` and force a token refresh. Verify by recording in design.md which path works, including the refresh
  - Nota: app Dropbox reale registrata (key `f88wnrltis1mdpn`, integrata in `public_apps.rs`). Verificato senza account con `tests/dropbox_probe.rs` e con l'app su Xvfb: key riconosciuta, redirect `http://localhost:53682/` accettato, scambio del codice e refresh senza secret accettati (rispondono solo `invalid_grant` per codice o token finti). Mancano il login con un account reale e il refresh dopo ore.
  - Nota: parzialmente verificato — rclone v1.76 non usa PKCE per Dropbox/OneDrive (nessun `code_challenge` nell'URL di consenso), quindi login PKCE in-app (design D3). Richiede verifica manuale su macOS/Windows: registrazione app di test e login/refresh con un account Dropbox reale.
- [ ] 1.2 Spike S2, OneDrive personal as a public client. Register an Entra app ("Personal Microsoft accounts only", public client flows on, redirect `http://localhost`) and do the same login and refresh as 1.1 with `consumers`, scopes `Files.ReadWrite offline_access User.Read`, and `drive_id` from `/me/drive`. Verify a work account is refused, and record the outcome and S4 (whether a free tenant is enough) in design.md
  - Nota: OneDrive resta implementato ma non viene offerto finché `ONEDRIVE_CLIENT_ID` non è impostato; per ora l'utente non lo userà.
  - Nota: richiede verifica manuale su macOS/Windows — registrazione Entra e login con un account Microsoft personale reale.
- [ ] 1.3 Spike S3, MEGA with and without 2FA. With rclone v1.76, check whether a login with a 2FA code keeps working for later runs. Verify by recording whether unattended sync is possible, and the exact rclone error to map
  - Nota: richiede verifica manuale su macOS/Windows — serve un account MEGA reale (con e senza 2FA).
- [ ] 1.4 Add `PRIVACY.md` (no data collected; tokens and passwords stay on the user's computer; files go directly to the provider) and the README "Maintainers → App registrations" guide for Dropbox and Microsoft. Verify the guide reproduces the registrations of 1.1 and 1.2

## 2. Configuration model v2 and import from v0.1

- [x] 2.1 Implement config schema v2 (accounts, vaults, last used vault), per-vault state, workdir and filters paths, and the per-vault fingerprint (design D1). Verify unit tests for round-trip, vault path checks (refuse duplicates and nesting), and that the fingerprint changes per vault input
- [x] 2.2 Implement the v0.1 import (design D8: config, rclone.conf sections, credentials, state, bisync workdir, filters with `.md5`). Verify the tests: a recorded v0.1 directory imports, the next bisync runs without resync, a corrupt old config imports nothing and starts the first-run flow, and the old files are unchanged
- [x] 2.3 Rename to "Obsidian Manager" (productName, new identifier, window titles, README) and add the unofficial notice to About, first run and README. Verify with a debug bundle that the new name and data directories are used and the notice is visible
  - Nota: verificato con la build debug su Xvfb: nome "Obsidian Manager", dati in `io.github.federicocunico.obsidian-manager`, avviso "Unofficial" visibile nel benvenuto, nella sidebar e in Settings. L'intestazione del file filtri resta quella della v0.1, altrimenti i vault importati richiederebbero un resync.

## 3. Per-vault coordinator and sync engine

- [x] 3.1 Add `vault_id` to jobs, the per-vault pending map, per-vault pause gating, and account jobs for listing and validation (design D2). Verify with coordinator tests: two vaults due together never overlap, a double "Sync now" on one vault yields one extra run, and a paused vault does not block another
- [x] 3.2 Per-vault scheduler and final syncs for all opened vaults on Obsidian exit. Verify scheduler tests with the injectable clock for two vaults with different intervals, and the final-sync ordering (last used first)
- [x] 3.3 Executor per vault: each vault's workdir, filters and stale-lock removal. Verify the local-to-local integration tests for two vaults on one remote: a resync of one leaves the other's next run without resync, and a safety stop pauses only one
- [x] 3.4 Report files over the provider limit without failing the run. Verify with a fixture or integration test using a limit constant lowered for the test

## 4. Accounts and logins

- [x] 4.1 Provider kinds `dropbox`, `onedrive_personal`, `drive_oauth`, `drive_sa`, `mega` with their rclone section templates and vault root (default `/Obsidian`, created on first listing). Verify unit tests for each rendered section and that `rclone config dump` parses it
- [ ] 4.2 Dropbox login with the project's public app key, using the mechanism chosen in 1.1 and the scopes of design D3. Verify unit tests for the authorize URL (PKCE, scopes, loopback, no secret) and the token file; then do a manual login with a real Dropbox account (requires manual verification on macOS/Windows)
  - Nota: login PKCE in-app implementato (`accounts/pkce.rs`: URL con S256, scope, `token_access_type=offline`, loopback, nessun secret; token in formato rclone; refresh dell'app prima dei job) con test unitari. Il login reale richiede verifica manuale su macOS/Windows.
- [ ] 4.3 OneDrive personal login with the project's public client ID, `consumers`, and `drive_id` lookup. Verify unit tests for the URL and section, the mapping of the work-account refusal, and a manual login with a personal account (requires manual verification on macOS/Windows)
  - Nota: login PKCE `consumers`, lookup `drive_id` da `/me/drive` (rifiuto se non `personal`) e mappatura del rifiuto degli account di lavoro implementati con test unitari. Il login reale con un account personale richiede verifica manuale su macOS/Windows.
- [x] 4.4 MEGA experimental account: warning, email/password stored obscured and user-only, and the 2FA auth error mapped from 1.3. Verify redaction tests (password never in logs) and the classifier fixture
  - Nota: l'errore 2FA è mappato su una fixture sintetica (testo di go-mega "Multi-factor authentication required"); il testo esatto di rclone resta da confermare con lo spike 1.3 (account reale).
- [x] 4.5 Account validation against the vault root, disconnect refused while vaults use the account, and Google Drive kept as "Advanced" with its existing tests passing. Verify the tests for each rule

## 5. Vault browser and vault actions

- [x] 5.1 Remote listing (depth-2 vault detection plus files), root guard on every remote write, root change. Verify tests against a local test remote: vault detection, breadcrumb paths, and a write outside the root refused
- [x] 5.2 Open, New vault, Create vault here, Remove (design D5). Verify integration tests against a local remote for each, including that Remove deletes no file
- [x] 5.3 Drag and drop into a vault: chunked copy with progress, collision renaming, limit check, then a Manual sync. Verify unit tests for collision naming and the limit, and an integration test copying a 50 MB file that the next sync uploads

## 6. Launch, tray and notifications

- [x] 6.1 Launch with the last used vault, background sync of the others, relaunch showing the library while Obsidian runs, and "Open in Obsidian" for any vault. Verify the startup decision tests and an Xvfb end-to-end run with two local-remote vaults
  - Nota: verificato su Xvfb con due vault su un remote locale (`OM_E2E_REMOTE_ROOT`): all'avvio la pre-launch sync tocca solo l'ultimo vault usato, poi l'altro va in background. Il caso "Obsidian già aperto → libreria" non è riproducibile qui (Obsidian non installato); la logica è in `on_second_instance`.
- [ ] 6.2 Tray: overall status, a submenu per vault, "Sync all", "Open Obsidian Manager", "Logs", "Quit", and the most severe icon state. Verify the tray describe tests for mixed states, and the tray itself on macOS and Windows (requires manual verification on macOS/Windows)
  - Nota: implementato (sottomenu per vault, stato più grave, test `describe`); richiede verifica manuale su macOS/Windows.
- [x] 6.3 Notifications per vault, naming the vault in their text. Verify the notification policy tests

## 7. Design and UI

- [x] 7.1 Create the UI mockups with the Artifact "Design" type: welcome with unofficial notice, connect account (providers by tier), vault browser, library cards, vault settings, recovery, and the new app icon. Verify the user approves them before 7.2 starts
  - Nota: mockup approvati dall'utente (https://claude.ai/artifact/T7qJ2PUmgwsyH5EziMsxHn).
- [x] 7.2 Implement the library view and vault cards per the approved mockups. Verify the Vitest helper tests and an Xvfb screenshot matching the mockup
  - Nota: test Vitest per badge, testi di attenzione, breadcrumb, route; screenshot Xvfb confrontati con il mockup.
- [ ] 7.3 Implement the connect-account flow (one-click Dropbox and OneDrive, advanced Google, experimental MEGA with warning). Verify on Xvfb against local remotes, plus manual real logins (requires manual verification on macOS/Windows)
  - Nota: welcome/connect implementati (Dropbox e OneDrive one-click, Google avanzato con Service Account, MEGA sperimentale con avviso) e verificati su Xvfb; i login reali richiedono verifica manuale su macOS/Windows.
- [x] 7.4 Implement the vault browser (breadcrumb, vault badges, Open, New vault, Create vault here, root change, drop zone with progress). Verify on Xvfb with a local remote containing vaults and plain folders
  - Nota: verificato su Xvfb (vault riconosciuti, "Vault · opened", Create vault here, Open con anteprima e download reale). Il drag & drop nativo non è pilotabile su Xvfb: la copia è coperta dai test di integrazione (`dropped_50mb_file…`) e va provata a mano su macOS/Windows.
- [x] 7.5 Implement vault settings and per-vault recovery (interval, exclusions, local folder change with guided resync, remove). Verify on Xvfb that changing exclusions pauses only that vault and the resync flow resumes it
  - Nota: verificato su Xvfb: safety stop → anteprima del ripristino → resync; modifica delle esclusioni → pausa `baseline_changed` solo di quel vault, l'altro resta attivo; il resync guidato la toglie.

## 8. Release

- [x] 8.1 Update the README (install, accounts by tier, the vault browser, the MEGA and Google caveats, the unofficial notice), bump to 0.2.0 in the three manifests, and update the CI and release workflows for the new asset names. Verify that CI is green and the update banner of v0.1.0 recognises the renamed installers in a unit test
  - Nota: README, versione 0.2.0 e workflow (ID pubblici da repository variables) aggiornati; il test del banner riconosce `Obsidian.Manager_0.2.0_*`. CI verde su macOS e Windows per il commit 0978eb0 su main.
- [ ] 8.2 End-to-end check on real machines: upgrade from v0.1.0 to v0.2.0 (import without resync), one-click Dropbox and OneDrive login, open two vaults, sync, quit (requires manual verification on macOS/Windows)

- [x] 8.3 Drop the macOS Intel build (user decision): release matrix, README, updater-ci delta; the update banner on an Intel Mac falls back to the release page. Verify with the update-check unit test
  - Nota: decisione dell'utente dopo che la build Intel della v0.2.1 non ha trovato runner GitHub.

- [x] 8.4 Release from any pushed tag: the workflow writes the tag's version into the three manifests (`scripts/stamp-version.mjs`) instead of failing on a mismatch; tags must be vX.Y.Z or vX.Y.Z-N. Verify with the Vitest tests of the script and a dry run
  - Nota: richiesta dell'utente dopo il fallimento della v0.2.1 per versione non aggiornata.

## Workflow follow-up

- Archive `obsidian-gdrive-launcher` before archiving this change: the MODIFIED deltas need its specs in `openspec/specs/`.
- After review, archive this change.
