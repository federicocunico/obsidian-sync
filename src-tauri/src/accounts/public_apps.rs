//! Public app registrations (obsidian-manager-multicloud design D4): the Dropbox app key and the
//! Microsoft Entra client ID of the "Obsidian Manager" apps. Both are public identifiers of
//! PKCE public clients — there is no client secret, here or anywhere else.
//!
//! The Dropbox app key is built in (it is public); `DROPBOX_APP_KEY` in the build environment
//! overrides it. OneDrive has no built-in ID: set `ONEDRIVE_CLIENT_ID` at build time to enable
//! it (see the README "App registrations").

/// The project's Dropbox app ("Obsidian Manager": scoped, Full Dropbox, PKCE, redirect
/// `http://localhost:53682/`).
pub const DROPBOX_APP_KEY: &str = "f88wnrltis1mdpn";

/// Dropbox app key ("Full Dropbox" scoped app, redirect `http://localhost:53682/`).
pub fn dropbox_app_key() -> Option<&'static str> {
    Some(
        option_env!("DROPBOX_APP_KEY")
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(DROPBOX_APP_KEY),
    )
}

/// Microsoft Entra application (client) ID, personal Microsoft accounts only.
pub fn onedrive_client_id() -> Option<&'static str> {
    option_env!("ONEDRIVE_CLIENT_ID").filter(|s| !s.trim().is_empty())
}
