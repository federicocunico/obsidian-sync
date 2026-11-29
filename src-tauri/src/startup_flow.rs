//! Runtime orchestration (design D12): boot → onboarding | update → pre-launch sync → launch →
//! resident; tray actions; quit; event fan-out to UI, tray and notifications.

use std::sync::Arc;
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_notification::NotificationExt;

use crate::app_state::{AppCore, Boot};
use crate::config::store::{self, Loaded};
use crate::obsidian::{monitor, registry};
use crate::startup::{self, BootDecision};
use crate::sync::coordinator::{self, CoordEvent, Hooks, Job, JobResult, SyncKind, SystemClock};
use crate::sync::engine::EngineExecutor;
use crate::{notify, tray, update_check};

pub const QUIT_BUDGET: Duration = Duration::from_secs(60);

pub fn emit_boot(app: &AppHandle, core: &AppCore) {
    let b = core.boot.lock().unwrap().clone();
    let _ = app.emit("boot://changed", b);
}

fn set_boot(app: &AppHandle, core: &AppCore, b: Boot) {
    *core.boot.lock().unwrap() = b;
    emit_boot(app, core);
}

/// Show the single `main` window on a route (navigate + show + focus).
pub fn show_route(app: &AppHandle, route: &str) {
    let core = app.state::<Arc<AppCore>>();
    *core.pending_route.lock().unwrap() = Some(route.to_string());
    let _ = app.emit("ui://navigate", route);
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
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
    let state = store::load_state(&core.paths).unwrap_or_default();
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
    });
    let paths = core.paths.clone();
    let (c1, c2) = (core.clone(), core.clone());
    let app2 = app.clone();
    let hooks = Hooks {
        save_state: Box::new(move |s| {
            if let Err(e) = store::save_state(&paths, s) {
                log::error!("could not save state.json: {e}");
            }
        }),
        emit: Arc::new(move |ev| on_coord_event(&app2, ev)),
        interval: Box::new(move || Duration::from_secs(c1.config().sync.interval_min as u64 * 60)),
        fingerprint: Box::new(move || c2.fingerprint()),
    };
    let handle = coordinator::spawn(
        exec,
        Arc::new(SystemClock),
        hooks,
        state,
        Duration::from_secs(30),
        crate::rclone::runner::Engine::engine_error(&*core.runner),
    );
    let _ = core.coord.set(handle.clone());
    // Obsidian process monitor → coordinator.
    monitor::spawn(
        monitor::SysinfoSource::default(),
        monitor::POLL,
        move |t, running| {
            handle.set_obsidian_running(running);
            if t == monitor::Transition::Closed {
                log::info!("Obsidian closed: running final sync");
                handle.submit(Job::Sync(SyncKind::Final));
            }
        },
    );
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
            let account = cfg
                .vault
                .as_ref()
                .and_then(|v| crate::accounts::profiles::find(&cfg, &v.profile_id))
                .map(|p| p.label.clone())
                .unwrap_or_default();
            if let Some(n) = notify::for_run(&job, &summary, consecutive_transient, &account) {
                // Notification clicks are not delivered on desktop; the route is remembered so
                // the next window open (tray status entry) lands on the relevant screen.
                *core.pending_route.lock().unwrap() = Some(n.route.to_string());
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
            let _ = app.emit("run://finished", summary);
        }
        CoordEvent::TickSkipped => {}
    }
}

/// Check GitHub for a newer release now and then once a day. Never blocks syncing and never
/// installs anything: a newer version only shows a banner (and one notification).
pub fn spawn_update_checks(app: AppHandle, core: Arc<AppCore>) {
    tauri::async_runtime::spawn(async move {
        let current = app.package_info().version.to_string();
        let mut notified: Option<String> = None;
        loop {
            match update_check::check(&current).await {
                Ok(Some(info)) => {
                    log::info!("update available: {}", info.version);
                    if notified.as_deref() != Some(info.version.as_str()) {
                        let _ = app
                            .notification()
                            .builder()
                            .title("Update available")
                            .body(format!(
                                "Version {} of Obsidian GDrive Launcher is available.",
                                info.version
                            ))
                            .show();
                        notified = Some(info.version.clone());
                    }
                    *core.update_available.lock().unwrap() = Some(info.clone());
                    let _ = app.emit("update://available", info);
                }
                Ok(None) => {}
                Err(e) => log::warn!("update check failed: {e}"),
            }
            tokio::time::sleep(update_check::RECHECK_EVERY).await;
        }
    });
}

/// Initial boot.
pub async fn boot(app: AppHandle, core: Arc<AppCore>) {
    spawn_update_checks(app.clone(), core.clone());
    if let Err(e) = core.runner.probe().await {
        log::error!("{e}");
    }
    let loaded = store::load_config(&core.paths).unwrap_or(Loaded::Missing);
    if let Loaded::Ok(c) = &loaded {
        // Regenerate filters.txt and rclone.conf from config.json (keeping stored tokens), so
        // a deleted or outdated generated file never breaks a run.
        if let Err(e) = core.persist(c.clone(), None).await {
            log::error!("could not regenerate generated config files: {e}");
            *core.config.write().unwrap() = c.clone();
        }
    }
    let state = store::load_state(&core.paths).unwrap_or_default();
    let fp = match &loaded {
        Loaded::Ok(c) => AppCore::fingerprint_of(c),
        _ => None,
    };
    let decision = startup::decide(&loaded, &state, fp.as_deref());
    match decision {
        BootDecision::Onboarding { .. } => {
            start_coordinator(&app, &core);
            set_boot(&app, &core, Boot::Onboarding { decision });
            show_route(&app, "#/wizard");
        }
        BootDecision::Launch => {
            show_route(&app, "#/status");
            start_coordinator(&app, &core);
            prelaunch_and_open(app, core).await;
        }
    }
}

/// Pre-launch sync then open Obsidian; on failure, show the decision screen.
pub async fn prelaunch_and_open(app: AppHandle, core: Arc<AppCore>) {
    show_route(&app, "#/status");
    set_boot(&app, &core, Boot::Syncing);
    let res = core.coord().request(Job::Sync(SyncKind::PreLaunch)).await;
    let summary = match res {
        JobResult::Run(s) => s,
        JobResult::Rejected(r) => {
            // Paused (needs resync, safety stop, settings changed…) or not configured: never
            // open Obsidian automatically; the recovery screen explains what to do.
            log::warn!("pre-launch sync rejected: {r:?}");
            set_boot(&app, &core, Boot::Resident);
            show_route(&app, "#/recovery");
            return;
        }
        _ => return,
    };
    if summary.outcome.is_success() {
        set_boot(&app, &core, Boot::Launching);
        match crate::commands::open_obsidian_now(&app, &core) {
            Ok(r) if r.opened && r.registration != registry::Registration::NotRegistered => {
                set_boot(&app, &core, Boot::Resident);
                hide_main(&app);
            }
            Ok(_) => {
                // Not installed or not registered: the status view shows the guidance.
                set_boot(&app, &core, Boot::Resident);
                let _ = app.emit("obsidian://guidance", ());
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
                summary: Box::new(summary),
            },
        );
    }
}

/// Second launch from the shortcut while resident.
pub fn on_second_instance(app: &AppHandle) {
    let core = app.state::<Arc<AppCore>>().inner().clone();
    let boot = core.boot.lock().unwrap().clone();
    match boot {
        Boot::Resident => {
            let obsidian_running = core
                .coord
                .get()
                .map(|c| c.status().obsidian_running)
                .unwrap_or(false);
            if obsidian_running {
                let _ = crate::commands::open_obsidian_now(app, &core);
            } else {
                tauri::async_runtime::spawn(prelaunch_and_open(app.clone(), core));
            }
        }
        Boot::Onboarding { .. } => show_route(app, "#/wizard"),
        _ => show_route(app, "#/status"),
    }
}

pub fn on_tray_menu(app: &AppHandle, id: &str) {
    let core = app.state::<Arc<AppCore>>().inner().clone();
    match id {
        "status" => show_route(app, "#/recovery"),
        "sync_now" => {
            if let Some(c) = core.coord.get() {
                c.submit(Job::Sync(SyncKind::Manual));
            }
        }
        "open_obsidian" => {
            let running = core
                .coord
                .get()
                .map(|c| c.status().obsidian_running)
                .unwrap_or(false);
            if running {
                let _ = crate::commands::open_obsidian_now(app, &core);
            } else if core.coord.get().is_some() && core.fingerprint().is_some() {
                tauri::async_runtime::spawn(prelaunch_and_open(app.clone(), core));
            } else {
                show_route(app, "#/wizard");
            }
        }
        "settings" => show_route(app, "#/settings"),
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
    let core = app.state::<Arc<AppCore>>().inner().clone();
    if let Some(c) = core.coord.get() {
        let st = c.status();
        if st.running.is_some() {
            show_route(&app, "#/status");
        }
        log::info!(
            "quit requested (running: {:?}, obsidian: {})",
            st.running,
            st.obsidian_running
        );
        c.quit(st.obsidian_running && st.initialized, QUIT_BUDGET)
            .await;
    }
    if let Some(oauth) = core.oauth.lock().unwrap().as_ref() {
        oauth.cancel(Duration::from_secs(1));
    }
    log::info!("exiting");
    app.exit(0);
}
