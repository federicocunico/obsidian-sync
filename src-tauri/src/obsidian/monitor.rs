//! Obsidian process monitor (design D11, D3 of vault-library-improvements): poll every 2 s,
//! exact main-executable match, closed only after two consecutive absent polls. While Obsidian
//! runs it also follows the per-vault `open` flags of `obsidian.json`, to notice a single vault
//! window closing and to know which vaults were open in the session.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use super::registry::RegistrySource;

pub const POLL: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MonState {
    Unknown,
    Running,
    AbsentOnce,
    Closed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Transition {
    /// Obsidian appeared (start periodic syncing).
    Started,
    /// Running → Closed confirmed (send Final requests). `session_open` lists the vault paths
    /// seen open while it ran; empty when the open flags could never be read.
    Closed { session_open: Vec<String> },
    /// One vault's window closed while Obsidian keeps running (its path in `obsidian.json`).
    VaultClosed(String),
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

/// Process-level transitions only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcTransition {
    Started,
    Closed,
}

impl Monitor {
    pub fn is_running(&self) -> bool {
        matches!(self.state, MonState::Running | MonState::AbsentOnce)
    }

    /// Feed one poll result.
    pub fn observe(&mut self, present: bool) -> Option<ProcTransition> {
        use MonState::*;
        let (next, t) = match (self.state, present) {
            (Unknown | Closed, true) => (Running, Some(ProcTransition::Started)),
            (Unknown, false) => (Closed, None),
            (Closed, false) => (Closed, None),
            (Running | AbsentOnce, true) => (Running, None),
            (Running, false) => (AbsentOnce, None),
            (AbsentOnce, false) => (Closed, Some(ProcTransition::Closed)),
        };
        self.state = next;
        t
    }
}

/// Follows the open flags across polls while Obsidian runs.
#[derive(Debug, Default)]
pub struct OpenTracker {
    open_now: HashSet<String>,
    /// Vaults that left the open set, with the number of polls they have been absent.
    leaving: HashMap<String, u8>,
    session_open: HashSet<String>,
}

impl OpenTracker {
    /// One poll while the process is confirmed running. `open` is `None` when the registry is
    /// unreadable (nothing changes then). Returns the vaults confirmed closed.
    pub fn observe(&mut self, open: Option<Vec<String>>) -> Vec<String> {
        let Some(open) = open else {
            return vec![];
        };
        let open: HashSet<String> = open.into_iter().collect();
        for p in &self.open_now {
            if !open.contains(p) {
                self.leaving.entry(p.clone()).or_insert(0);
            }
        }
        // Reopened (Obsidian reloading a vault): not a close.
        self.leaving.retain(|p, _| !open.contains(p));
        let mut closed = vec![];
        for (p, n) in self.leaving.iter_mut() {
            *n += 1;
            if *n >= 2 {
                closed.push(p.clone());
            }
        }
        for p in &closed {
            self.leaving.remove(p);
        }
        self.session_open.extend(open.iter().cloned());
        self.open_now = open;
        closed.sort();
        closed
    }

    /// End of an Obsidian session: hand over the session set and start afresh.
    pub fn finish(&mut self) -> Vec<String> {
        let mut s: Vec<String> = self.session_open.drain().collect();
        s.sort();
        self.open_now.clear();
        self.leaving.clear();
        s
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

/// One poll of the combined state machine; returns the transitions in order.
pub fn step(
    m: &mut Monitor,
    tracker: &mut OpenTracker,
    present: bool,
    reg: &mut impl RegistrySource,
) -> Vec<Transition> {
    let mut out = vec![];
    match m.observe(present) {
        Some(ProcTransition::Started) => {
            tracker.finish();
            out.push(Transition::Started);
        }
        Some(ProcTransition::Closed) => {
            out.push(Transition::Closed {
                session_open: tracker.finish(),
            });
            return out;
        }
        None => {}
    }
    // Open flags only count while the process is seen on this very poll.
    if m.state == MonState::Running {
        out.extend(
            tracker
                .observe(reg.open_paths())
                .into_iter()
                .map(Transition::VaultClosed),
        );
    }
    out
}

/// Run the monitor loop on a blocking thread, calling `on` for every transition.
pub fn spawn<S: ProcessSource, R: RegistrySource>(
    mut src: S,
    mut reg: R,
    poll: Duration,
    on: impl Fn(Transition, bool) + Send + 'static,
) {
    std::thread::Builder::new()
        .name("obsidian-monitor".into())
        .spawn(move || {
            let mut m = Monitor::default();
            let mut tracker = OpenTracker::default();
            loop {
                let present = src.obsidian_present();
                for t in step(&mut m, &mut tracker, present, &mut reg) {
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
    use std::collections::VecDeque;

    fn feed(seq: &[bool]) -> Vec<Option<ProcTransition>> {
        let mut m = Monitor::default();
        seq.iter().map(|p| m.observe(*p)).collect()
    }

    #[test]
    fn started_outside_launcher_detected_on_first_poll() {
        assert_eq!(
            feed(&[false, true]),
            vec![None, Some(ProcTransition::Started)]
        );
    }

    #[test]
    fn brief_restart_does_not_trigger_final() {
        let t = feed(&[true, false, true, true]);
        assert!(!t.contains(&Some(ProcTransition::Closed)));
    }

    #[test]
    fn two_absent_polls_close_exactly_once() {
        let t = feed(&[true, true, false, false, false, false]);
        assert_eq!(
            t.iter()
                .filter(|x| **x == Some(ProcTransition::Closed))
                .count(),
            1
        );
        assert_eq!(t[3], Some(ProcTransition::Closed));
    }

    #[test]
    fn never_running_never_closes() {
        assert!(feed(&[false, false, false]).iter().all(|t| t.is_none()));
    }

    #[test]
    fn close_confirmed_within_five_seconds() {
        // Worst case: exit right after a poll, then two absent polls.
        assert!(POLL * 2 < Duration::from_secs(5));
    }

    /// Cost of one real process poll (run with `--ignored --nocapture`, design D3 measurement).
    #[test]
    #[ignore]
    fn poll_cost() {
        let mut s = SysinfoSource::default();
        s.obsidian_present();
        let n = 30;
        let t = std::time::Instant::now();
        for _ in 0..n {
            s.obsidian_present();
        }
        let per = t.elapsed() / n;
        println!(
            "per poll: {per:?}; share of a {POLL:?} interval: {:.3}%",
            per.as_secs_f64() / POLL.as_secs_f64() * 100.0
        );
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

    struct FakeProc(VecDeque<bool>);
    impl ProcessSource for FakeProc {
        fn obsidian_present(&mut self) -> bool {
            self.0.pop_front().unwrap_or(false)
        }
    }

    struct FakeReg(VecDeque<Option<Vec<String>>>);
    impl RegistrySource for FakeReg {
        fn open_paths(&mut self) -> Option<Vec<String>> {
            self.0.pop_front().unwrap_or(None)
        }
    }

    fn paths(p: &[&str]) -> Option<Vec<String>> {
        Some(p.iter().map(|s| s.to_string()).collect())
    }

    /// Run the combined machine over (process present, open flags) polls.
    fn run(polls: &[(bool, Option<Vec<String>>)]) -> Vec<Transition> {
        let mut m = Monitor::default();
        let mut tr = OpenTracker::default();
        let mut out = vec![];
        for (present, open) in polls {
            let mut reg = FakeReg([open.clone()].into());
            out.extend(step(&mut m, &mut tr, *present, &mut reg));
        }
        out
    }

    #[test]
    fn closing_one_of_two_vaults_emits_vault_closed_once() {
        let t = run(&[
            (true, paths(&["/L", "/P"])),
            (true, paths(&["/L"])),
            (true, paths(&["/L"])),
            (true, paths(&["/L"])),
        ]);
        assert_eq!(
            t,
            vec![Transition::Started, Transition::VaultClosed("/P".into())]
        );
    }

    #[test]
    fn close_and_reopen_within_a_poll_is_not_a_close() {
        let t = run(&[
            (true, paths(&["/L"])),
            (true, paths(&[])),
            (true, paths(&["/L"])),
            (true, paths(&["/L"])),
        ]);
        assert_eq!(t, vec![Transition::Started]);
    }

    #[test]
    fn no_vault_closed_while_the_process_is_absent() {
        // Quitting: flags go away as the process disappears; only Closed is reported.
        let t = run(&[
            (true, paths(&["/L", "/P"])),
            (false, paths(&[])),
            (false, paths(&[])),
        ]);
        assert_eq!(
            t,
            vec![
                Transition::Started,
                Transition::Closed {
                    session_open: vec!["/L".into(), "/P".into()]
                }
            ]
        );
    }

    #[test]
    fn session_set_cleared_on_close_and_empty_when_unreadable() {
        let t = run(&[
            (true, paths(&["/L"])),
            (false, None),
            (false, None),
            (true, None),
            (false, None),
            (false, None),
        ]);
        assert_eq!(
            t,
            vec![
                Transition::Started,
                Transition::Closed {
                    session_open: vec!["/L".into()]
                },
                Transition::Started,
                Transition::Closed {
                    session_open: vec![]
                },
            ]
        );
    }

    #[test]
    fn loop_reports_transitions() {
        let (tx, rx) = std::sync::mpsc::channel();
        spawn(
            FakeProc([true, true, false, false].into()),
            FakeReg(VecDeque::new()),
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
            (
                Transition::Closed {
                    session_open: vec![]
                },
                false
            )
        );
    }
}
