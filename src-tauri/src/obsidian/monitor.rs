//! Obsidian process monitor (design D11): poll every 5 s, exact main-executable match, closed
//! only after two consecutive absent polls.

use std::time::Duration;

pub const POLL: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MonState {
    Unknown,
    Running,
    AbsentOnce,
    Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transition {
    /// Obsidian appeared (start periodic syncing).
    Started,
    /// Running → Closed confirmed (send a Final request).
    Closed,
}

#[derive(Debug, Clone)]
pub struct Monitor {
    pub state: MonState,
}

impl Default for Monitor {
    fn default() -> Self {
        Self {
            state: MonState::Unknown,
        }
    }
}

impl Monitor {
    pub fn is_running(&self) -> bool {
        matches!(self.state, MonState::Running | MonState::AbsentOnce)
    }

    /// Feed one poll result.
    pub fn observe(&mut self, present: bool) -> Option<Transition> {
        use MonState::*;
        let (next, t) = match (self.state, present) {
            (Unknown | Closed, true) => (Running, Some(Transition::Started)),
            (Unknown, false) => (Closed, None),
            (Closed, false) => (Closed, None),
            (Running | AbsentOnce, true) => (Running, None),
            (Running, false) => (AbsentOnce, None),
            (AbsentOnce, false) => (Closed, Some(Transition::Closed)),
        };
        self.state = next;
        t
    }
}

/// Is `name` Obsidian's main executable (not a helper process)?
pub fn is_obsidian_main(name: &str) -> bool {
    if cfg!(windows) {
        name.eq_ignore_ascii_case("Obsidian.exe")
    } else if cfg!(target_os = "macos") {
        name == "Obsidian"
    } else {
        name == "obsidian" || name == "Obsidian"
    }
}

/// Source of process names (sysinfo in production, a fake in tests).
pub trait ProcessSource: Send + 'static {
    fn obsidian_present(&mut self) -> bool;
}

pub struct SysinfoSource {
    sys: sysinfo::System,
}

impl Default for SysinfoSource {
    fn default() -> Self {
        Self {
            sys: sysinfo::System::new(),
        }
    }
}

impl ProcessSource for SysinfoSource {
    fn obsidian_present(&mut self) -> bool {
        use sysinfo::{ProcessRefreshKind, ProcessesToUpdate};
        self.sys.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing(),
        );
        self.sys
            .processes()
            .values()
            .any(|p| is_obsidian_main(&p.name().to_string_lossy()))
    }
}

/// One-off check, outside the monitor loop: is Obsidian running right now?
pub fn obsidian_running_now() -> bool {
    SysinfoSource::default().obsidian_present()
}

/// Run the monitor loop on a blocking thread, calling `on` for every transition.
pub fn spawn<S: ProcessSource>(
    mut src: S,
    poll: Duration,
    on: impl Fn(Transition, bool) + Send + 'static,
) {
    std::thread::Builder::new()
        .name("obsidian-monitor".into())
        .spawn(move || {
            let mut m = Monitor::default();
            loop {
                let present = src.obsidian_present();
                if let Some(t) = m.observe(present) {
                    on(t, m.is_running());
                }
                std::thread::sleep(poll);
            }
        })
        .expect("spawn monitor thread");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(seq: &[bool]) -> Vec<Option<Transition>> {
        let mut m = Monitor::default();
        seq.iter().map(|p| m.observe(*p)).collect()
    }

    #[test]
    fn started_outside_launcher_detected_on_first_poll() {
        assert_eq!(feed(&[false, true]), vec![None, Some(Transition::Started)]);
    }

    #[test]
    fn brief_restart_does_not_trigger_final() {
        let t = feed(&[true, false, true, true]);
        assert!(!t.contains(&Some(Transition::Closed)));
    }

    #[test]
    fn two_absent_polls_close_exactly_once() {
        let t = feed(&[true, true, false, false, false, false]);
        assert_eq!(
            t.iter().filter(|x| **x == Some(Transition::Closed)).count(),
            1
        );
        assert_eq!(t[3], Some(Transition::Closed));
    }

    #[test]
    fn never_running_never_closes() {
        assert!(feed(&[false, false, false]).iter().all(|t| t.is_none()));
    }

    #[test]
    fn main_executable_match() {
        if cfg!(target_os = "macos") {
            assert!(is_obsidian_main("Obsidian"));
            assert!(!is_obsidian_main("Obsidian Helper (Renderer)"));
            assert!(!is_obsidian_main("Obsidian Helper"));
        }
        if cfg!(windows) {
            assert!(is_obsidian_main("Obsidian.exe"));
            assert!(is_obsidian_main("obsidian.exe"));
            assert!(!is_obsidian_main("ObsidianHelper.exe"));
        }
        assert!(!is_obsidian_main("obsidian-gdrive-launcher"));
        assert!(!is_obsidian_main("obsidian-manager"));
        assert!(!is_obsidian_main("Obsidian Manager"));
        assert!(!is_obsidian_main("Obsidian Manager.exe"));
    }

    struct Fake(std::collections::VecDeque<bool>);
    impl ProcessSource for Fake {
        fn obsidian_present(&mut self) -> bool {
            self.0.pop_front().unwrap_or(false)
        }
    }

    #[test]
    fn loop_reports_transitions() {
        let (tx, rx) = std::sync::mpsc::channel();
        spawn(
            Fake([true, true, false, false].into()),
            Duration::from_millis(5),
            move |t, r| {
                let _ = tx.send((t, r));
            },
        );
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            (Transition::Started, true)
        );
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            (Transition::Closed, false)
        );
    }
}
