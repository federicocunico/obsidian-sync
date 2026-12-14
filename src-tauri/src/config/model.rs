//! `config.json` (schema v2: accounts and vaults) and per-vault `state.json` types
//! (obsidian-manager-multicloud design D1).

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const CONFIG_SCHEMA_VERSION: u32 = 2;
pub const STATE_SCHEMA_VERSION: u32 = 1;

pub const DEFAULT_INTERVAL_MIN: u32 = 5;
/// Sync interval while Obsidian is closed.
pub const DEFAULT_CLOSED_INTERVAL_MIN: u32 = 5;
pub const MIN_INTERVAL_MIN: u32 = 1;
pub const MAX_INTERVAL_MIN: u32 = 120;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Config {
    pub schema_version: u32,
    /// Connected accounts (called profiles in code).
    #[serde(default)]
    pub accounts: Vec<Profile>,
    /// The vault library.
    #[serde(default)]
    pub vaults: Vec<Vault>,
    #[serde(default)]
    pub last_used_vault: Option<String>,
    /// How the library is shown (library-organization spec).
    #[serde(default)]
    pub library: LibraryView,
    /// Light/dark theme choice (appearance spec).
    #[serde(default)]
    pub appearance: Appearance,
    /// In-app updates (updater-ci spec).
    #[serde(default)]
    pub updates: UpdatePrefs,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            schema_version: CONFIG_SCHEMA_VERSION,
            accounts: Vec::new(),
            vaults: Vec::new(),
            last_used_vault: None,
            library: LibraryView::default(),
            appearance: Appearance::default(),
            updates: UpdatePrefs::default(),
        }
    }
}

/// Update preferences (updater-ci spec). Settings written before the feature download
/// updates automatically.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdatePrefs {
    #[serde(default = "yes")]
    pub auto_download: bool,
}

fn yes() -> bool {
    true
}

impl Default for UpdatePrefs {
    fn default() -> Self {
        Self {
            auto_download: true,
        }
    }
}

/// App appearance (appearance spec).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Appearance {
    #[serde(default)]
    pub theme: Theme,
}

/// `System` follows the OS. An unknown value (from a newer version) reads as `System`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    Light,
    Dark,
    #[default]
    #[serde(other)]
    System,
}

/// Library layout, sort order and display-only groups (design D4).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryView {
    #[serde(default)]
    pub layout: Layout,
    #[serde(default)]
    pub sort: Sort,
    /// In the order the user arranged them.
    #[serde(default)]
    pub groups: Vec<Group>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Layout {
    #[default]
    Grid,
    List,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortKey {
    #[default]
    Name,
    Added,
    LastSuccess,
    Provider,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sort {
    #[serde(default)]
    pub key: SortKey,
    #[serde(default)]
    pub desc: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Group {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub collapsed: bool,
}

pub const MAX_GROUPS: usize = 50;
pub const MAX_GROUP_NAME: usize = 40;

impl LibraryView {
    /// Validate a view sent by the UI: trimmed, unique (case-insensitive) names of 1–40
    /// characters, unique non-empty ids, at most 50 groups. Returns the normalized view.
    pub fn validated(mut self) -> Result<LibraryView, String> {
        if self.groups.len() > MAX_GROUPS {
            return Err(format!("At most {MAX_GROUPS} groups"));
        }
        let mut names = std::collections::HashSet::new();
        let mut ids = std::collections::HashSet::new();
        for g in &mut self.groups {
            g.name = check_group_name(&g.name)?;
            if g.id.trim().is_empty() || g.id.len() > 64 || !ids.insert(g.id.clone()) {
                return Err("Invalid group".into());
            }
            if !names.insert(g.name.to_lowercase()) {
                return Err("A group with this name already exists".into());
            }
        }
        Ok(self)
    }
}

pub fn check_group_name(name: &str) -> Result<String, String> {
    let n = name.trim();
    if n.is_empty() {
        return Err("Enter a group name".into());
    }
    if n.chars().count() > MAX_GROUP_NAME {
        return Err(format!(
            "Group names are at most {MAX_GROUP_NAME} characters"
        ));
    }
    Ok(n.to_string())
}

impl Config {
    /// Apply a validated library view; vaults of removed groups become ungrouped.
    pub fn set_library_view(&mut self, view: LibraryView) -> Result<(), String> {
        let view = view.validated()?;
        let ids: std::collections::HashSet<&str> =
            view.groups.iter().map(|g| g.id.as_str()).collect();
        for v in &mut self.vaults {
            if v.group_id.as_deref().is_some_and(|g| !ids.contains(g)) {
                v.group_id = None;
            }
        }
        self.library = view;
        Ok(())
    }

    /// Move a vault into a group (`None`: ungrouped).
    pub fn set_vault_group(
        &mut self,
        vault_id: &str,
        group_id: Option<&str>,
    ) -> Result<(), String> {
        if let Some(g) = group_id {
            if !self.library.groups.iter().any(|x| x.id == g) {
                return Err("Group not found".into());
            }
        }
        let v = self.vault_mut(vault_id).ok_or("Vault not found")?;
        v.group_id = group_id.map(String::from);
        Ok(())
    }
}

impl Config {
    pub fn vault(&self, id: &str) -> Option<&Vault> {
        self.vaults.iter().find(|v| v.id == id)
    }
    pub fn vault_mut(&mut self, id: &str) -> Option<&mut Vault> {
        self.vaults.iter_mut().find(|v| v.id == id)
    }
    pub fn account(&self, id: &str) -> Option<&Profile> {
        self.accounts.iter().find(|p| p.id == id)
    }
    pub fn account_mut(&mut self, id: &str) -> Option<&mut Profile> {
        self.accounts.iter_mut().find(|p| p.id == id)
    }
    /// Remote folder of a vault as a target (the account's root folder ID, if any, plus the
    /// vault's path), or `None` when its account is missing.
    pub fn vault_target(&self, vault: &Vault) -> Option<RemoteTarget> {
        let acc = self.account(&vault.account_id)?;
        Some(RemoteTarget {
            folder_id: acc.root.folder_id.clone(),
            path: vault.remote_path.clone(),
        })
    }
}

pub const DEFAULT_ROOT_PATH: &str = "Obsidian";

/// One vault of the library (vault-library spec).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Vault {
    pub id: String,
    pub name: String,
    pub account_id: String,
    /// Path of the vault folder on the account, relative to the account base (for a Drive
    /// Service Account, relative to its root folder ID). `/` separators, no leading slash.
    pub remote_path: String,
    /// Absolute, normalized native path.
    pub local_path: String,
    /// Sync interval while Obsidian runs.
    #[serde(default = "default_interval")]
    pub interval_min: u32,
    /// Sync interval while Obsidian is closed.
    #[serde(default = "default_closed_interval")]
    pub closed_interval_min: u32,
    #[serde(default)]
    pub extra_excludes: Vec<String>,
    /// When the vault entered the library (RFC 3339); estimated for older vaults.
    #[serde(default)]
    pub added_at: Option<String>,
    /// Display-only library group; an unknown id reads as ungrouped.
    #[serde(default)]
    pub group_id: Option<String>,
    /// Version of the default exclusions the vault was created with (`config::filters`).
    /// Missing in older configs: 1, so their filters file, and bisync baseline, do not change.
    #[serde(default = "default_defaults_version")]
    pub defaults_version: u32,
}

fn default_defaults_version() -> u32 {
    1
}

fn default_interval() -> u32 {
    DEFAULT_INTERVAL_MIN
}

fn default_closed_interval() -> u32 {
    DEFAULT_CLOSED_INTERVAL_MIN
}

fn default_root() -> RemoteTarget {
    RemoteTarget {
        folder_id: None,
        path: DEFAULT_ROOT_PATH.into(),
    }
}

/// Where the vault lives on the remote.
///
/// `folder_id` (Drive only) becomes `root_folder_id` in the rclone section; `path` is appended
/// after the colon. Both empty means the remote root.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteTarget {
    #[serde(default)]
    pub folder_id: Option<String>,
    #[serde(default)]
    pub path: String,
}

impl RemoteTarget {
    /// Stable textual form used in the baseline fingerprint and the UI.
    pub fn describe(&self) -> String {
        match &self.folder_id {
            Some(id) => format!("id:{id}/{}", self.path),
            None => format!("path:{}", self.path),
        }
    }
}

pub fn validate_interval(min: i64) -> Result<u32, String> {
    if (MIN_INTERVAL_MIN as i64..=MAX_INTERVAL_MIN as i64).contains(&min) {
        Ok(min as u32)
    } else {
        Err(format!(
            "Interval must be a whole number of minutes from {MIN_INTERVAL_MIN} to {MAX_INTERVAL_MIN}"
        ))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProfileKind {
    DriveServiceAccount,
    DriveOauth,
    DropboxOauth,
    /// OneDrive, personal Microsoft accounts only.
    OnedrivePersonal,
    /// MEGA with email and password (experimental).
    Mega,
}

impl ProfileKind {
    pub fn is_oauth(self) -> bool {
        matches!(
            self,
            ProfileKind::DriveOauth | ProfileKind::DropboxOauth | ProfileKind::OnedrivePersonal
        )
    }
    pub fn rclone_backend(self) -> &'static str {
        match self {
            ProfileKind::DriveServiceAccount | ProfileKind::DriveOauth => "drive",
            ProfileKind::DropboxOauth => "dropbox",
            ProfileKind::OnedrivePersonal => "onedrive",
            ProfileKind::Mega => "mega",
        }
    }
    /// Provider tier shown in "Connect an account" (remote-accounts spec).
    pub fn tier(self) -> &'static str {
        match self {
            ProfileKind::DropboxOauth | ProfileKind::OnedrivePersonal => "main",
            ProfileKind::DriveOauth | ProfileKind::DriveServiceAccount => "advanced",
            ProfileKind::Mega => "experimental",
        }
    }
    /// Largest single file the provider accepts, in bytes (design D6).
    pub fn max_file_bytes(self) -> Option<u64> {
        const GB: u64 = 1_000_000_000;
        match self {
            ProfileKind::DropboxOauth => Some(2 * 1024 * 1024 * 1024 * 1024),
            ProfileKind::OnedrivePersonal => Some(250 * GB),
            ProfileKind::DriveOauth | ProfileKind::DriveServiceAccount => Some(5 * 1000 * GB),
            ProfileKind::Mega => None,
        }
    }
    /// Google Drive scope. User login uses `drive.file`: the launcher only sees the files it
    /// created, and the scope is non-sensitive, so the OAuth app needs no Google verification.
    /// Service Accounts keep `drive` (Shared Drive folders are shared with them explicitly).
    pub fn drive_scope(self) -> Option<&'static str> {
        match self {
            ProfileKind::DriveServiceAccount => Some("drive"),
            ProfileKind::DriveOauth => Some("drive.file"),
            _ => None,
        }
    }
    /// The provider alone, e.g. "Google Drive" for both Drive kinds.
    pub fn provider_name(self) -> &'static str {
        match self {
            ProfileKind::DriveServiceAccount | ProfileKind::DriveOauth => "Google Drive",
            ProfileKind::DropboxOauth => "Dropbox",
            ProfileKind::OnedrivePersonal => "OneDrive",
            ProfileKind::Mega => "MEGA",
        }
    }
    pub fn display_name(self) -> &'static str {
        match self {
            ProfileKind::DriveServiceAccount => "Google Drive – Service Account",
            ProfileKind::DriveOauth => "Google Drive – user login",
            ProfileKind::DropboxOauth => "Dropbox",
            ProfileKind::OnedrivePersonal => "OneDrive",
            ProfileKind::Mega => "MEGA",
        }
    }
}

/// A connected account (non-secret data). Secrets live in `credentials/` and `rclone.conf`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    pub label: String,
    pub kind: ProfileKind,
    /// Service Account `client_email`, shown so the user can share the folder with it.
    #[serde(default)]
    pub client_email: Option<String>,
    /// Optional Shared Drive ID (Drive kinds).
    #[serde(default)]
    pub shared_drive_id: Option<String>,
    /// Whether the user configured their own OAuth client (stored in credentials/).
    #[serde(default)]
    pub custom_client: bool,
    /// Account identity reported after login, when the provider exposes it.
    #[serde(default)]
    pub identity: Option<String>,
    /// The account's vault root (vault-browser spec): default `/Obsidian`. For a Drive Service
    /// Account, `folder_id` is the shared folder and becomes `root_folder_id`.
    #[serde(default = "default_root")]
    pub root: RemoteTarget,
    /// OneDrive: the drive to use (from `/me/drive` after login).
    #[serde(default)]
    pub drive_id: Option<String>,
    /// The token was issued to the app's public client (in-app PKCE login). Accounts imported
    /// from v0.1 keep rclone's own client, which issued their token.
    #[serde(default)]
    pub app_client: bool,
    /// RFC 3339 timestamp of the last fully passing validation against the root.
    #[serde(default)]
    pub validated_at: Option<String>,
}

impl Profile {
    /// rclone.conf section name.
    pub fn section(&self) -> String {
        section_name(&self.id)
    }
}

pub fn section_name(profile_id: &str) -> String {
    format!("p_{profile_id}")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PauseReason {
    NeedsResync,
    SafetyStop,
    AuthError,
    ConfigError,
    BaselineChanged,
    /// Being deleted: no sync may start (vault-deletion spec).
    Deleting,
    /// A deletion stopped half way; the vault stays paused until resumed or deleted again.
    DeletionIncomplete,
    /// A reason written by a newer version.
    #[serde(other)]
    Unknown,
}

/// `state.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub schema_version: u32,
    #[serde(default)]
    pub baseline_fingerprint: Option<String>,
    #[serde(default)]
    pub initialized: bool,
    #[serde(default)]
    pub paused: Option<PauseReason>,
    #[serde(default)]
    pub last_outcome: Option<crate::sync::classify::RunSummary>,
    #[serde(default)]
    pub consecutive_transient: u32,
    /// End of the last successful run (RFC 3339).
    #[serde(default)]
    pub last_success_at: Option<String>,
    /// Conflicts whose copies still exist in the vault (conflict-tracking spec). `None` in a
    /// state written before this field: seeded from `last_outcome` on load.
    #[serde(default)]
    pub unresolved_conflicts: Option<Vec<crate::sync::accumulator::Conflict>>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            schema_version: STATE_SCHEMA_VERSION,
            baseline_fingerprint: None,
            initialized: false,
            paused: None,
            last_outcome: None,
            consecutive_transient: 0,
            last_success_at: None,
            unresolved_conflicts: Some(vec![]),
        }
    }
}

impl State {
    /// Fill `last_success_at` from a successful `last_outcome` when missing. Returns whether it
    /// changed.
    pub fn backfill_last_success(&mut self) -> bool {
        if self.last_success_at.is_some() {
            return false;
        }
        let Some(s) = self
            .last_outcome
            .as_ref()
            .filter(|s| s.outcome.is_success())
        else {
            return false;
        };
        let Ok(start) = chrono::DateTime::parse_from_rfc3339(&s.started_at) else {
            return false;
        };
        let end = start + chrono::Duration::milliseconds(s.duration_ms as i64);
        self.last_success_at = Some(end.with_timezone(&chrono::Utc).to_rfc3339());
        true
    }

    /// `initialized` only counts while the stored fingerprint matches the current one.
    pub fn is_initialized_for(&self, fingerprint: Option<&str>) -> bool {
        self.initialized
            && fingerprint.is_some()
            && self.baseline_fingerprint.as_deref() == fingerprint
    }
}

/// Baseline fingerprint of one vault:
/// `sha256(normalized local path ‖ account id ‖ remote target ‖ sha256(filters file))`.
pub fn baseline_fingerprint(
    vault_path: &str,
    profile_id: &str,
    target: &RemoteTarget,
    filters_txt: &str,
) -> String {
    let filters_hash = Sha256::digest(filters_txt.as_bytes());
    let mut h = Sha256::new();
    for part in [
        vault_path.as_bytes(),
        profile_id.as_bytes(),
        target.describe().as_bytes(),
    ] {
        h.update((part.len() as u64).to_le_bytes());
        h.update(part);
    }
    h.update(filters_hash);
    hex::encode(h.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fp(path: &str, prof: &str, t: &RemoteTarget, f: &str) -> String {
        baseline_fingerprint(path, prof, t, f)
    }

    fn group(id: &str, name: &str) -> Group {
        Group {
            id: id.into(),
            name: name.into(),
            collapsed: false,
        }
    }

    #[test]
    fn update_prefs_default_on_and_round_trip() {
        let c: Config = serde_json::from_str(r#"{"schema_version":2}"#).unwrap();
        assert!(c.updates.auto_download);
        let c: Config = serde_json::from_str(r#"{"schema_version":2,"updates":{}}"#).unwrap();
        assert!(c.updates.auto_download);
        let mut c = Config::default();
        assert!(c.updates.auto_download);
        c.updates.auto_download = false;
        let back: Config = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        assert!(!back.updates.auto_download);
    }

    #[test]
    fn appearance_defaults_unknown_values_and_round_trip() {
        // Settings written before the feature follow the system.
        let c: Config = serde_json::from_str(r#"{"schema_version":2}"#).unwrap();
        assert_eq!(c.appearance.theme, Theme::System);
        // A value from a newer version also reads as System.
        let c: Config =
            serde_json::from_str(r#"{"schema_version":2,"appearance":{"theme":"sepia"}}"#).unwrap();
        assert_eq!(c.appearance.theme, Theme::System);
        for t in [Theme::System, Theme::Light, Theme::Dark] {
            let mut c = Config::default();
            c.appearance.theme = t;
            let back: Config = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
            assert_eq!(back.appearance.theme, t);
        }
        assert_eq!(serde_json::to_string(&Theme::Dark).unwrap(), r#""dark""#);
    }

    #[test]
    fn library_view_defaults_and_validation() {
        let v = LibraryView::default();
        assert_eq!(
            (v.layout, v.sort.key, v.sort.desc),
            (Layout::Grid, SortKey::Name, false)
        );
        // A config without the block reads with the defaults.
        let c: Config = serde_json::from_str(r#"{"schema_version":2}"#).unwrap();
        assert_eq!(c.library, LibraryView::default());

        let ok = LibraryView {
            groups: vec![group("a", "  Work "), group("b", "Home")],
            ..Default::default()
        }
        .validated()
        .unwrap();
        assert_eq!(ok.groups[0].name, "Work");
        let dup = LibraryView {
            groups: vec![group("a", "Work"), group("b", "work")],
            ..Default::default()
        };
        assert_eq!(
            dup.validated().unwrap_err(),
            "A group with this name already exists"
        );
        assert!(check_group_name("").is_err());
        assert!(check_group_name(&"x".repeat(41)).is_err());
        assert!(check_group_name(&"x".repeat(40)).is_ok());
        let many = LibraryView {
            groups: (0..51)
                .map(|i| group(&i.to_string(), &format!("g{i}")))
                .collect(),
            ..Default::default()
        };
        assert!(many.validated().is_err());
    }

    /// Vaults saved before default-exclusion versions keep version 1 (unchanged filters).
    #[test]
    fn older_vaults_keep_default_exclusions_version_1() {
        let c: Config = serde_json::from_str(
            r#"{"schema_version":2,"vaults":[{"id":"v","name":"V","account_id":"a","remote_path":"O/V","local_path":"/v"}]}"#,
        )
        .unwrap();
        assert_eq!(c.vaults[0].defaults_version, 1);
    }

    #[test]
    fn deleting_a_group_ungroups_its_vaults_and_unknown_ids_read_as_ungrouped() {
        let mut c: Config = serde_json::from_str(
            r#"{"schema_version":2,"vaults":[{"id":"v","name":"V","account_id":"a","remote_path":"O/V","local_path":"/v","group_id":"gone"}]}"#,
        )
        .unwrap();
        // Unknown group id: the UI treats it as ungrouped; setting a view clears it.
        c.set_library_view(LibraryView {
            groups: vec![group("g", "Work")],
            ..Default::default()
        })
        .unwrap();
        assert_eq!(c.vault("v").unwrap().group_id, None);
        c.set_vault_group("v", Some("g")).unwrap();
        assert!(c.set_vault_group("v", Some("nope")).is_err());
        c.set_library_view(LibraryView::default()).unwrap();
        assert_eq!(c.vault("v").unwrap().group_id, None);
    }

    #[test]
    fn new_fields_round_trip_and_unknown_pause_reasons_degrade() {
        let mut c = Config::default();
        c.library.layout = Layout::List;
        let back: Config = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        assert_eq!(back, c);
        let s: State =
            serde_json::from_str(r#"{"schema_version":1,"paused":"from_the_future"}"#).unwrap();
        assert_eq!(s.paused, Some(PauseReason::Unknown));
        let s: State =
            serde_json::from_str(r#"{"schema_version":1,"paused":"deletion_incomplete"}"#).unwrap();
        assert_eq!(s.paused, Some(PauseReason::DeletionIncomplete));
    }

    #[test]
    fn last_success_backfilled_from_a_successful_outcome() {
        let mut s: State = serde_json::from_str(
            r#"{"schema_version":1,"last_outcome":{"id":"i","kind":"periodic","started_at":"2026-11-29T14:32:00Z","duration_ms":60000,"outcome":"Success","log_file":"r.log"}}"#,
        )
        .unwrap();
        assert!(s.backfill_last_success());
        assert!(s
            .last_success_at
            .as_deref()
            .unwrap()
            .starts_with("2026-11-29T14:33:00"));
        assert!(!s.backfill_last_success());
    }

    #[test]
    fn fingerprint_changes_with_each_baseline_input() {
        let t = RemoteTarget {
            folder_id: Some("abc".into()),
            path: String::new(),
        };
        let base = fp("/v", "p1", &t, "- a\n");
        assert_ne!(base, fp("/v2", "p1", &t, "- a\n"), "vault path");
        assert_ne!(base, fp("/v", "p2", &t, "- a\n"), "profile");
        let t2 = RemoteTarget {
            folder_id: Some("abd".into()),
            path: String::new(),
        };
        assert_ne!(base, fp("/v", "p1", &t2, "- a\n"), "remote target id");
        let t3 = RemoteTarget {
            folder_id: Some("abc".into()),
            path: "sub".into(),
        };
        assert_ne!(base, fp("/v", "p1", &t3, "- a\n"), "remote target path");
        assert_ne!(base, fp("/v", "p1", &t, "- a\n- b\n"), "filters");
        assert_eq!(base, fp("/v", "p1", &t, "- a\n"), "deterministic");
    }

    #[test]
    fn fingerprint_ignores_interval() {
        // The interval is not an input of the fingerprint at all; prove it via the config path.
        let mut c = sample();
        let a = vault_fingerprint(&c, "- x\n");
        c.vaults[0].interval_min = 15;
        assert_eq!(a, vault_fingerprint(&c, "- x\n"));
        c.vaults[0].remote_path = "Obsidian/Other".into();
        assert_ne!(a, vault_fingerprint(&c, "- x\n"));
    }

    fn sample() -> Config {
        Config {
            accounts: vec![Profile {
                id: "a".into(),
                label: "A".into(),
                kind: ProfileKind::DropboxOauth,
                client_email: None,
                shared_drive_id: None,
                custom_client: false,
                identity: None,
                root: default_root(),
                drive_id: None,
                app_client: false,
                validated_at: None,
            }],
            vaults: vec![Vault {
                id: "v".into(),
                name: "Lavoro".into(),
                account_id: "a".into(),
                remote_path: "Obsidian/Lavoro".into(),
                local_path: "/v".into(),
                interval_min: 5,
                closed_interval_min: 5,
                extra_excludes: vec![],
                added_at: None,
                group_id: None,
                defaults_version: 1,
            }],
            ..Config::default()
        }
    }

    fn vault_fingerprint(c: &Config, filters: &str) -> String {
        let v = &c.vaults[0];
        baseline_fingerprint(
            &v.local_path,
            &v.account_id,
            &c.vault_target(v).unwrap(),
            filters,
        )
    }

    #[test]
    fn defaults_and_lookups() {
        let c = sample();
        assert_eq!(c.accounts[0].root.path, "Obsidian");
        assert_eq!(c.vault("v").unwrap().name, "Lavoro");
        assert!(c.vault("nope").is_none());
        let v: Vault = serde_json::from_str(
            r#"{"id":"x","name":"N","account_id":"a","remote_path":"Obsidian/N","local_path":"/n"}"#,
        )
        .unwrap();
        assert_eq!(v.interval_min, DEFAULT_INTERVAL_MIN);
        let p: Profile =
            serde_json::from_str(r#"{"id":"a","label":"A","kind":"onedrive_personal"}"#).unwrap();
        assert_eq!(p.root, default_root());
        assert_eq!(p.kind.tier(), "main");
        assert_eq!(ProfileKind::Mega.tier(), "experimental");
        assert_eq!(
            ProfileKind::OnedrivePersonal.max_file_bytes(),
            Some(250_000_000_000)
        );
    }

    #[test]
    fn no_concatenation_ambiguity() {
        let t = RemoteTarget::default();
        assert_ne!(fp("/ab", "c", &t, ""), fp("/a", "bc", &t, ""));
    }

    #[test]
    fn interval_range() {
        assert_eq!(validate_interval(5), Ok(5));
        assert_eq!(validate_interval(1), Ok(1));
        assert_eq!(validate_interval(120), Ok(120));
        assert!(validate_interval(0).unwrap_err().contains("1 to 120"));
        assert!(validate_interval(500).is_err());
    }

    #[test]
    fn initialized_requires_matching_fingerprint() {
        let s = State {
            initialized: true,
            baseline_fingerprint: Some("aa".into()),
            ..State::default()
        };
        assert!(s.is_initialized_for(Some("aa")));
        assert!(!s.is_initialized_for(Some("bb")));
        assert!(!s.is_initialized_for(None));
    }
}
