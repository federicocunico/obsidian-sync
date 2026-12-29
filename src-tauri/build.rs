// The app's own IPC commands are listed here so that each one gets an `allow-*` permission and
// the capability in `capabilities/default.json` can grant exactly these (design D13).
// Keep in sync with `invoke_handler` in src/lib.rs (checked by `build_manifest_matches_commands`).
const COMMANDS: &[&str] = &[
    "get_status",
    "get_config",
    "propose_local_folder",
    "check_local_folder",
    "add_vault",
    "remove_vault",
    "delete_vault",
    "cancel_delete",
    "resume_vault",
    "refresh_conflicts",
    "set_library_view",
    "set_vault_group",
    "set_theme",
    "save_vault_settings",
    "list_providers",
    "list_profiles",
    "add_sa_profile",
    "add_mega_profile",
    "start_oauth",
    "cancel_oauth",
    "delete_profile",
    "rename_profile",
    "set_account_root",
    "validate_profile",
    "list_remote",
    "drop_files",
    "preview_resync",
    "run_resync",
    "confirm_deletions",
    "sync_now",
    "retry_sync",
    "sync_all",
    "open_vault",
    "show_vault_folder",
    "list_runs",
    "read_run_log",
    "open_log_dir",
    "pick_folder",
    "pick_key_file",
    "open_external",
    "open_update",
    "check_update",
    "download_update",
    "cancel_update_download",
    "install_update",
    "set_update_prefs",
    "prelaunch_action",
    "finish_onboarding",
    "quit_app",
    "hide_window",
    "route_ready",
];

fn main() {
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )
    .expect("failed to run tauri-build");
}
