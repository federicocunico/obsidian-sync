//! `config.json` and `state.json` types (design D2).

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const CONFIG_SCHEMA_VERSION: u32 = 1;
pub const STATE_SCHEMA_VERSION: u32 = 1;

pub const DEFAULT_INTERVAL_MIN: u32 = 5;
pub const MIN_INTERVAL_MIN: u32 = 1;
pub const MAX_INTERVAL_MIN: u32 = 120;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Config {
    pub schema_version: u32,
    #[serde(default)]
    pub vault: Option<VaultBinding>,
    #[serde(default)]
    pub sync: SyncSettings,
    #[serde(default)]
    pub profiles: Vec<Profile>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            schema_version: CONFIG_SCHEMA_VERSION,
            vault: None,
            sync: SyncSettings::default(),
            profiles: Vec::new(),
        }
    }
}

/// The single vault and the profile it is bound to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultBinding {
    /// Absolute, normalized native path.
    pub path: String,
    pub profile_id: String,
    /// Remote folder on the bound profile.
    pub remote_target: RemoteTarget,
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncSettings {
    pub interval_min: u32,
    #[serde(default)]
    pub extra_excludes: Vec<String>,
}

impl Default for SyncSettings {
    fn default() -> Self {
        Self {
            interval_min: DEFAULT_INTERVAL_MIN,
            extra_excludes: Vec::new(),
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
}

impl ProfileKind {
    pub fn is_oauth(self) -> bool {
        matches!(self, ProfileKind::DriveOauth | ProfileKind::DropboxOauth)
    }
    pub fn rclone_backend(self) -> &'static str {
        match self {
            ProfileKind::DriveServiceAccount | ProfileKind::DriveOauth => "drive",
            ProfileKind::DropboxOauth => "dropbox",
        }
    }
    /// Google Drive scope. User login uses `drive.file`: the launcher only sees the files it
    /// created, and the scope is non-sensitive, so the OAuth app needs no Google verification.
    /// Service Accounts keep `drive` (Shared Drive folders are shared with them explicitly).
    pub fn drive_scope(self) -> Option<&'static str> {
        match self {
            ProfileKind::DriveServiceAccount => Some("drive"),
            ProfileKind::DriveOauth => Some("drive.file"),
            ProfileKind::DropboxOauth => None,
        }
    }
    pub fn display_name(self) -> &'static str {
        match self {
            ProfileKind::DriveServiceAccount => "Google Drive – Service Account",
            ProfileKind::DriveOauth => "Google Drive – user login",
            ProfileKind::DropboxOauth => "Dropbox",
        }
    }
}

/// Non-secret account profile data. Secrets live in `credentials/` and `rclone.conf`.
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
    /// Remote folder this account is set up to sync with. Copied into the vault binding when
    /// the profile is bound. Changing it clears `validated_at`.
    #[serde(default)]
    pub target: Option<RemoteTarget>,
    /// RFC 3339 timestamp of the last fully passing validation of `target`.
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
        }
    }
}

impl State {
    /// `initialized` only counts while the stored fingerprint matches the current one.
    pub fn is_initialized_for(&self, fingerprint: Option<&str>) -> bool {
        self.initialized
            && fingerprint.is_some()
            && self.baseline_fingerprint.as_deref() == fingerprint
    }
}

/// Baseline fingerprint (design D2):
/// `sha256(normalized vault path ‖ profile id ‖ remote target ‖ sha256(filters.txt))`.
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
        let mut c = Config {
            vault: Some(VaultBinding {
                path: "/v".into(),
                profile_id: "p".into(),
                remote_target: RemoteTarget::default(),
            }),
            ..Config::default()
        };
        let a = config_fingerprint(&c, "- x\n");
        c.sync.interval_min = 15;
        let b = config_fingerprint(&c, "- x\n");
        assert_eq!(a, b);
    }

    fn config_fingerprint(c: &Config, filters: &str) -> Option<String> {
        c.vault
            .as_ref()
            .map(|v| baseline_fingerprint(&v.path, &v.profile_id, &v.remote_target, filters))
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
