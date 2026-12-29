//! Obsidian Manager backend (unofficial; not affiliated with Obsidian).

pub mod accounts;
pub mod app_state;
pub mod commands;
pub mod config;
pub mod deletion;
pub mod library;
pub mod notify;
pub mod obsidian;
pub mod rclone;
pub mod routes;
pub mod startup;
mod startup_flow;
pub mod sync;
pub mod tray;
pub mod update_check;

use std::sync::Arc;

use tauri::{Manager, RunEvent, WindowEvent};

use app_state::AppCore;
use config::store::AppPaths;
use rclone::runner::{sidecar_path, RcloneRunner};

pub fn run() {
    tauri::Builder::default()
        // Must be registered first so a second start hands over before anything else runs.
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            startup_flow::on_second_instance(app);
        }))
        .plugin(
            tauri_plugin_log::Builder::new()
                .level(log::LevelFilter::Info)
                .max_file_size(2_000_000)
                .rotation_strategy(tauri_plugin_log::RotationStrategy::KeepSome(5))
                .build(),
        )
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            let paths = AppPaths {
                config_dir: app.path().app_config_dir()?,
                data_dir: app.path().app_data_dir()?,
                log_dir: app.path().app_log_dir()?,
            };
            paths.ensure()?;
            let binary = sidecar_path().ok_or("cannot resolve the application directory")?;
            let runner = Arc::new(
                RcloneRunner::new(binary, paths.rclone_conf())
                    .with_pid_file(paths.data_dir.join("rclone.pids")),
            );
            let core = Arc::new(AppCore::new(paths, config::Config::default(), runner));
            app.manage(core.clone());
            let handles = tray::build(app.handle())?;
            app.manage(handles);
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(startup_flow::boot(handle, core));
            Ok(())
        })
        .on_window_event(|window, event| {
            // Closing a window hides it; the app stays resident in the tray.
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                startup_flow::hide_main(window.app_handle());
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_status,
            commands::get_config,
            commands::propose_local_folder,
            commands::check_local_folder,
            commands::add_vault,
            commands::remove_vault,
            commands::delete_vault,
            commands::cancel_delete,
            commands::resume_vault,
            commands::refresh_conflicts,
            commands::set_library_view,
            commands::set_theme,
            commands::set_vault_group,
            commands::save_vault_settings,
            commands::list_providers,
            commands::list_profiles,
            commands::add_sa_profile,
            commands::add_mega_profile,
            commands::start_oauth,
            commands::cancel_oauth,
            commands::delete_profile,
            commands::rename_profile,
            commands::set_account_root,
            commands::validate_profile,
            commands::list_remote,
            commands::drop_files,
            commands::preview_resync,
            commands::run_resync,
            commands::confirm_deletions,
            commands::sync_now,
            commands::retry_sync,
            commands::sync_all,
            commands::open_vault,
            commands::show_vault_folder,
            commands::list_runs,
            commands::read_run_log,
            commands::open_log_dir,
            commands::pick_folder,
            commands::pick_key_file,
            commands::open_external,
            commands::open_update,
            commands::check_update,
            commands::download_update,
            commands::cancel_update_download,
            commands::install_update,
            commands::set_update_prefs,
            commands::prelaunch_action,
            commands::finish_onboarding,
            commands::quit_app,
            commands::hide_window,
            commands::route_ready,
        ])
        .build(tauri::generate_context!())
        .expect("error while building the application")
        .run(|_app, event| match event {
            // Stay resident: only an explicit exit code (tray Quit, update restart) exits.
            RunEvent::ExitRequested {
                code: None, api, ..
            } => api.prevent_exit(),
            // A notification click or the Dock icon reopens the app (design D5).
            #[cfg(target_os = "macos")]
            RunEvent::Reopen { .. } => startup_flow::reopen(_app, "#/library"),
            _ => {}
        });
}

#[cfg(test)]
mod tests {
    /// Every registered command is allowed for the window, and nothing else.
    #[test]
    fn permission_set_matches_commands() {
        let lib = include_str!("lib.rs");
        let mut cmds: Vec<String> = lib
            .lines()
            .filter_map(|l| l.trim().strip_prefix("commands::"))
            .map(|c| format!("allow-{}", c.trim_end_matches(',').replace('_', "-")))
            .collect();
        cmds.sort();
        let toml = include_str!("../permissions/app-commands.toml");
        let mut allowed: Vec<String> = toml
            .split('"')
            .filter(|s| s.starts_with("allow-"))
            .map(String::from)
            .collect();
        allowed.sort();
        assert!(!cmds.is_empty());
        assert_eq!(cmds, allowed);
    }

    #[test]
    fn build_manifest_matches_commands() {
        let lib = include_str!("lib.rs");
        let mut cmds: Vec<&str> = lib
            .lines()
            .filter_map(|l| l.trim().strip_prefix("commands::"))
            .map(|c| c.trim_end_matches(','))
            .collect();
        cmds.sort();
        let build = include_str!("../build.rs");
        let list = build.split("];").next().unwrap();
        let mut manifest: Vec<&str> = list
            .lines()
            .filter_map(|l| l.trim().strip_prefix('"'))
            .map(|c| c.trim_end_matches("\","))
            .collect();
        manifest.sort();
        assert_eq!(cmds, manifest);
    }
}
