//! Runtime orchestration (design D12): boot → onboarding | update → pre-launch sync → launch →
//! resident; tray actions; quit; event fan-out to UI, tray and notifications.

use std::sync::Arc;
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_notification::NotificationExt;

use crate::app_state::{AppCore, Boot};
use crate::config::import::ImportOutcome;
use crate::config::store::{self, Loaded};
use crate::config::Theme;
use crate::obsidian::{monitor, registry};
use crate::startup::{self, BootDecision, VaultInit};
use crate::sync::coordinator::{self, CoordEvent, Hooks, Job, JobResult, SyncKind, SystemClock};
use crate::sync::engine::EngineExecutor;
use crate::update_check::{
    self, DownloadError, InstallKind, NextStep, UpdateCheckResult, UpdateFailed, UpdatePhase,
    UpdateProgress, UpdateVersion,
};
use crate::{notify, tray};

pub const QUIT_BUDGET: Duration = Duration::from_secs(60);

pub fn emit_boot(app: &AppHandle, core: &AppCore) {
    let b = core.boot.lock().unwrap().clone();
    let _ = app.emit("boot://changed", b);
}

fn set_boot(app: &AppHandle, core: &AppCore, b: Boot) {
    *core.boot.lock().unwrap() = b;
    emit_boot(app, core);
}

/// Show the single `main` window on a route (navigate + show + focus). An explicit route wins
/// over the latest notification's.
pub fn show_route(app: &AppHandle, route: &str) {
    let route = app
        .state::<Arc<AppCore>>()
        .routes
        .lock()
        .unwrap()
        .show(route);
    show_window(app, &route);
}

/// The app was reopened (a notification click activates it: a second launch on Windows, a
/// reopen on macOS): show the latest notification's screen, else `default`.
pub fn reopen(app: &AppHandle, default: &str) {
    let route = app
        .state::<Arc<AppCore>>()
        .routes
        .lock()
        .unwrap()
        .reopen(default);
    show_window(app, &route);
}

fn show_window(app: &AppHandle, route: &str) {
    let _ = app.emit("ui://navigate", route);
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
}

/// The native window frame follows the theme choice (appearance spec). `System` lets the OS
/// decide, and the webview's `prefers-color-scheme` follows the window theme.
pub fn apply_theme(app: &AppHandle, theme: Theme) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.set_theme(native_theme(theme));
    }
}

pub fn native_theme(theme: Theme) -> Option<tauri::Theme> {
    match theme {
        Theme::System => None,
        Theme::Light => Some(tauri::Theme::Light),
        Theme::Dark => Some(tauri::Theme::Dark),
    }
}

pub fn hide_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.hide();
    }
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Accessory);
}

/// Spawn the coordinator with the real executor and event fan-out.
pub fn start_coordinator(app: &AppHandle, core: &Arc<AppCore>) {
    if core.coord.get().is_some() {
        return;
    }
    let exec = Arc::new(EngineExecutor {
        engine: core.runner.clone(),
        provider: core.clone(),
        runlog: core.runlog.clone(),
        on_step: {
            let app = app.clone();
            Arc::new(move |s| {
                let _ = app.emit("validation://step", s);
            })
        },
        skips: Default::default(),
    });
    let (p1, p2) = (core.paths.clone(), core.paths.clone());
    let (c1, c2, c3, c4) = (core.clone(), core.clone(), core.clone(), core.clone());
    let app2 = app.clone();
    let hooks = Hooks {
        vaults: Box::new(move || AppCore::vault_order(&c3.config())),
        load_state: Box::new(move |id| store::load_vault_state(&p1, id).unwrap_or_default()),
        save_state: Box::new(move |id, s| {
            if let Err(e) = store::save_vault_state(&p2, id, s) {
                log::error!("could not save the state of vault {id}: {e}");
            }
        }),
        emit: Arc::new(move |ev| on_coord_event(&app2, ev)),
        interval: Box::new(move |id, open| {
            let min = c1
                .config()
                .vault(id)
                .map(|v| {
                    if open {
                        v.interval_min
                    } else {
                        v.closed_interval_min
                    }
                })
                .unwrap_or(crate::config::DEFAULT_INTERVAL_MIN);
            Duration::from_secs(min as u64 * 60)
        }),
        fingerprint: Box::new(move |id| c2.fingerprint(id)),
        // Vault-relative paths use `/`, which `Path::join` accepts on Windows too. An unknown
        // vault keeps its conflicts rather than losing them.
        conflict_copy_exists: Box::new(move |id, rel| {
            c4.config().vault(id).is_none_or(|v| {
                rel.split('/')
                    .fold(std::path::PathBuf::from(&v.local_path), |p, s| p.join(s))
                    .is_file()
            })
        }),
    };
    let handle = coordinator::spawn(
        exec,
        Arc::new(SystemClock),
        hooks,
        Duration::from_secs(30),
        crate::rclone::runner::Engine::engine_error(&*core.runner),
    );
    let _ = core.coord.set(handle.clone());
    // Obsidian process monitor → coordinator.
    let core2 = core.clone();
    monitor::spawn(
        monitor::SysinfoSource::default(),
        crate::obsidian::registry::FileRegistry::new(),
        monitor::POLL,
        move |t, running| {
            handle.set_obsidian_running(running);
            let ids = finals_for(&t, &core2.config());
            match &t {
                monitor::Transition::Closed { .. } => {
                    log::info!("Obsidian closed: final syncs for {ids:?}")
                }
                monitor::Transition::VaultClosed(p) if !ids.is_empty() => {
                    log::info!("vault closed in Obsidian ({p}): final sync for {ids:?}")
                }
                _ => {}
            }
            // Paused vaults are rejected by the coordinator.
            for id in ids {
                handle.submit(Job::Sync(id, SyncKind::Final));
            }
        },
    );
}

/// Vaults that get a final sync for a monitor transition, last used first (obsidian-launcher
/// spec: final sync on exit and when a vault window closes).
pub fn finals_for(t: &monitor::Transition, cfg: &crate::config::Config) -> Vec<String> {
    use crate::obsidian::registry::{same, CASE_INSENSITIVE};
    let matches = |id: &str, paths: &[String]| {
        cfg.vault(id).is_some_and(|v| {
            paths
                .iter()
                .any(|p| same(p, &v.local_path, CASE_INSENSITIVE))
        })
    };
    let order = AppCore::vault_order(cfg);
    match t {
        monitor::Transition::Started => vec![],
        monitor::Transition::VaultClosed(p) => {
            let one = [p.clone()];
            order.into_iter().filter(|id| matches(id, &one)).collect()
        }
        // Open set unknown: every vault, as before.
        monitor::Transition::Closed { session_open } if session_open.is_empty() => order,
        monitor::Transition::Closed { session_open } => order
            .into_iter()
            .filter(|id| matches(id, session_open))
            .collect(),
    }
}

fn on_coord_event(app: &AppHandle, ev: CoordEvent) {
    match ev {
        CoordEvent::StatusChanged(s) => {
            tray::update(app, &s);
            let _ = app.emit("status://changed", s);
        }
        CoordEvent::Progress(p) => {
            let _ = app.emit("sync://progress", p);
        }
        CoordEvent::RunFinished {
            job,
            summary,
            consecutive_transient,
        } => {
            let core = app.state::<Arc<AppCore>>();
            let cfg = core.config();
            let vault = job.vault().and_then(|id| cfg.vault(id));
            let vault_name = vault.map(|v| v.name.clone()).unwrap_or_default();
            let account = vault
                .and_then(|v| cfg.account(&v.account_id))
                .map(|p| p.label.clone())
                .unwrap_or_default();
            for n in
                notify::all_for_run(&job, &summary, consecutive_transient, &vault_name, &account)
            {
                // Notification clicks are not delivered on desktop: a click reopens the app,
                // which then shows this route (design D5).
                let route = match job.vault() {
                    Some(id) => format!("{}?vault={id}", n.route),
                    None => n.route.to_string(),
                };
                core.routes.lock().unwrap().notified(route);
                if let Err(e) = app
                    .notification()
                    .builder()
                    .title(&n.title)
                    .body(&n.body)
                    .show()
                {
                    log::warn!("notification failed: {e}");
                }
            }
            let _ = app.emit("run://finished", (job.vault().map(String::from), summary));
        }
        CoordEvent::TickSkipped(_) => {}
    }
}

// ---- In-app updates (updater-ci spec) ------------------------------------------------------

fn updates_dir(core: &AppCore) -> std::path::PathBuf {
    core.paths.data_dir.join(update_check::DIR)
}

fn auto_download(core: &AppCore) -> bool {
    core.config.read().unwrap().updates.auto_download
}

/// Send the current update state to the UI.
pub fn emit_update(app: &AppHandle, core: &AppCore) {
    if let Some(s) = core.updates.status(auto_download(core)) {
        let _ = app.emit("update://available", s);
    }
}

/// One system notification per version: when it is ready to install with automatic download,
/// when it is found otherwise.
fn notify_update(app: &AppHandle, core: &AppCore, version: &str, ready: bool) {
    if !core.updates.should_notify(version) {
        return;
    }
    let (title, body) = if ready {
        (
            "Update ready",
            format!("Version {version} of Obsidian Manager is ready to install."),
        )
    } else {
        (
            "Update available",
            format!("Version {version} of Obsidian Manager is available."),
        )
    };
    let _ = app.notification().builder().title(title).body(body).show();
}

/// Check GitHub now and act on the answer: mark an already downloaded installer ready, start
/// the download (automatic download on), or only announce the version.
pub async fn refresh_update(app: &AppHandle, core: &Arc<AppCore>) -> UpdateCheckResult {
    let current = app.package_info().version.to_string();
    let info = match update_check::check(&current, InstallKind::detect()).await {
        Err(message) => return UpdateCheckResult::Failed { message },
        Ok(None) => {
            core.updates.found(None);
            return UpdateCheckResult::UpToDate { current };
        }
        Ok(Some(info)) => info,
    };
    log::info!("update available: {}", info.version);
    let version = info.version.clone();
    let installer = info.installer.clone();
    core.updates.found(Some(info));
    let phase = core.updates.phase();
    let busy = matches!(
        phase,
        Some(UpdatePhase::Downloading { .. } | UpdatePhase::Installing)
    );
    if !busy {
        let dir = updates_dir(core);
        let already = match installer {
            Some(inst) => tauri::async_runtime::spawn_blocking(move || {
                update_check::is_downloaded(&dir, &inst)
            })
            .await
            .unwrap_or(false),
            None => false,
        };
        let auto = auto_download(core);
        match update_check::next_step(
            auto,
            core.updates
                .info(&version)
                .is_some_and(|i| i.installer.is_some()),
            already,
            update_check::RELEASE_BUILD,
        ) {
            NextStep::MarkReady => {
                core.updates.set_phase(&version, UpdatePhase::Ready);
                if auto {
                    notify_update(app, core, &version, true);
                }
            }
            NextStep::Download => {
                if let Err(e) = start_update_download(app, core, &version) {
                    log::warn!("update download not started: {e}");
                }
            }
            NextStep::Announce => notify_update(app, core, &version, false),
        }
    }
    emit_update(app, core);
    match core.updates.status(auto_download(core)) {
        Some(status) => UpdateCheckResult::Available { status },
        None => UpdateCheckResult::UpToDate { current },
    }
}

/// Download the installer of `version` in the background. Progress and outcome reach the UI
/// as `update://progress`, `update://ready` and `update://failed`.
pub fn start_update_download(
    app: &AppHandle,
    core: &Arc<AppCore>,
    version: &str,
) -> Result<(), String> {
    if !update_check::RELEASE_BUILD {
        return Err("Updates are installed only in release builds".into());
    }
    let info = core
        .updates
        .info(version)
        .ok_or("Check for updates again")?;
    let inst = info.installer.ok_or("No installer for this computer")?;
    if !update_check::allowed_download_url(&inst.url) {
        return Err("Unexpected download link".into());
    }
    if !core.updates.begin_download() {
        return Err("The update is already downloading".into());
    }
    core.updates.set_phase(
        version,
        UpdatePhase::Downloading {
            done: 0,
            total: inst.size,
        },
    );
    emit_update(app, core);
    let (app, core, version) = (app.clone(), core.clone(), version.to_string());
    tauri::async_runtime::spawn(async move {
        let cancel = core.updates.cancel_flag();
        let dest = updates_dir(&core).join(&inst.name);
        let mut last = std::time::Instant::now() - Duration::from_secs(1);
        let mut progress = |done: u64| {
            if last.elapsed() >= update_check::PROGRESS_EVERY || done >= inst.size {
                last = std::time::Instant::now();
                let total = inst.size;
                core.updates
                    .set_phase(&version, UpdatePhase::Downloading { done, total });
                let _ = app.emit(
                    "update://progress",
                    UpdateProgress {
                        version: version.clone(),
                        done,
                        total,
                    },
                );
            }
        };
        let res = match update_check::client(None) {
            Err(e) => Err(DownloadError::Failed(e)),
            Ok(client) => {
                update_check::download(
                    &client,
                    &inst.url,
                    &dest,
                    inst.size,
                    &inst.sha256,
                    &update_check::BACKOFF,
                    &cancel,
                    &mut progress,
                )
                .await
            }
        };
        match res {
            Ok(()) => {
                log::info!("update {version} downloaded and verified");
                core.updates.set_phase(&version, UpdatePhase::Ready);
                let _ = app.emit(
                    "update://ready",
                    UpdateVersion {
                        version: version.clone(),
                    },
                );
                if auto_download(&core) {
                    notify_update(&app, &core, &version, true);
                }
            }
            Err(e) => {
                let cancelled = e == DownloadError::Cancelled;
                let message = e.message();
                log::warn!("update {version}: {message}");
                core.updates.set_phase(
                    &version,
                    UpdatePhase::Failed {
                        message: message.clone(),
                        cancelled,
                    },
                );
                let _ = app.emit(
                    "update://failed",
                    UpdateFailed {
                        version: version.clone(),
                        message,
                        cancelled,
                    },
                );
            }
        }
        core.updates.end_download();
    });
    Ok(())
}

/// "Restart to update": verify the downloaded installer again, finish the work as on Quit,
/// start the installer and exit. If the installer cannot start, the app keeps running.
pub async fn install_update(
    app: &AppHandle,
    core: &Arc<AppCore>,
    version: &str,
) -> Result<(), String> {
    if !update_check::RELEASE_BUILD {
        return Err("Updates are installed only in release builds".into());
    }
    let info = core
        .updates
        .info(version)
        .ok_or("Check for updates again")?;
    let inst = info.installer.ok_or("No installer for this computer")?;
    let kind = info.install_kind.ok_or("No installer for this computer")?;
    if core.updates.phase() != Some(UpdatePhase::Ready) {
        return Err("The update is not downloaded yet".into());
    }
    let dir = updates_dir(core);
    let file = dir.join(&inst.name);
    let ok = {
        let inst = inst.clone();
        tauri::async_runtime::spawn_blocking(move || update_check::is_downloaded(&dir, &inst))
            .await
            .unwrap_or(false)
    };
    if !ok {
        let _ = std::fs::remove_file(&file);
        core.updates.set_phase(version, UpdatePhase::Available);
        emit_update(app, core);
        return Err("The downloaded update is damaged and was deleted: download it again".into());
    }
    core.updates.set_phase(version, UpdatePhase::Installing);
    let _ = app.emit(
        "update://installing",
        UpdateVersion {
            version: version.to_string(),
        },
    );
    log::info!("installing update {version}: finishing work first");
    finish_work(app).await;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    if let Err(e) = update_check::launch(&update_check::launch_command(kind, &file, &exe)) {
        log::error!("{e}");
        if let Some(c) = core.coord.get() {
            c.resume();
        }
        core.updates.set_phase(version, UpdatePhase::Ready);
        emit_update(app, core);
        return Err(e);
    }
    log::info!("update installer started, exiting");
    // Reply to the UI first, then exit (through RunEvent::Exit).
    let handle = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(400));
        handle.exit(0);
    });
    Ok(())
}

/// Check GitHub for a newer release now and then once a day, after deleting installers of the
/// installed or older versions. Never blocks syncing.
pub fn spawn_update_checks(app: AppHandle, core: Arc<AppCore>) {
    tauri::async_runtime::spawn(async move {
        let current = app.package_info().version.to_string();
        let dir = updates_dir(&core);
        let removed =
            tauri::async_runtime::spawn_blocking(move || update_check::cleanup(&dir, &current))
                .await
                .unwrap_or(0);
        if removed > 0 {
            log::info!("deleted {removed} installer(s) of installed versions");
        }
        loop {
            if let UpdateCheckResult::Failed { message } = refresh_update(&app, &core).await {
                log::warn!("update check failed: {message}");
            }
            tokio::time::sleep(update_check::RECHECK_EVERY).await;
        }
    });
}

/// Import a v0.1 installation once, when there is no configuration yet (app-identity spec).
fn import_legacy(core: &AppCore) -> Option<String> {
    if core.paths.config_json().exists() {
        return None;
    }
    let old = crate::config::import::legacy_paths(&core.paths)?;
    match crate::config::import::import_v01(&old, &core.paths) {
        ImportOutcome::Nothing => None,
        ImportOutcome::Imported { vault } => {
            log::info!("imported the v0.1 configuration as vault {vault:?}");
            None
        }
        ImportOutcome::Failed { reason } => {
            log::error!("v0.1 import failed: {reason}");
            Some(format!(
                "The settings of the previous version could not be imported ({reason}). Your files were not touched; connect your account again."
            ))
        }
    }
}

/// Initial boot.
pub async fn boot(app: AppHandle, core: Arc<AppCore>) {
    spawn_update_checks(app.clone(), core.clone());
    if let Err(e) = core.runner.probe().await {
        log::error!("{e}");
    }
    let import_notice = import_legacy(&core);
    let mut loaded = store::load_config(&core.paths).unwrap_or(Loaded::Missing);
    if let Loaded::Ok(c) = &mut loaded {
        // Dates added before this version: estimate once, then persist with the rest below.
        crate::library::backfill_added_at(c, |id| core.paths.vault_dir(id));
        for v in &c.vaults {
            if let Ok(mut st) = store::load_vault_state(&core.paths, &v.id) {
                if st.backfill_last_success() {
                    let _ = store::save_vault_state(&core.paths, &v.id, &st);
                }
            }
        }
    }
    if let Loaded::Ok(c) = &loaded {
        // Regenerate the filters files and rclone.conf from config.json (keeping stored
        // secrets), so a deleted or outdated generated file never breaks a run.
        if let Err(e) = core.persist(c.clone(), None).await {
            log::error!("could not regenerate generated config files: {e}");
            *core.config.write().unwrap() = c.clone();
        }
        // Before the window is first shown (appearance spec: no light flash).
        apply_theme(&app, c.appearance.theme);
    }
    let decision = startup::decide(&loaded, |id| {
        let st = store::load_vault_state(&core.paths, id).unwrap_or_default();
        let fp = core.fingerprint(id);
        VaultInit {
            initialized: st.is_initialized_for(fp.as_deref()),
            stale: st.initialized,
        }
    });
    start_coordinator(&app, &core);
    match decision {
        BootDecision::Onboarding {
            step,
            vault,
            notice,
        } => {
            let decision = BootDecision::Onboarding {
                step,
                vault,
                notice: notice.or(import_notice),
            };
            set_boot(&app, &core, Boot::Onboarding { decision });
            show_route(&app, "#/wizard");
        }
        BootDecision::Launch {
            vault,
            needs_resync,
        } => {
            if !needs_resync.is_empty() {
                log::info!("vaults waiting for their initial sync: {needs_resync:?}");
            }
            prelaunch_and_open(app.clone(), core.clone(), vault.clone()).await;
            // The other vaults are synced afterwards in the background.
            if let Some(c) = core.coord.get() {
                for id in AppCore::vault_order(&core.config()) {
                    if id != vault && !needs_resync.contains(&id) {
                        c.submit(Job::Sync(id, SyncKind::Manual));
                    }
                }
            }
        }
    }
}

/// Pre-launch sync of a vault, then open Obsidian on it; on failure, show the decision screen.
pub async fn prelaunch_and_open(app: AppHandle, core: Arc<AppCore>, vault: String) {
    show_route(&app, &format!("#/status?vault={vault}"));
    // Already syncing this vault to open it: that run opens Obsidian once.
    let Some(_launching) = core.prelaunching.begin(&vault) else {
        return;
    };
    set_boot(
        &app,
        &core,
        Boot::Syncing {
            vault: vault.clone(),
        },
    );
    let res = core
        .coord()
        .request(Job::Sync(vault.clone(), SyncKind::PreLaunch))
        .await;
    let summary = match res {
        JobResult::Run(s) => s,
        JobResult::Rejected(r) => {
            // Paused (needs resync, safety stop, settings changed…) or not configured: never
            // open Obsidian automatically; the recovery screen explains what to do.
            log::warn!("pre-launch sync of {vault} rejected: {r:?}");
            set_boot(&app, &core, Boot::Resident);
            show_route(&app, &format!("#/recovery?vault={vault}"));
            return;
        }
        _ => return,
    };
    if summary.outcome.is_success() {
        set_boot(&app, &core, Boot::Launching);
        match crate::commands::open_obsidian_now(&app, &core, &vault) {
            Ok(r) if r.opened && r.registration != registry::Registration::NotRegistered => {
                set_boot(&app, &core, Boot::Resident);
                hide_main(&app);
            }
            Ok(r) => {
                // Not installed or not registered: the status view shows the guidance. The
                // result travels with the event: asking the backend again would start another
                // pre-launch sync.
                set_boot(&app, &core, Boot::Resident);
                let _ = app.emit("obsidian://guidance", r);
            }
            Err(e) => {
                log::error!("{e}");
                set_boot(&app, &core, Boot::Resident);
            }
        }
    } else {
        set_boot(
            &app,
            &core,
            Boot::Decision {
                vault,
                summary: Box::new(summary),
            },
        );
    }
}

/// The last used vault that can sync, if any.
fn launch_target(core: &AppCore) -> Option<String> {
    let st = core.coord.get()?.status();
    AppCore::vault_order(&core.config())
        .into_iter()
        .find(|id| st.vault(id).is_some_and(|v| v.initialized))
}

fn is_obsidian_running(core: &AppCore) -> bool {
    core.coord
        .get()
        .map(|c| c.status().obsidian_running)
        .unwrap_or(false)
}

/// Second launch from the shortcut while resident: library when Obsidian runs, otherwise the
/// pre-launch sync of the last used vault.
pub fn on_second_instance(app: &AppHandle) {
    let core = app.state::<Arc<AppCore>>().inner().clone();
    let boot = core.boot.lock().unwrap().clone();
    let notified = core.routes.lock().unwrap().has_notification();
    match boot {
        // A toast click on Windows launches the app again: show what the notification is about.
        Boot::Resident if notified => reopen(app, "#/library"),
        Boot::Resident => {
            if is_obsidian_running(&core) {
                show_route(app, "#/library");
            } else if let Some(v) = launch_target(&core) {
                tauri::async_runtime::spawn(prelaunch_and_open(app.clone(), core, v));
            } else {
                show_route(app, "#/library");
            }
        }
        Boot::Onboarding { .. } => show_route(app, "#/wizard"),
        _ => show_route(app, "#/status"),
    }
}

pub fn on_tray_menu(app: &AppHandle, id: &str) {
    let core = app.state::<Arc<AppCore>>().inner().clone();
    if let Some(rest) = id.strip_prefix("vault:") {
        let Some((vault, action)) = rest.rsplit_once(':') else {
            return;
        };
        let vault = vault.to_string();
        match action {
            "status" => show_route(app, &format!("#/recovery?vault={vault}")),
            "sync" => {
                if let Some(c) = core.coord.get() {
                    c.submit(Job::Sync(vault, SyncKind::Manual));
                }
            }
            "open" => {
                if is_obsidian_running(&core) {
                    if let Err(e) = crate::commands::open_obsidian_now(app, &core, &vault) {
                        log::warn!("{e}");
                    }
                } else {
                    tauri::async_runtime::spawn(prelaunch_and_open(app.clone(), core, vault));
                }
            }
            _ => {}
        }
        return;
    }
    match id {
        "status" => show_route(app, "#/library"),
        "sync_all" => {
            if let Some(c) = core.coord.get() {
                let st = c.status();
                for v in AppCore::vault_order(&core.config()) {
                    if st
                        .vault(&v)
                        .is_some_and(|s| s.paused.is_none() && s.initialized)
                    {
                        c.submit(Job::Sync(v, SyncKind::Manual));
                    }
                }
            }
        }
        "manager" => show_route(app, "#/library"),
        "logs" => show_route(app, "#/logs"),
        "quit" => {
            let app = app.clone();
            tauri::async_runtime::spawn(quit(app));
        }
        _ => {}
    }
}

/// Quit semantics (tray-ui spec): final sync if Obsidian runs, wait ≤ 60 s for an active run
/// ("Finishing sync…"), terminate after the timeout, log, exit.
pub async fn quit(app: AppHandle) {
    finish_work(&app).await;
    log::info!("exiting");
    app.exit(0);
}

/// Quit semantics without the exit (tray Quit and "Restart to update"): running syncs finish
/// within the quit budget, a final sync runs when Obsidian is open, OAuth is cancelled.
pub async fn finish_work(app: &AppHandle) {
    let core = app.state::<Arc<AppCore>>().inner().clone();
    if let Some(c) = core.coord.get() {
        let st = c.status();
        if st.running.is_some() {
            show_route(app, "#/status");
        }
        log::info!(
            "quit requested (running: {:?}, obsidian: {})",
            st.running,
            st.obsidian_running
        );
        let any_initialized = st.vaults.iter().any(|v| v.initialized);
        c.quit(st.obsidian_running && any_initialized, QUIT_BUDGET)
            .await;
    }
    if let Some(oauth) = core.oauth.lock().unwrap().as_ref() {
        oauth.cancel(Duration::from_secs(1));
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::obsidian::monitor::Transition;

    #[test]
    fn theme_choice_maps_to_the_native_window_theme() {
        assert_eq!(native_theme(Theme::System), None);
        assert_eq!(native_theme(Theme::Light), Some(tauri::Theme::Light));
        assert_eq!(native_theme(Theme::Dark), Some(tauri::Theme::Dark));
    }

    fn cfg() -> crate::config::Config {
        serde_json::from_str(
            r#"{"schema_version":2,"last_used_vault":"p","vaults":[
              {"id":"l","name":"Lavoro","account_id":"a","remote_path":"O/L","local_path":"C:\\Docs\\Lavoro"},
              {"id":"p","name":"Personale","account_id":"a","remote_path":"O/P","local_path":"C:\\Docs\\Personale"},
              {"id":"x","name":"Archivio","account_id":"a","remote_path":"O/X","local_path":"C:\\Docs\\Archivio"}]}"#,
        )
        .unwrap()
    }

    #[test]
    fn finals_only_for_open_vaults_with_fallback_to_all() {
        let c = cfg();
        let closed = |p: &[&str]| Transition::Closed {
            session_open: p.iter().map(|s| s.to_string()).collect(),
        };
        assert_eq!(finals_for(&closed(&[r"C:\Docs\Lavoro"]), &c), vec!["l"]);
        assert_eq!(finals_for(&closed(&[]), &c), vec!["p", "l", "x"]);
        assert_eq!(
            finals_for(&closed(&[r"C:\Docs\Lavoro", r"C:\Docs\Personale"]), &c),
            vec!["p", "l"]
        );
        assert!(finals_for(&Transition::Started, &c).is_empty());
    }

    #[test]
    fn vault_window_close_syncs_only_library_vaults() {
        let c = cfg();
        assert_eq!(
            finals_for(&Transition::VaultClosed(r"C:\Docs\Personale".into()), &c),
            vec!["p"]
        );
        assert!(finals_for(&Transition::VaultClosed(r"C:\Docs\Scratch".into()), &c).is_empty());
    }
}
