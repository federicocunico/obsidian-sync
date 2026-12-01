//! v0.1 ("Obsidian GDrive Launcher") configuration types, kept only to import an existing
//! installation (app-identity spec; design D8). Never written by this version.

use serde::{Deserialize, Serialize};

use super::model::{ProfileKind, RemoteTarget};

pub const V1_SCHEMA_VERSION: u32 = 1;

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
            schema_version: V1_SCHEMA_VERSION,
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncSettings {
    pub interval_min: u32,
    #[serde(default)]
    pub extra_excludes: Vec<String>,
}

impl Default for SyncSettings {
    fn default() -> Self {
        Self {
            interval_min: super::model::DEFAULT_INTERVAL_MIN,
            extra_excludes: Vec::new(),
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
