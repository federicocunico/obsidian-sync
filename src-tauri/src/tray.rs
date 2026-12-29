//! System tray icon and menu: overall status, one submenu per vault (tray-ui spec).

use std::sync::{Arc, Mutex};
use tauri::image::Image;

use tauri::menu::{IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{TrayIcon, TrayIconBuilder};
use tauri::{AppHandle, Manager, Wry};

use crate::app_state::AppCore;
use crate::sync::classify::Outcome;
use crate::sync::coordinator::{Status, VaultStatus};

pub const TRAY_ID: &str = "main-tray";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayState {
    Ok,
    Syncing,
    Warning,
    Error,
}

fn severity(t: TrayState) -> u8 {
    match t {
        TrayState::Ok => 0,
        TrayState::Warning => 1,
        TrayState::Syncing => 2,
        TrayState::Error => 3,
    }
}

/// State and entry text of one vault, e.g. "Lavoro — 14:32 ✓". Pure for unit tests.
pub fn describe_vault(s: &Status, v: &VaultStatus, name: &str) -> (TrayState, String) {
    if s.running_vault.as_deref() == Some(v.id.as_str()) {
        return (TrayState::Syncing, format!("{name} — Syncing…"));
    }
    if v.paused.is_some() {
        return (
            TrayState::Error,
            format!("{name} — Sync paused — action required"),
        );
    }
    let Some(last) = &v.last else {
        return (TrayState::Ok, format!("{name} — not synced yet"));
    };
    let time = chrono::DateTime::parse_from_rfc3339(&last.started_at)
        .map(|t| t.with_timezone(&chrono::Local).format("%H:%M").to_string())
        .unwrap_or_default();
    // Unresolved conflicts keep the vault in the warning state after later successful runs
    // (conflict-tracking spec); more severe outcomes below still win.
    let conflicts = !v.unresolved_conflicts.is_empty();
    match last.outcome {
        Outcome::Success | Outcome::SuccessWithConflicts if conflicts => {
            (TrayState::Warning, format!("{name} — {time}, conflicts"))
        }
        // The run's conflicts were resolved since: it reads as a plain success.
        Outcome::Success | Outcome::SuccessWithConflicts
            if !last.hazards.iter().any(|h| h.is_warning()) =>
        {
            (TrayState::Ok, format!("{name} — {time} ✓"))
        }
        Outcome::Success | Outcome::SuccessWithConflicts => (
            TrayState::Warning,
            format!("{name} — {time}, filename warnings"),
        ),
        Outcome::TransientError | Outcome::Cancelled => (
            TrayState::Warning,
            format!("{name} — failed {time}, will retry"),
        ),
        Outcome::QuotaExceeded => (TrayState::Error, format!("{name} — storage full")),
        _ => (TrayState::Error, format!("{name} — needs attention")),
    }
}

/// Icon state (most severe among vaults) and overall status text. Pure for unit tests.
pub fn describe(s: &Status, name: &dyn Fn(&str) -> String) -> (TrayState, String) {
    if s.quitting {
        return (TrayState::Syncing, "Finishing sync…".into());
    }
    if let Some(e) = &s.engine_error {
        return (TrayState::Error, e.clone());
    }
    let states: Vec<TrayState> = s
        .vaults
        .iter()
        .map(|v| describe_vault(s, v, &name(&v.id)).0)
        .collect();
    let worst = states
        .iter()
        .copied()
        .max_by_key(|t| severity(*t))
        .unwrap_or(TrayState::Ok);
    let attention = states.iter().filter(|t| **t == TrayState::Error).count();
    let text = if attention > 0 {
        if attention == 1 {
            "1 vault needs attention".to_string()
        } else {
            format!("{attention} vaults need attention")
        }
    } else if s.running.is_some() {
        match s.running_vault.as_deref() {
            Some(v) => format!("Syncing {}…", name(v)),
            None => "Working…".into(),
        }
    } else if s.vaults.is_empty() {
        "No vaults yet".into()
    } else if worst == TrayState::Warning {
        "Some vaults have warnings".into()
    } else {
        "All vaults up to date".into()
    };
    (
        if attention > 0 {
            TrayState::Error
        } else {
            worst
        },
        text,
    )
}

fn icon_bytes(state: TrayState) -> &'static [u8] {
    #[cfg(target_os = "macos")]
    {
        match state {
            TrayState::Ok => include_bytes!("../icons/tray-ok-template.png"),
            TrayState::Syncing => include_bytes!("../icons/tray-syncing-template.png"),
            TrayState::Warning => include_bytes!("../icons/tray-warning-template.png"),
            TrayState::Error => include_bytes!("../icons/tray-error-template.png"),
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        match state {
            TrayState::Ok => include_bytes!("../icons/tray-ok.png"),
            TrayState::Syncing => include_bytes!("../icons/tray-syncing.png"),
            TrayState::Warning => include_bytes!("../icons/tray-warning.png"),
            TrayState::Error => include_bytes!("../icons/tray-error.png"),
        }
    }
}

struct VaultItems {
    id: String,
    status: MenuItem<Wry>,
    sync_now: MenuItem<Wry>,
}

pub struct TrayHandles {
    pub tray: TrayIcon<Wry>,
    inner: Mutex<Option<MenuHandles>>,
}

struct MenuHandles {
    /// (id, name) pairs the menu was built for.
    key: Vec<(String, String)>,
    status: MenuItem<Wry>,
    vaults: Vec<VaultItems>,
}

/// The vaults of the library as (id, name), last used first.
fn vault_names(app: &AppHandle) -> Vec<(String, String)> {
    let Some(core) = app.try_state::<Arc<AppCore>>() else {
        return vec![];
    };
    let cfg = core.config();
    AppCore::vault_order(&cfg)
        .into_iter()
        .filter_map(|id| cfg.vault(&id).map(|v| (id.clone(), v.name.clone())))
        .collect()
}

fn build_menu(
    app: &AppHandle,
    key: Vec<(String, String)>,
) -> tauri::Result<(Menu<Wry>, MenuHandles)> {
    let status = MenuItem::with_id(app, "status", "Starting…", false, None::<&str>)?;
    let mut items: Vec<Box<dyn IsMenuItem<Wry>>> = vec![
        Box::new(status.clone()),
        Box::new(PredefinedMenuItem::separator(app)?),
    ];
    let mut vaults = vec![];
    for (id, name) in &key {
        let st = MenuItem::with_id(app, format!("vault:{id}:status"), name, false, None::<&str>)?;
        let open = MenuItem::with_id(
            app,
            format!("vault:{id}:open"),
            "Open in Obsidian",
            true,
            None::<&str>,
        )?;
        let sync = MenuItem::with_id(
            app,
            format!("vault:{id}:sync"),
            "Sync now",
            true,
            None::<&str>,
        )?;
        let sub = Submenu::with_items(app, name, true, &[&st, &open, &sync])?;
        items.push(Box::new(sub));
        vaults.push(VaultItems {
            id: id.clone(),
            status: st,
            sync_now: sync,
        });
    }
    if !key.is_empty() {
        items.push(Box::new(PredefinedMenuItem::separator(app)?));
    }
    items.push(Box::new(MenuItem::with_id(
        app,
        "sync_all",
        "Sync all",
        !key.is_empty(),
        None::<&str>,
    )?));
    items.push(Box::new(MenuItem::with_id(
        app,
        "manager",
        "Open Obsidian Manager",
        true,
        None::<&str>,
    )?));
    items.push(Box::new(MenuItem::with_id(
        app,
        "logs",
        "Logs",
        true,
        None::<&str>,
    )?));
    items.push(Box::new(MenuItem::with_id(
        app,
        "quit",
        "Quit",
        true,
        None::<&str>,
    )?));
    let refs: Vec<&dyn IsMenuItem<Wry>> = items.iter().map(|b| b.as_ref()).collect();
    let menu = Menu::with_items(app, &refs)?;
    Ok((
        menu,
        MenuHandles {
            key,
            status,
            vaults,
        },
    ))
}

pub fn build(app: &AppHandle) -> tauri::Result<TrayHandles> {
    let (menu, handles) = build_menu(app, vault_names(app))?;
    let tray = TrayIconBuilder::with_id(TRAY_ID)
        .icon(Image::from_bytes(icon_bytes(TrayState::Ok))?)
        .icon_as_template(cfg!(target_os = "macos"))
        .tooltip("Obsidian Manager")
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, ev| crate::startup_flow::on_tray_menu(app, ev.id().as_ref()))
        .build(app)?;
    Ok(TrayHandles {
        tray,
        inner: Mutex::new(Some(handles)),
    })
}

pub fn update(app: &AppHandle, s: &Status) {
    let Some(h) = app.try_state::<TrayHandles>() else {
        return;
    };
    let names = vault_names(app);
    let mut guard = h.inner.lock().unwrap();
    // Rebuild the menu only when the library changed (adding/removing/renaming a vault).
    if guard.as_ref().map(|m| &m.key) != Some(&names) {
        match build_menu(app, names.clone()) {
            Ok((menu, handles)) => {
                let _ = h.tray.set_menu(Some(menu));
                *guard = Some(handles);
            }
            Err(e) => log::warn!("tray menu rebuild failed: {e}"),
        }
    }
    let Some(m) = guard.as_ref() else {
        return;
    };
    let name_of = |id: &str| {
        names
            .iter()
            .find(|(i, _)| i == id)
            .map(|(_, n)| n.clone())
            .unwrap_or_else(|| id.to_string())
    };
    let (state, text) = describe(s, &name_of);
    let _ = m.status.set_text(&text);
    // When action is needed the status entry opens the library.
    let _ = m.status.set_enabled(state == TrayState::Error);
    for item in &m.vaults {
        let Some(v) = s.vault(&item.id) else {
            continue;
        };
        let (vs, vtext) = describe_vault(s, v, &name_of(&item.id));
        let _ = item.status.set_text(&vtext);
        let _ = item.status.set_enabled(vs == TrayState::Error);
        let _ = item.sync_now.set_enabled(
            v.paused.is_none() && v.initialized && s.engine_error.is_none() && !s.quitting,
        );
    }
    if let Ok(img) = Image::from_bytes(icon_bytes(state)) {
        let _ = h.tray.set_icon(Some(img));
        #[cfg(target_os = "macos")]
        let _ = h.tray.set_icon_as_template(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::PauseReason;
    use crate::sync::classify::RunSummary;

    fn last(o: Outcome) -> Option<RunSummary> {
        Some(RunSummary {
            id: "i".into(),
            kind: "periodic".into(),
            started_at: "2026-11-29T14:32:00+00:00".into(),
            duration_ms: 1,
            outcome: o,
            cause: None,
            warnings: vec![],
            blocked: None,
            uploads: 0,
            downloads: 0,
            bytes: 0,
            conflicts: vec![],
            hazards: vec![],
            preview: None,
            log_file: "x".into(),
            newly_skipped: vec![],
            vault: None,
        })
    }

    fn vs(id: &str, o: Option<Outcome>) -> VaultStatus {
        VaultStatus {
            id: id.into(),
            last: o.and_then(last),
            initialized: true,
            ..Default::default()
        }
    }

    fn name(id: &str) -> String {
        match id {
            "l" => "Lavoro".into(),
            _ => "Personale".into(),
        }
    }

    #[test]
    fn vault_entries() {
        let s = Status::default();
        let (st, text) = describe_vault(&s, &vs("l", Some(Outcome::Success)), "Lavoro");
        assert_eq!(st, TrayState::Ok);
        assert!(
            text.starts_with("Lavoro — ") && text.ends_with('✓'),
            "{text}"
        );
        let mut p = vs("p", Some(Outcome::NeedsResync));
        p.paused = Some(PauseReason::NeedsResync);
        assert_eq!(
            describe_vault(&s, &p, "Personale"),
            (
                TrayState::Error,
                "Personale — Sync paused — action required".into()
            )
        );
        // Unresolved conflicts keep the warning after a later success, and clear with them.
        let c = crate::sync::accumulator::Conflict {
            path: "Note.md".into(),
            copies: vec!["Note.conflict1.md".into()],
        };
        for o in [Outcome::SuccessWithConflicts, Outcome::Success] {
            let mut v = vs("p", Some(o));
            v.unresolved_conflicts = vec![c.clone()];
            let (st, text) = describe_vault(&s, &v, "Lavoro");
            assert_eq!(st, TrayState::Warning);
            assert!(text.ends_with(", conflicts"), "{text}");
        }
        assert_eq!(
            describe_vault(&s, &vs("p", Some(Outcome::SuccessWithConflicts)), "P").0,
            TrayState::Ok
        );
        // A more severe outcome still wins over unresolved conflicts.
        let mut v = vs("p", Some(Outcome::EngineError));
        v.unresolved_conflicts = vec![c];
        assert_eq!(describe_vault(&s, &v, "P").0, TrayState::Error);
        assert_eq!(
            describe_vault(&s, &vs("p", Some(Outcome::EngineError)), "P").1,
            "P — needs attention"
        );
        let running = Status {
            running: Some("manual".into()),
            running_vault: Some("l".into()),
            ..Default::default()
        };
        assert_eq!(
            describe_vault(&running, &vs("l", None), "Lavoro"),
            (TrayState::Syncing, "Lavoro — Syncing…".into())
        );
    }

    #[test]
    fn overall_uses_most_severe_state() {
        let mut p = vs("p", Some(Outcome::NeedsResync));
        p.paused = Some(PauseReason::NeedsResync);
        let mut s = Status {
            vaults: vec![vs("l", Some(Outcome::Success)), p],
            ..Default::default()
        };
        assert_eq!(
            describe(&s, &name),
            (TrayState::Error, "1 vault needs attention".into())
        );
        s.vaults[1].paused = None;
        s.vaults[1].last = last(Outcome::Success);
        assert_eq!(
            describe(&s, &name),
            (TrayState::Ok, "All vaults up to date".into())
        );
        s.running = Some("periodic".into());
        s.running_vault = Some("l".into());
        assert_eq!(
            describe(&s, &name),
            (TrayState::Syncing, "Syncing Lavoro…".into())
        );
        s.running = None;
        s.running_vault = None;
        s.vaults[0].last = last(Outcome::TransientError);
        assert_eq!(describe(&s, &name).0, TrayState::Warning);
    }
}
