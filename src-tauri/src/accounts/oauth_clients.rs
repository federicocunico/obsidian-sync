//! OAuth clients for browser login. No client is embedded in the app: each user brings their
//! own, stored with the profile in `credentials/` (user-only permissions).
//!
//! - Google Drive: the user creates their own Google Cloud OAuth client (type "Desktop app",
//!   scope `drive.file`). There is no fallback to rclone's shared Google client, which rclone
//!   retires during 2026.
//! - Dropbox: the user's own Dropbox app when entered, otherwise rclone's Dropbox app (scoped
//!   access with offline refresh tokens, not deprecated).
//!
//! Both flows use the loopback redirect (`127.0.0.1:53682` / `localhost:53682`), the method the
//! providers recommend for desktop apps.

use crate::accounts::profiles::{self, OauthClient};
use crate::accounts::public_apps;
use crate::config::store::AppPaths;
use crate::config::{Profile, ProfileKind};

/// Whether a login of this kind needs the user's own client.
pub fn requires_own_client(kind: ProfileKind) -> bool {
    kind == ProfileKind::DriveOauth
}

/// Client used for a profile: the user's own, if any, otherwise the app's public client
/// (Dropbox, OneDrive; client ID only, no secret).
pub fn effective(paths: &AppPaths, p: &Profile) -> Option<OauthClient> {
    if !p.kind.is_oauth() {
        return None;
    }
    profiles::load_client(paths, &p.id)
        .or_else(|| p.app_client.then(|| public_client(p.kind)).flatten())
}

/// The app's public PKCE client for a provider, when this build carries one.
pub fn public_client(kind: ProfileKind) -> Option<OauthClient> {
    let id = match kind {
        ProfileKind::DropboxOauth => public_apps::dropbox_app_key(),
        ProfileKind::OnedrivePersonal => public_apps::onedrive_client_id(),
        _ => None,
    }?;
    Some(OauthClient {
        client_id: id.to_string(),
        client_secret: String::new(),
    })
}

pub const GOOGLE_CLIENT_REQUIRED: &str = "Enter your Google OAuth client ID and client secret. Create them once in Google Cloud Console (type \"Desktop app\", scope drive.file) — see \"How to get them\" or the README, Accounts.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_google_requires_own_client() {
        assert!(requires_own_client(ProfileKind::DriveOauth));
        assert!(!requires_own_client(ProfileKind::DropboxOauth));
        assert!(!requires_own_client(ProfileKind::DriveServiceAccount));
    }
}
