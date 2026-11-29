//! System tray icon and menu (tray-ui spec; design D13).

use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{TrayIcon, TrayIconBuilder};
use tauri::{AppHandle, Manager, Wry};

use crate::sync::classify::Outcome;
use crate::sync::coordinator::Status;

pub const TRAY_ID: &str = "main-tray";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayState {
    Ok,
    Syncing,
    Warning,
    Error,
}

/// Icon state and status text for a coordinator snapshot. Pure for unit tests.
pub fn describe(s: &Status) -> (TrayState, String) {
    if s.running.is_some() {
        return (TrayState::Syncing, "Syncing…".into());
    }
    if s.quitting {
        return (TrayState::Syncing, "Finishing sync…".into());
    }
    if let Some(e) = &s.engine_error {
        return (TrayState::Error, e.clone());
    }
    if s.paused.is_some() {
        return (TrayState::Error, "Sync paused — action required".into());
    }
    let Some(last) = &s.last else {
        return (TrayState::Ok, "Not synced yet".into());
    };
    let time = chrono::DateTime::parse_from_rfc3339(&last.started_at)
        .map(|t| t.with_timezone(&chrono::Local).format("%H:%M").to_string())
        .unwrap_or_default();
    match last.outcome {
        Outcome::Success if last.hazards.is_empty() => {
            (TrayState::Ok, format!("Last sync: {time} ✓"))
        }
        Outcome::Success => (
            TrayState::Warning,
            format!("Last sync: {time} — filename warnings"),
        ),
        Outcome::SuccessWithConflicts => {
            (TrayState::Warning, format!("Last sync: {time} — conflicts"))
        }
        Outcome::TransientError | Outcome::Cancelled => (
            TrayState::Warning,
            format!("Last sync failed: {time} — will retry"),
        ),
        Outcome::QuotaExceeded => (
            TrayState::Error,
            format!("Last sync failed: {time} — storage full"),
        ),
        _ => (
            TrayState::Error,
            format!("Last sync failed: {time} — needs attention"),
        ),
    }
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

pub struct TrayHandles {
    pub tray: TrayIcon<Wry>,
    pub status: MenuItem<Wry>,
    pub sync_now: MenuItem<Wry>,
}

pub fn build(app: &AppHandle) -> tauri::Result<TrayHandles> {
    let status = MenuItem::with_id(app, "status", "Starting…", false, None::<&str>)?;
    let sync_now = MenuItem::with_id(app, "sync_now", "Sync now", true, None::<&str>)?;
    let open = MenuItem::with_id(app, "open_obsidian", "Open Obsidian", true, None::<&str>)?;
    let settings = MenuItem::with_id(app, "settings", "Settings", true, None::<&str>)?;
    let logs = MenuItem::with_id(app, "logs", "Logs", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(
        app,
        &[&status, &sep, &sync_now, &open, &settings, &logs, &quit],
    )?;
    let tray = TrayIconBuilder::with_id(TRAY_ID)
        .icon(Image::from_bytes(icon_bytes(TrayState::Ok))?)
        .icon_as_template(cfg!(target_os = "macos"))
        .tooltip("Obsidian GDrive Launcher")
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, ev| crate::startup_flow::on_tray_menu(app, ev.id().as_ref()))
        .build(app)?;
    Ok(TrayHandles {
        tray,
        status,
        sync_now,
    })
}

pub fn update(app: &AppHandle, s: &Status) {
    let Some(h) = app.try_state::<TrayHandles>() else {
        return;
    };
    let (state, text) = describe(s);
    let _ = h.status.set_text(&text);
    // When action is needed the status entry links to the recovery screen.
    let _ = h
        .status
        .set_enabled(s.paused.is_some() || state == TrayState::Error);
    let _ = h.sync_now.set_enabled(
        s.paused.is_none() && s.engine_error.is_none() && s.initialized && !s.quitting,
    );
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
        })
    }

    #[test]
    fn states_and_text() {
        let mut s = Status {
            last: last(Outcome::Success),
            ..Default::default()
        };
        let (st, text) = describe(&s);
        assert_eq!(st, TrayState::Ok);
        assert!(
            text.starts_with("Last sync: ") && text.ends_with('✓'),
            "{text}"
        );
        s.running = Some("periodic".into());
        assert_eq!(describe(&s), (TrayState::Syncing, "Syncing…".into()));
        s.running = None;
        s.paused = Some(PauseReason::NeedsResync);
        s.last = last(Outcome::NeedsResync);
        assert_eq!(
            describe(&s),
            (TrayState::Error, "Sync paused — action required".into())
        );
        s.paused = None;
        s.last = last(Outcome::SuccessWithConflicts);
        assert_eq!(describe(&s).0, TrayState::Warning);
        s.last = last(Outcome::TransientError);
        assert_eq!(describe(&s).0, TrayState::Warning);
        s.last = last(Outcome::EngineError);
        let (st, text) = describe(&s);
        assert_eq!(st, TrayState::Error);
        assert!(text.starts_with("Last sync failed: ") && text.ends_with("needs attention"));
    }
}
