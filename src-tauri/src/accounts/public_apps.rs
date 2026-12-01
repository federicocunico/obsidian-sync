//! Public app registrations (obsidian-manager-multicloud design D4): the Dropbox app key and the
//! Microsoft Entra client ID of the "Obsidian Manager" apps. Both are public identifiers of
//! PKCE public clients — there is no client secret, here or anywhere else.
//!
//! Release builds take them from the build environment (`DROPBOX_APP_KEY`,
//! `ONEDRIVE_CLIENT_ID`, see the README "App registrations"). When unset, the provider stays
//! usable with the user's own app (Settings → Accounts → Advanced).

/// Dropbox app key ("Full Dropbox" scoped app, redirect `http://localhost:53682/`).
pub fn dropbox_app_key() -> Option<&'static str> {
    option_env!("DROPBOX_APP_KEY").filter(|s| !s.trim().is_empty())
}

/// Microsoft Entra application (client) ID, personal Microsoft accounts only.
pub fn onedrive_client_id() -> Option<&'static str> {
    option_env!("ONEDRIVE_CLIENT_ID").filter(|s| !s.trim().is_empty())
}
