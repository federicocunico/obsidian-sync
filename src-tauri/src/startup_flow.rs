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
    });
    let (p1, p2) = (core.paths.clone(), core.paths.clone());
    let (c1, c2, c3) = (core.clone(), core.clone(), core.clone());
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
            if let Some(n) =
                notify::for_run(&job, &summary, consecutive_transient, &vault_name, &account)
            {
                // Notification clicks are not delivered on desktop; the route is remembered so
                // the next window open lands on the relevant screen.
                let route = match job.vault() {
                    Some(id) => format!("{}?vault={id}", n.route),
                    None => n.route.to_string(),
                };
                *core.pending_route.lock().unwrap() = Some(route);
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
                                "Version {} of Obsidian Manager is available.",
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
    match boot {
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
        let any_initialized = st.vaults.iter().any(|v| v.initialized);
        c.quit(st.obsidian_running && any_initialized, QUIT_BUDGET)
            .await;
    }
    if let Some(oauth) = core.oauth.lock().unwrap().as_ref() {
        oauth.cancel(Duration::from_secs(1));
    }
    log::info!("exiting");
    app.exit(0);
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
