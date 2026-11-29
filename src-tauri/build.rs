// The app's own IPC commands are listed here so that each one gets an `allow-*` permission and
// the capability in `capabilities/default.json` can grant exactly these (design D13).
const COMMANDS: &[&str] = &[
    "get_status",
    "get_config",
    "check_vault",
    "set_vault",
    "save_settings",
    "list_profiles",
    "add_sa_profile",
    "start_oauth",
    "cancel_oauth",
    "delete_profile",
    "rename_profile",
    "set_profile_target",
    "bind_profile",
    "validate_profile",
    "preview_resync",
    "run_resync",
    "confirm_deletions",
    "sync_now",
    "open_obsidian",
    "list_runs",
    "read_run_log",
    "open_log_dir",
    "pick_folder",
    "pick_key_file",
    "open_external",
    "open_update",
    "prelaunch_action",
    "finish_onboarding",
    "quit_app",
    "hide_window",
    "route_ready",
];

fn main() {
    // OAuth clients embedded in release builds (accounts/oauth_clients.rs).
    for v in [
        "OGL_GOOGLE_CLIENT_ID",
        "OGL_GOOGLE_CLIENT_SECRET",
        "OGL_DROPBOX_APP_KEY",
        "OGL_DROPBOX_APP_SECRET",
    ] {
        println!("cargo:rerun-if-env-changed={v}");
    }
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )
    .expect("failed to run tauri-build");
}
