# Spec Delta

## MODIFIED Requirements

### Requirement: Single concurrent run
At most one rclone process SHALL run at any time for the application, covering syncs, previews, validations, resyncs and remote listings of every vault and account. Requests arriving during a run SHALL be coalesced per vault: periodic ticks for a vault that is already queued or running are dropped, and at most one manual or final-sync request per vault is queued and runs after the current run.

#### Scenario: Periodic tick during a run
- **GIVEN** a sync of the vault `Lavoro` is in progress
- **WHEN** the periodic timer of `Lavoro` fires
- **THEN** no second rclone process starts and the tick is recorded as skipped

#### Scenario: Manual sync during a run
- **GIVEN** a sync is in progress
- **WHEN** the user clicks "Sync now" twice on the same vault
- **THEN** exactly one additional sync of that vault runs after the current one finishes

#### Scenario: Obsidian closes during a periodic sync
- **GIVEN** a periodic sync of `Lavoro` is in progress and `Personale` is also opened
- **WHEN** Obsidian exits
- **THEN** a final sync of `Lavoro` and one of `Personale` run one after the other once the current sync finishes

### Requirement: Default exclusion filters
Every sync SHALL apply a filters file that excludes, at minimum: `.obsidian/workspace.json`, `.obsidian/workspace-mobile.json`, the vault-root `.trash/` folder, `.DS_Store` at any depth, and `Thumbs.db` at any depth. The user SHALL be able to add extra exclusion patterns for each vault separately.

#### Scenario: Workspace file not synced
- **GIVEN** `.obsidian/workspace.json` changed locally
- **WHEN** a sync completes
- **THEN** the file is neither uploaded nor overwritten from the remote

#### Scenario: Nested OS metadata excluded
- **GIVEN** `attachments/img/.DS_Store` exists locally
- **WHEN** a sync completes
- **THEN** the file is not uploaded

#### Scenario: Exclusion for one vault only
- **GIVEN** the vaults `Lavoro` and `Personale`
- **WHEN** the user excludes `*.mp4` in `Lavoro`
- **THEN** videos are excluded from `Lavoro` only and `Personale` still syncs them

### Requirement: Filter change requires resync
When the effective filters of a vault change (user edits its exclusions), the system SHALL pause automatic syncing of that vault only and require a guided resync of that vault before resuming. Syncing with changed filters against the old baseline is not permitted.

#### Scenario: User adds an exclusion
- **GIVEN** the vault is syncing normally
- **WHEN** the user adds `*.pdf` to the exclusions and saves
- **THEN** automatic sync of that vault pauses and the user is guided to preview and run a resync, while other vaults keep syncing

## ADDED Requirements

### Requirement: Independent sync baselines per vault
Each vault SHALL have its own sync baseline, lock and working state, so that resyncing, recovering or removing one vault never affects another, even when both are on the same account.

#### Scenario: Resync one vault
- **GIVEN** the vaults `Lavoro` and `Personale` on the same Dropbox account
- **WHEN** `Lavoro` is resynced after a safety stop
- **THEN** the next sync of `Personale` runs normally without a resync

### Requirement: Large files
Files of any size up to the provider's limit SHALL be synced with resumable chunked transfers, and a file above the provider's limit SHALL be reported for that file without failing the rest of the sync.

#### Scenario: 4 GB attachment
- **GIVEN** a 4 GB video in a Dropbox vault
- **WHEN** the vault syncs
- **THEN** the video is uploaded completely and the run succeeds

#### Scenario: File above the limit
- **GIVEN** a 300 GB file in a OneDrive vault
- **WHEN** the vault syncs
- **THEN** the other changes are synced, and the run reports that this file exceeds OneDrive's 250 GB limit
