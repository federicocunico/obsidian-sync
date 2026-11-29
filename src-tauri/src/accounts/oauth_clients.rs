//! OAuth clients for browser login.
//!
//! Release builds embed the project's own OAuth clients, injected at build time from CI
//! secrets (see README, "Maintainers"). A desktop app cannot keep a client secret confidential;
//! Google and Dropbox treat installed-app secrets as non-confidential, and the flow uses the
//! loopback redirect (`127.0.0.1:53682`), the method recommended for desktop apps.
//!
//! - Google Drive: there is **no fallback** to rclone's shared Google client, which rclone
//!   retires during 2026. Without an embedded client, the user must enter their own.
//! - Dropbox: without an embedded app key, rclone's own Dropbox app is used (scoped app with
//!   offline refresh tokens, not deprecated).

use crate::accounts::profiles::{self, OauthClient};
use crate::config::store::AppPaths;
use crate::config::{Profile, ProfileKind};

fn pair(id: Option<&'static str>, secret: Option<&'static str>) -> Option<OauthClient> {
    match (id, secret) {
        (Some(i), Some(s)) if !i.trim().is_empty() && !s.trim().is_empty() => Some(OauthClient {
            client_id: i.trim().to_string(),
            client_secret: s.trim().to_string(),
        }),
        _ => None,
    }
}

/// The client embedded in this build for a login kind, if any.
pub fn bundled(kind: ProfileKind) -> Option<OauthClient> {
    match kind {
        ProfileKind::DriveOauth => pair(
            option_env!("OGL_GOOGLE_CLIENT_ID"),
            option_env!("OGL_GOOGLE_CLIENT_SECRET"),
        ),
        ProfileKind::DropboxOauth => pair(
            option_env!("OGL_DROPBOX_APP_KEY"),
            option_env!("OGL_DROPBOX_APP_SECRET"),
        ),
        ProfileKind::DriveServiceAccount => None,
    }
}

/// Whether browser login for `kind` works without the user entering their own client.
pub fn login_ready(kind: ProfileKind) -> bool {
    match kind {
        ProfileKind::DriveOauth => bundled(kind).is_some(),
        ProfileKind::DropboxOauth => true,
        ProfileKind::DriveServiceAccount => false,
    }
}

/// Client used for a profile: the user's own (advanced setting) or the embedded one.
pub fn effective(paths: &AppPaths, p: &Profile) -> Option<OauthClient> {
    if !p.kind.is_oauth() {
        return None;
    }
    profiles::load_client(paths, &p.id).or_else(|| bundled(p.kind))
}

pub const GOOGLE_NOT_CONFIGURED: &str = "Google login is not configured in this build. Enter your own OAuth client ID and secret under \"Advanced\" (see the README, Accounts), or use Dropbox.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readiness() {
        assert!(login_ready(ProfileKind::DropboxOauth));
        assert_eq!(
            login_ready(ProfileKind::DriveOauth),
            bundled(ProfileKind::DriveOauth).is_some()
        );
        assert!(bundled(ProfileKind::DriveServiceAccount).is_none());
        assert!(pair(Some(" "), Some("x")).is_none());
        assert_eq!(pair(Some("a"), Some("b")).unwrap().client_id, "a");
    }
}
